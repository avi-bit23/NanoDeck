use std::io;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use slint::{ComponentHandle, PlatformError};

use crate::app::{Surface, WidgetPlatform};
use crate::desktop::DesktopWidget;
use crate::providers::media::{Action, MediaWorker, Track};
use crate::win32::{Point, Rect};

slint::slint! { export { MediaWindow } from "../ui/media.slint"; }

pub struct MediaWidget {
    surface: Surface,
    component: MediaWindow,
    worker: Option<MediaWorker>,
    active: Arc<AtomicBool>,
}

impl MediaWidget {
    pub fn new(platform: &WidgetPlatform) -> Result<Self, PlatformError> {
        let window = platform.prepare_window();
        let component = MediaWindow::new()?;
        let surface = Surface::new(
            window,
            component.get_widget_width(),
            component.get_widget_height(),
        );
        component.show()?;
        Ok(Self {
            surface,
            component,
            worker: None,
            active: Arc::new(AtomicBool::new(false)),
        })
    }

    fn buttons(&self) -> [Rect; 3] {
        let top = self.component.get_button_top() as i32;
        let bottom = top + self.component.get_button_height() as i32;
        let width = self.component.get_button_width() as i32;
        [
            self.component.get_previous_left(),
            self.component.get_play_pause_left(),
            self.component.get_next_left(),
        ]
        .map(|left| Rect {
            left: left as i32,
            right: left as i32 + width,
            top,
            bottom,
        })
    }

    pub fn inset(&self) -> Point {
        Point {
            x: self.component.get_desktop_inset() as i32,
            y: self.component.get_default_top_inset() as i32,
        }
    }

    pub fn create_desktop_window(&self, saved: Option<Point>) -> io::Result<DesktopWidget> {
        let mut desktop = DesktopWidget::new(
            self.surface.size.width,
            self.surface.size.height,
            self.inset(),
            saved,
            &self.buttons(),
        )?;
        desktop.set_buttons_enabled(self.component.get_has_session())?;
        Ok(desktop)
    }

    pub fn start(&mut self, desktop: &mut DesktopWidget) -> io::Result<()> {
        self.active = Arc::new(AtomicBool::new(true));
        let active = self.active.clone();
        let weak = self.component.as_weak();
        self.worker = Some(MediaWorker::start(move |track| {
            let weak = weak.clone();
            let active = active.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if active.load(Ordering::Acquire)
                    && let Some(component) = weak.upgrade()
                {
                    set_track(&component, track);
                }
            });
        })?);
        self.show(desktop)
    }

    pub fn stop(&mut self, desktop: &DesktopWidget) -> io::Result<()> {
        self.active.store(false, Ordering::Release);
        self.worker = None;
        set_track(&self.component, None);
        desktop.hide()
    }

    pub fn show(&mut self, desktop: &mut DesktopWidget) -> io::Result<()> {
        self.surface.request_redraw();
        self.present(desktop)?;
        desktop.show(self.component.get_editing())
    }

    pub fn set_editing(&self, editing: bool) {
        self.component.set_editing(editing);
    }

    pub fn present(&mut self, desktop: &mut DesktopWidget) -> io::Result<()> {
        let changed = desktop.set_buttons_enabled(self.component.get_has_session())?;
        let editing = self.component.get_editing();
        self.surface.present(desktop, editing)?;
        if changed && !editing {
            desktop.show_buttons()?;
        }
        Ok(())
    }

    pub fn control(&self, button: usize) {
        if let (Some(worker), Some(action)) = (
            &self.worker,
            [Action::Previous, Action::PlayPause, Action::Next].get(button),
        ) {
            worker.control(*action);
        }
    }
}

fn set_track(component: &MediaWindow, track: Option<Track>) {
    let has_session = track.is_some();
    let Track {
        title,
        artist,
        playing,
    } = track.unwrap_or_default();
    if component.get_has_session() != has_session {
        component.set_has_session(has_session);
    }
    if component.get_track_title().as_str() != title {
        component.set_track_title(title.into());
    }
    if component.get_artist().as_str() != artist {
        component.set_artist(artist.into());
    }
    if component.get_playing() != playing {
        component.set_playing(playing);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elides_long_title_and_artist_without_moving_the_buttons() {
        let platform = WidgetPlatform::install(None).unwrap();
        let mut widget = MediaWidget::new(&platform).unwrap();
        let buttons = widget
            .buttons()
            .map(|rect| (rect.left, rect.top, rect.right, rect.bottom));
        let set = |prefix: &str, suffix: &str, playing| {
            set_track(
                &widget.component,
                Some(Track {
                    title: format!("{prefix}{}{suffix}", "W".repeat(100)),
                    artist: format!("{}{suffix}", "M".repeat(100)),
                    playing,
                }),
            );
        };
        let pixels = |surface: &Surface| {
            surface
                .pixels()
                .iter()
                .map(|p| [p.red, p.green, p.blue, p.alpha])
                .collect::<Vec<_>>()
        };
        set("", "first", false);
        assert!(widget.surface.draw());
        let before = pixels(&widget.surface);
        set("", "second", false);
        assert!(widget.surface.draw());
        assert_eq!(pixels(&widget.surface), before);
        set("New ", "second", false);
        assert!(widget.surface.draw());
        assert_ne!(pixels(&widget.surface), before);
        set("", "second", true);
        assert!(widget.surface.draw());
        assert_ne!(pixels(&widget.surface), before);
        assert_eq!(
            widget
                .buttons()
                .map(|rect| (rect.left, rect.top, rect.right, rect.bottom)),
            buttons
        );
    }
}
