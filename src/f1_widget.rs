use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use slint::{ComponentHandle, PlatformError};

use crate::app::{Surface, WidgetPlatform};
use crate::desktop::DesktopWidget;
use crate::providers::f1::{self, Countdown, FAILURE_BACKOFF, REFRESH_INTERVAL, Schedule};
use crate::tray::Tray;
use crate::win32::Point;

slint::slint! { export { F1Window } from "../ui/f1.slint"; }

pub enum F1Update {
    Loaded(Option<Schedule>),
    Fetched(Option<Schedule>),
}

enum Refresh {
    LoadCache,
    Due(Instant),
    Pending,
}

pub struct F1Widget {
    surface: Surface,
    component: F1Window,
    cache_path: Option<PathBuf>,
    schedule: Option<Schedule>,
    refresh: Refresh,
}

impl F1Widget {
    pub fn new(
        platform: &WidgetPlatform,
        config_path: Option<&Path>,
    ) -> Result<Self, PlatformError> {
        let window = platform.prepare_window();
        let component = F1Window::new()?;
        let surface = Surface::new(
            window,
            component.get_widget_width(),
            component.get_widget_height(),
        );
        component.show()?;
        Ok(Self {
            surface,
            component,
            cache_path: config_path
                .and_then(Path::parent)
                .map(|dir| dir.join("cache/f1.json")),
            schedule: None,
            refresh: Refresh::LoadCache,
        })
    }

    pub fn card_size(&self) -> (i32, i32) {
        (
            self.surface.size.width as i32,
            self.component.get_card_height() as i32,
        )
    }

    pub fn create_desktop_window(
        &self,
        default: Point,
        saved: Option<Point>,
    ) -> io::Result<DesktopWidget> {
        DesktopWidget::new(
            self.surface.size.width,
            self.card_size().1 as u32,
            default,
            saved,
            &[],
        )
    }

    pub fn set_editing(&self, editing: bool) {
        self.component.set_editing(editing);
    }

    pub fn present(&mut self, desktop: &mut DesktopWidget) -> io::Result<()> {
        desktop.resize_height(self.card_size().1 as u32)?;
        self.surface.present(desktop, self.component.get_editing())
    }

    pub fn show(&mut self, desktop: &mut DesktopWidget, tray: &Tray) -> io::Result<()> {
        self.surface.request_redraw();
        self.tick(desktop, tray)?;
        desktop.show(self.component.get_editing())
    }

    pub fn hide(&self, desktop: &DesktopWidget, tray: &Tray) -> io::Result<()> {
        tray.stop_f1();
        desktop.hide()
    }

    pub fn tick(&mut self, desktop: &mut DesktopWidget, tray: &Tray) -> io::Result<()> {
        self.update(desktop, tray)?;
        tray.schedule_f1()
    }

    pub fn receive(&mut self, update: F1Update) {
        let delay = match update {
            F1Update::Loaded(schedule) => {
                self.schedule = schedule;
                self.schedule.as_ref().map_or(Duration::ZERO, |schedule| {
                    REFRESH_INTERVAL.saturating_sub(schedule.age(f1::now()))
                })
            }
            F1Update::Fetched(Some(schedule)) => {
                self.schedule = Some(schedule);
                REFRESH_INTERVAL
            }
            F1Update::Fetched(None) => FAILURE_BACKOFF,
        };
        self.refresh = Refresh::Due(Instant::now() + delay);
    }

    pub fn update(&mut self, desktop: &mut DesktopWidget, tray: &Tray) -> io::Result<()> {
        self.refresh_if_due(tray);
        self.update_labels(f1::now());
        self.present(desktop)
    }

    fn refresh_if_due(&mut self, tray: &Tray) {
        let load = match self.refresh {
            Refresh::LoadCache => true,
            Refresh::Due(at) if Instant::now() >= at => false,
            _ => return,
        };
        let path = self.cache_path.clone();
        let proxy = tray.proxy();
        match thread::Builder::new()
            .name("NanoDeck F1".into())
            .spawn(move || {
                let update = if load {
                    F1Update::Loaded(path.as_deref().and_then(Schedule::load))
                } else {
                    let schedule = match f1::fetch() {
                        Ok(schedule) => {
                            if let Some(path) = path
                                && let Err(error) = schedule.save(&path)
                            {
                                eprintln!("NanoDeck: could not save the F1 schedule: {error}");
                            }
                            Some(schedule)
                        }
                        Err(error) => {
                            eprintln!("NanoDeck: could not refresh the F1 schedule: {error}");
                            None
                        }
                    };
                    F1Update::Fetched(schedule)
                };
                let _ = proxy.f1_data(update);
            }) {
            Ok(_) => self.refresh = Refresh::Pending,
            Err(error) => {
                eprintln!("NanoDeck: could not start the F1 worker: {error}");
                self.refresh = Refresh::Due(Instant::now() + FAILURE_BACKOFF);
            }
        }
    }

    fn update_labels(&self, now: u64) {
        let Some(schedule) = &self.schedule else {
            return;
        };
        if let Some(weekend) = &schedule.weekend {
            if self.component.get_grand_prix() != weekend.grand_prix.as_str() {
                self.component
                    .set_grand_prix(weekend.grand_prix.as_str().into());
            }
            let venue = format!("{} · {}", weekend.circuit, weekend.country);
            if self.component.get_venue() != venue.as_str() {
                self.component.set_venue(venue.into());
            }
        } else if !self.component.get_venue().is_empty() {
            self.component.set_grand_prix("F1 next session".into());
            self.component.set_venue("".into());
        }
        let (session, text, timed, season_over) = match schedule.countdown(now) {
            Countdown::Upcoming(kind, minutes) => (
                kind.name(),
                format!(
                    "{:02}d {:02}h {:02}m",
                    minutes / 1440,
                    minutes / 60 % 24,
                    minutes % 60
                ),
                true,
                false,
            ),
            Countdown::Live(kind) => (kind.name(), "Live now".into(), false, false),
            Countdown::MissingTime => ("", "Session time to be announced".into(), false, false),
            Countdown::WeekendFinished => ("", "Awaiting next round".into(), false, false),
            Countdown::SeasonOver => ("", "Season over".into(), false, true),
        };
        if self.component.get_session() != session {
            self.component.set_session(session.into());
        }
        if self.component.get_countdown() != text.as_str() {
            self.component.set_countdown(text.into());
        }
        if self.component.get_timed_countdown() != timed {
            self.component.set_timed_countdown(timed);
        }
        if self.component.get_season_over() != season_over {
            self.component.set_season_over(season_over);
        }
        let age = schedule.age(now).as_secs() / 60;
        let updated = match age {
            0 => "Updated just now".into(),
            1..60 => format!("Updated {age}m ago"),
            60..1440 => format!("Updated {}h ago", age / 60),
            _ => format!("Updated {}d ago", age / 1440),
        };
        if self.component.get_updated() != updated.as_str() {
            self.component.set_updated(updated.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_unavailable_and_cached_states_without_repainting_unchanged_text() {
        let platform = WidgetPlatform::install(None).unwrap();
        let mut widget = F1Widget::new(&platform, None).unwrap();
        assert_eq!(
            widget.component.get_countdown().as_str(),
            "Schedule unavailable"
        );
        assert!(widget.surface.draw());
        assert_eq!(widget.surface.pixels()[0].alpha, 0);

        widget.receive(F1Update::Loaded(Some(Schedule {
            weekend: None,
            updated_at: 0,
        })));
        widget.receive(F1Update::Fetched(None));
        assert_eq!(widget.card_size(), (340, 164));
        widget.update_labels(1800);
        assert_eq!(widget.component.get_countdown().as_str(), "Season over");
        assert_eq!(widget.component.get_updated().as_str(), "Updated 30m ago");
        assert_eq!(widget.card_size(), (340, 112));
        assert!(widget.surface.draw());
        let width = widget.surface.size.width as usize;
        let compact = widget.card_size().1 as usize;
        assert!(
            widget.surface.pixels()[..compact * width]
                .iter()
                .any(|pixel| pixel.alpha > 0)
        );
        assert!(
            widget.surface.pixels()[compact * width..]
                .iter()
                .all(|pixel| pixel.alpha == 0)
        );
        widget.update_labels(1800);
        assert!(!widget.surface.draw());
    }
}
