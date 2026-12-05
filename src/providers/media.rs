use std::io;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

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
}

enum Message {
    ManagerReady(windows::core::Result<Manager>),
    Selection,
    Properties(u64),
    Playback(u64),
    TrackReady(u64, windows::core::Result<Properties>),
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
        Self {
            session,
            id,
            properties,
            playback,
        }
    }

    fn playing(&self) -> bool {
        self.session
            .GetPlaybackInfo()
            .and_then(|info| info.PlaybackStatus())
            .is_ok_and(shows_pause)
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
            playing: watch.playing(),
            ..Track::default()
        });
        self.read_track(sender);
    }

    fn read_track(&mut self, sender: &Sender<Message>) {
        self.cancel();
        self.request_id += 1;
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
    while let Ok(message) = receiver.recv() {
        match message {
            Message::Stop => break,
            Message::ManagerReady(manager) => {
                state.pending = None;
                let Ok(manager) = manager else {
                    break;
                };
                state.manager = Some(ManagerWatch::new(manager, sender));
                state.select(sender);
            }
            Message::Selection => state.select(sender),
            Message::Properties(id)
                if state.session.as_ref().is_some_and(|watch| watch.id == id) =>
            {
                state.read_track(sender)
            }
            Message::Playback(id) => {
                if let (Some(watch), Some(track)) = (&state.session, &mut state.displayed)
                    && watch.id == id
                {
                    track.playing = watch.playing();
                }
            }
            Message::TrackReady(id, properties) if id == state.request_id => {
                state.pending = None;
                if let (Ok(properties), Some(track)) = (properties, &mut state.displayed) {
                    track.title = single_line(properties.Title());
                    track.artist = single_line(properties.Artist());
                }
            }
            Message::Control(action) => state.control(action),
            Message::Properties(_) | Message::TrackReady(_, _) => {}
        }
        if state.displayed != last {
            last.clone_from(&state.displayed);
            publish(last.clone());
        }
    }
    state.cancel();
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
}
