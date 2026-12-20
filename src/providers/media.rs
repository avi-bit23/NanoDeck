use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Foundation::TypedEventHandler;
use windows::Graphics::Imaging::{BitmapDecoder, PixelDataProvider};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Storage::Streams::IRandomAccessStreamWithContentType;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::AgileReference;

mod artwork;
pub(crate) mod source_icon;

const PROGRESS_INTERVAL: Duration = Duration::from_secs(1);
const WINDOWS_EPOCH_OFFSET: u64 = 11_644_473_600;

#[derive(Clone, Copy)]
pub enum Action {
    Previous,
    PlayPause,
    Next,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub artwork: Option<Arc<Pixels>>,
    pub icon: Option<Arc<Pixels>>,
    pub progress: Option<Progress>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub premultiplied: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub elapsed: u64,
    pub remaining: u64,
    pub fraction: u16,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ReportedTimeline {
    position: Duration,
    duration: Duration,
    updated: i64,
}

impl ReportedTimeline {
    fn read(session: &Session) -> Option<Self> {
        let timeline = session.GetTimelineProperties().ok()?;
        let start = timeline.StartTime().ok()?.Duration;
        let duration = timeline.EndTime().ok()?.Duration.checked_sub(start)?;
        if duration <= 0 {
            return None;
        }
        let position = timeline.Position().ok()?.Duration.saturating_sub(start);
        Some(Self {
            position: from_windows_ticks(position.clamp(0, duration) as u64),
            duration: from_windows_ticks(duration as u64),
            updated: timeline.LastUpdatedTime().ok()?.UniversalTime,
        })
    }

    fn age(self, now: SystemTime) -> Duration {
        if self.updated <= 0 {
            return Duration::ZERO;
        }
        let updated_since_windows_epoch = from_windows_ticks(self.updated as u64);
        let now_since_windows_epoch = now.duration_since(UNIX_EPOCH).unwrap_or_default()
            + Duration::from_secs(WINDOWS_EPOCH_OFFSET);
        now_since_windows_epoch.saturating_sub(updated_since_windows_epoch)
    }
}

fn from_windows_ticks(ticks: u64) -> Duration {
    const TICKS_PER_SECOND: u64 = 10_000_000;
    Duration::new(
        ticks / TICKS_PER_SECOND,
        (ticks % TICKS_PER_SECOND) as u32 * 100,
    )
}

struct Timeline {
    report: ReportedTimeline,
    position: Duration,
    anchor: Instant,
    rate: f64,
}

impl Timeline {
    fn update(
        previous: Option<&Self>,
        report: ReportedTimeline,
        rate: f64,
        now: Instant,
        wall_time: SystemTime,
    ) -> Self {
        let position = match previous {
            Some(timeline) if timeline.report == report => timeline.position_at(now),
            _ => advance(
                report.position,
                report.age(wall_time),
                rate,
                report.duration,
            ),
        };
        Self {
            report,
            position,
            anchor: now,
            rate,
        }
    }

    fn position_at(&self, now: Instant) -> Duration {
        advance(
            self.position,
            now.duration_since(self.anchor),
            self.rate,
            self.report.duration,
        )
    }

    fn progress(&self, now: Instant) -> Progress {
        let position = self.position_at(now);
        let fraction = position.as_secs_f64() / self.report.duration.as_secs_f64();
        Progress {
            elapsed: position.as_secs(),
            remaining: self.report.duration.as_secs() - position.as_secs(),
            fraction: (fraction * 1000.0).round() as u16,
        }
    }
}

fn advance(position: Duration, elapsed: Duration, rate: f64, duration: Duration) -> Duration {
    let seconds = position.as_secs_f64() + elapsed.as_secs_f64() * rate;
    if seconds >= duration.as_secs_f64() {
        duration
    } else {
        Duration::from_secs_f64(seconds)
    }
}

enum Message {
    ManagerReady(windows::core::Result<Manager>),
    Selection,
    Properties(u64),
    Playback(u64),
    Timeline(u64),
    TrackReady(u64, windows::core::Result<Properties>),
    ArtworkOpened(
        u64,
        windows::core::Result<AgileReference<IRandomAccessStreamWithContentType>>,
    ),
    ArtworkDecoder(u64, windows::core::Result<BitmapDecoder>),
    ArtworkPixels(u64, windows::core::Result<PixelDataProvider>),
    Control(Action),
    Stop,
}

type Cancel = Box<dyn FnOnce()>;

pub struct MediaWorker {
    sender: Sender<Message>,
    thread: Option<JoinHandle<()>>,
}

impl MediaWorker {
    pub fn start(publish: impl FnMut(Option<Track>) + Send + 'static) -> io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let events = sender.clone();
        let thread = thread::Builder::new()
            .name("NanoDeck media".into())
            .spawn(move || run(receiver, &events, publish))?;
        Ok(Self {
            sender,
            thread: Some(thread),
        })
    }

    pub fn control(&self, action: Action) {
        let _ = self.sender.send(Message::Control(action));
    }
}

impl Drop for MediaWorker {
    fn drop(&mut self) {
        let _ = self.sender.send(Message::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Apartment;

impl Apartment {
    fn enter() -> windows::core::Result<Self> {
        // SAFETY: This worker owns its WinRT apartment and balances every successful call.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: The worker entered this apartment and all WinRT objects have been released.
        unsafe { RoUninitialize() };
    }
}

struct ManagerWatch {
    manager: Manager,
    sessions: Option<i64>,
    current: Option<i64>,
}

impl ManagerWatch {
    fn new(manager: Manager, sender: &Sender<Message>) -> Self {
        let events = sender.clone();
        let sessions = manager
            .SessionsChanged(&TypedEventHandler::new(move |_, _| {
                let _ = events.send(Message::Selection);
                Ok(())
            }))
            .ok();
        let events = sender.clone();
        let current = manager
            .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                let _ = events.send(Message::Selection);
                Ok(())
            }))
            .ok();
        Self {
            manager,
            sessions,
            current,
        }
    }
}

impl Drop for ManagerWatch {
    fn drop(&mut self) {
        if let Some(token) = self.sessions {
            let _ = self.manager.RemoveSessionsChanged(token);
        }
        if let Some(token) = self.current {
            let _ = self.manager.RemoveCurrentSessionChanged(token);
        }
    }
}

struct SessionWatch {
    session: Session,
    id: u64,
    properties: Option<i64>,
    playback: Option<i64>,
    timeline: Option<i64>,
}

impl SessionWatch {
    fn new(session: Session, id: u64, sender: &Sender<Message>) -> Self {
        let events = sender.clone();
        let properties = session
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = events.send(Message::Properties(id));
                Ok(())
            }))
            .ok();
        let events = sender.clone();
        let playback = session
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = events.send(Message::Playback(id));
                Ok(())
            }))
            .ok();
        let events = sender.clone();
        let timeline = session
            .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = events.send(Message::Timeline(id));
                Ok(())
            }))
            .ok();
        Self {
            session,
            id,
            properties,
            playback,
            timeline,
        }
    }

    fn playback(&self) -> (bool, f64) {
        let Ok(info) = self.session.GetPlaybackInfo() else {
            return (false, 0.0);
        };
        let playing = info.PlaybackStatus().is_ok_and(shows_pause);
        let rate = if playing {
            info.PlaybackRate()
                .and_then(|rate| rate.Value())
                .ok()
                .filter(|rate| rate.is_finite() && *rate > 0.0)
                .unwrap_or(1.0)
        } else {
            0.0
        };
        (playing, rate)
    }
}

impl Drop for SessionWatch {
    fn drop(&mut self) {
        if let Some(token) = self.properties {
            let _ = self.session.RemoveMediaPropertiesChanged(token);
        }
        if let Some(token) = self.playback {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
        if let Some(token) = self.timeline {
            let _ = self.session.RemoveTimelinePropertiesChanged(token);
        }
    }
}

fn shows_pause(status: PlaybackStatus) -> bool {
    status == PlaybackStatus::Playing
}

#[derive(Default)]
struct State {
    manager: Option<ManagerWatch>,
    session: Option<SessionWatch>,
    displayed: Option<Track>,
    session_id: u64,
    request_id: u64,
    pending: Option<Cancel>,
    timeline: Option<Timeline>,
}

impl State {
    fn cancel(&mut self) {
        if let Some(cancel) = self.pending.take() {
            cancel();
        }
    }

    fn select(&mut self, sender: &Sender<Message>) {
        let selected = self
            .manager
            .as_ref()
            .and_then(|watch| watch.manager.GetCurrentSession().ok());
        if self.session.as_ref().map(|watch| &watch.session) == selected.as_ref() {
            return;
        }
        self.cancel();
        self.request_id += 1;
        self.session_id += 1;
        self.session = selected.map(|session| SessionWatch::new(session, self.session_id, sender));
        self.displayed = self.session.as_ref().map(|watch| Track {
            icon: watch
                .session
                .SourceAppUserModelId()
                .ok()
                .and_then(|id| source_icon::load(&id.to_string_lossy()))
                .map(Arc::new),
            ..Track::default()
        });
        self.timeline = None;
        self.read_timeline(self.session_id);
        self.read_track(sender);
    }

    fn read_timeline(&mut self, id: u64) {
        if let (Some(watch), Some(track)) = (&self.session, &mut self.displayed)
            && id == watch.id
        {
            let (playing, rate) = watch.playback();
            track.playing = playing;
            self.timeline = ReportedTimeline::read(&watch.session).map(|report| {
                Timeline::update(
                    self.timeline.as_ref(),
                    report,
                    rate,
                    Instant::now(),
                    SystemTime::now(),
                )
            });
        }
    }

    fn read_track(&mut self, sender: &Sender<Message>) {
        self.cancel();
        self.request_id += 1;
        if let Some(track) = &mut self.displayed {
            track.artwork = None;
        }
        let id = self.request_id;
        let Some(session) = &self.session else {
            return;
        };
        if let Ok(operation) = session.session.TryGetMediaPropertiesAsync() {
            let events = sender.clone();
            if operation
                .when(move |result| {
                    let _ = events.send(Message::TrackReady(id, result));
                })
                .is_ok()
            {
                self.pending = Some(Box::new(move || {
                    let _ = operation.Cancel();
                }));
            }
        }
    }

    fn refresh_progress(&mut self, now: Instant) -> bool {
        if let Some(track) = &mut self.displayed {
            track.progress = self
                .timeline
                .as_ref()
                .map(|timeline| timeline.progress(now));
        }
        self.timeline.as_ref().is_some_and(|timeline| {
            timeline.rate > 0.0 && timeline.position_at(now) < timeline.report.duration
        })
    }

    fn control(&self, action: Action) {
        let Some(session) = self
            .manager
            .as_ref()
            .and_then(|watch| watch.manager.GetCurrentSession().ok())
        else {
            return;
        };
        let operation = match action {
            Action::Previous => session.TrySkipPreviousAsync(),
            Action::PlayPause => session.TryTogglePlayPauseAsync(),
            Action::Next => session.TrySkipNextAsync(),
        };
        if let Ok(operation) = operation {
            // The session events report any visible effects of the command.
            let _ = operation.when(|_| {});
        }
    }
}

fn run(
    receiver: Receiver<Message>,
    sender: &Sender<Message>,
    mut publish: impl FnMut(Option<Track>),
) {
    let Ok(_apartment) = Apartment::enter() else {
        return;
    };
    let Ok(operation) = Manager::RequestAsync() else {
        return;
    };
    let events = sender.clone();
    if operation
        .when(move |manager| {
            let _ = events.send(Message::ManagerReady(manager));
        })
        .is_err()
    {
        return;
    }
    let mut state = State {
        pending: Some(Box::new(move || {
            let _ = operation.Cancel();
        })),
        ..State::default()
    };
    let mut last = None;
    let mut tick: Option<Instant> = None;
    loop {
        let message = if let Some(deadline) = tick {
            match receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => {
                    tick = None;
                    None
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match receiver.recv() {
                Ok(message) => Some(message),
                Err(_) => break,
            }
        };
        let mut refresh = message.is_none();
        if let Some(message) = message {
            match message {
                Message::Stop => break,
                Message::ManagerReady(manager) => {
                    state.pending = None;
                    let Ok(manager) = manager else {
                        break;
                    };
                    state.manager = Some(ManagerWatch::new(manager, sender));
                    state.select(sender);
                    refresh = true;
                }
                Message::Selection => {
                    state.select(sender);
                    refresh = true;
                }
                Message::Properties(id)
                    if state.session.as_ref().is_some_and(|watch| watch.id == id) =>
                {
                    state.read_track(sender)
                }
                Message::Timeline(id) | Message::Playback(id) => {
                    state.read_timeline(id);
                    refresh = true;
                }
                Message::TrackReady(id, properties) if id == state.request_id => {
                    state.pending = None;
                    if let (Ok(properties), Some(track)) = (properties, &mut state.displayed) {
                        track.title = single_line(properties.Title());
                        track.artist = single_line(properties.Artist());
                        state.pending = artwork::open(&properties, id, sender);
                    }
                }
                Message::ArtworkOpened(id, stream) if id == state.request_id => {
                    state.pending = stream
                        .ok()
                        .and_then(|stream| stream.resolve().ok())
                        .and_then(|stream| artwork::decoder(&stream, id, sender));
                }
                Message::ArtworkDecoder(id, decoder) if id == state.request_id => {
                    state.pending = decoder
                        .ok()
                        .and_then(|decoder| artwork::pixels(&decoder, id, sender));
                }
                Message::ArtworkPixels(id, pixels) if id == state.request_id => {
                    state.pending = None;
                    if let Some(track) = &mut state.displayed {
                        track.artwork = pixels.ok().and_then(artwork::finish).map(Arc::new);
                    }
                }
                Message::Control(action) => state.control(action),
                _ => {}
            }
        }
        let now = Instant::now();
        if refresh || tick.is_some_and(|deadline| deadline <= now) {
            if !state.refresh_progress(now) {
                tick = None;
            } else if tick.is_none_or(|deadline| deadline <= now) {
                tick = Some(now + PROGRESS_INTERVAL);
            }
        }
        if state.displayed != last {
            last.clone_from(&state.displayed);
            publish(last.clone());
        }
    }
    state.cancel();
    drop(receiver);
}

fn single_line(text: windows::core::Result<windows::core::HSTRING>) -> String {
    text.map(|text| {
        text.to_string_lossy()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playing_uses_pause_and_other_states_use_play() {
        assert!(shows_pause(PlaybackStatus::Playing));
        for status in [
            PlaybackStatus::Closed,
            PlaybackStatus::Opened,
            PlaybackStatus::Changing,
            PlaybackStatus::Stopped,
            PlaybackStatus::Paused,
        ] {
            assert!(!shows_pause(status));
        }
    }

    #[test]
    fn timeline_projects_the_reported_position_and_freezes_during_pause() {
        let now = Instant::now();
        let wall_time = UNIX_EPOCH + Duration::from_secs(100);
        let report = ReportedTimeline {
            position: Duration::from_secs(10),
            duration: Duration::from_secs(30),
            updated: (WINDOWS_EPOCH_OFFSET as i64 + 98) * 10_000_000,
        };
        let playing = Timeline::update(None, report, 1.0, now, wall_time);
        assert_eq!(playing.progress(now).elapsed, 12);

        let pause_at = now + Duration::from_secs(3);
        let paused = Timeline::update(Some(&playing), report, 0.0, pause_at, wall_time);
        let resume_at = pause_at + Duration::from_secs(60);
        assert_eq!(paused.progress(resume_at).elapsed, 15);

        let resumed = Timeline::update(Some(&paused), report, 1.0, resume_at, wall_time);
        assert_eq!(resumed.progress(resume_at + PROGRESS_INTERVAL).elapsed, 16);
        assert_eq!(
            resumed.progress(resume_at + Duration::from_secs(90)),
            Progress {
                elapsed: 30,
                remaining: 0,
                fraction: 1000,
            },
        );
    }
}
