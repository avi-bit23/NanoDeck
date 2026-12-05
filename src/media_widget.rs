use std::io;
use std::sync::{Arc, Mutex};

use slint::{ComponentHandle, Image, PlatformError, Rgba8Pixel, SharedPixelBuffer};

use crate::app::{Surface, WidgetPlatform};
use crate::desktop::DesktopWidget;
use crate::providers::media::{Action, MediaWorker, Pixels, Track};
use crate::win32::{Point, Rect};

slint::slint! { export { MediaWindow } from "../ui/media.slint"; }

pub struct MediaWidget {
    surface: Surface,
    component: MediaWindow,
    worker: Option<MediaWorker>,
    // A pending update replaces the previous snapshot before the UI thread paints.
    inbox: Arc<Mutex<Option<Option<Track>>>>,
    displayed: Option<Track>,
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
        component.set_glass_image(glass_image(
            &component,
            surface.size.width,
            surface.size.height,
        ));
        component.show()?;
        Ok(Self {
            surface,
            component,
            worker: None,
            inbox: Arc::default(),
            displayed: None,
        })
    }

    fn buttons(&self) -> [Rect; 3] {
        let side_size = self.component.get_side_size();
        let side_top = self.component.get_side_top();
        [
            (self.component.get_previous_left(), side_top, side_size),
            (
                self.component.get_play_pause_left(),
                self.component.get_play_top(),
                self.component.get_play_size(),
            ),
            (self.component.get_next_left(), side_top, side_size),
        ]
        .map(|(left, top, size)| Rect {
            left: left as i32,
            right: (left + size) as i32,
            top: top as i32,
            bottom: (top + size) as i32,
        })
    }

    pub fn card_size(&self) -> (i32, i32) {
        self.surface.dimensions()
    }

    pub fn create_desktop_window(
        &self,
        default: Point,
        saved: Option<Point>,
    ) -> io::Result<DesktopWidget> {
        let mut desktop = DesktopWidget::new(
            self.surface.size.width,
            self.surface.size.height,
            default,
            saved,
            &self.buttons(),
        )?;
        desktop.set_buttons_enabled(self.component.get_has_session())?;
        Ok(desktop)
    }

    pub fn start(&mut self, desktop: &mut DesktopWidget) -> io::Result<()> {
        let inbox = self.inbox.clone();
        self.worker = Some(MediaWorker::start(move |track| {
            let had_pending_update = inbox.lock().unwrap().replace(track).is_some();
            if !had_pending_update {
                let _ = slint::invoke_from_event_loop(|| {});
            }
        })?);
        self.show(desktop)
    }

    pub fn stop(&mut self, desktop: &DesktopWidget) -> io::Result<()> {
        self.worker = None;
        self.inbox.lock().unwrap().take();
        self.set_track(None);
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
        let update = self.inbox.lock().unwrap().take();
        if let Some(track) = update {
            self.set_track(track);
        }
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

    fn set_track(&mut self, track: Option<Track>) {
        let component = &self.component;
        if self.displayed.is_some() != track.is_some() {
            component.set_has_session(track.is_some());
        }
        let empty = Track::default();
        let old = self.displayed.as_ref().unwrap_or(&empty);
        let new = track.as_ref().unwrap_or(&empty);
        if old.title != new.title {
            component.set_track_title(new.title.as_str().into());
        }
        if old.artist != new.artist {
            component.set_artist(new.artist.as_str().into());
        }
        if old.playing != new.playing {
            component.set_playing(new.playing);
        }
        if old.artwork != new.artwork {
            component.set_has_artwork(new.artwork.is_some());
            component.set_artwork(
                new.artwork
                    .as_deref()
                    .map(|pixels| image(pixels, component.get_art_radius()))
                    .unwrap_or_default(),
            );
        }
        if old.icon != new.icon {
            component.set_has_source_icon(new.icon.is_some());
            component.set_source_icon(
                new.icon
                    .as_deref()
                    .map(|pixels| image(pixels, 0.0))
                    .unwrap_or_default(),
            );
        }
        if old.progress != new.progress {
            component.set_has_timeline(new.progress.is_some());
            if let Some(progress) = new.progress {
                component.set_progress(f32::from(progress.fraction) / 1000.0);
                component.set_elapsed(time_label(progress.elapsed).into());
                component.set_remaining(format!("-{}", time_label(progress.remaining)).into());
            }
        }
        self.displayed = track;
    }
}

fn time_label(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = seconds / 60 % 60;
    let seconds = seconds % 60;
    if hours == 0 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}

fn image(pixels: &Pixels, radius: f32) -> Image {
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(pixels.width, pixels.height);
    buffer.make_mut_bytes().copy_from_slice(&pixels.rgba);
    if radius > 0.0 {
        round_corners(&mut buffer, radius);
    }
    if pixels.premultiplied {
        Image::from_rgba8_premultiplied(buffer)
    } else {
        Image::from_rgba8(buffer)
    }
}

fn glass_image(component: &MediaWindow, width: u32, height: u32) -> Image {
    // Slint's software renderer paints gradient fills without clipping rounded corners.
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    let highlight = component.get_glass_highlight();
    let surface = component.get_glass_surface();
    let base = component.get_glass_base();
    let stop = component.get_glass_highlight_stop();
    for (y, row) in buffer
        .make_mut_slice()
        .chunks_exact_mut(width as usize)
        .enumerate()
    {
        let position = y as f32 / (height - 1) as f32;
        let color = if position < stop {
            surface.mix(&highlight, position / stop)
        } else {
            base.mix(&surface, (position - stop) / (1.0 - stop))
        };
        row.fill(Rgba8Pixel::new(
            color.red(),
            color.green(),
            color.blue(),
            color.alpha(),
        ));
    }
    round_corners(&mut buffer, component.get_glass_radius());
    Image::from_rgba8(buffer)
}

fn round_corners(buffer: &mut SharedPixelBuffer<Rgba8Pixel>, radius: f32) {
    let width = buffer.width();
    let height = buffer.height();
    for (row, line) in buffer
        .make_mut_slice()
        .chunks_exact_mut(width as usize)
        .enumerate()
    {
        let y = row as f32 + 0.5;
        let dy = radius - y.min(height as f32 - y);
        if dy <= 0.0 {
            continue;
        }
        for (column, pixel) in line.iter_mut().enumerate() {
            let x = column as f32 + 0.5;
            let dx = radius - x.min(width as f32 - x);
            if dx > 0.0 {
                let coverage = (radius + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
                pixel.a = (f32::from(pixel.a) * coverage).round() as u8;
            }
        }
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
        let set = |widget: &mut MediaWidget, prefix: &str, suffix: &str, playing| {
            widget.set_track(Some(Track {
                title: format!("{prefix}{}{suffix}", "W".repeat(100)),
                artist: format!("{}{suffix}", "M".repeat(100)),
                playing,
                ..Track::default()
            }));
        };
        let pixels = |surface: &Surface| {
            surface
                .pixels()
                .iter()
                .map(|p| [p.red, p.green, p.blue, p.alpha])
                .collect::<Vec<_>>()
        };
        assert_eq!(widget.card_size(), (340, 168));
        set(&mut widget, "", "first", false);
        assert!(widget.surface.draw());
        let before = pixels(&widget.surface);
        set(&mut widget, "", "second", false);
        assert!(widget.surface.draw());
        assert_eq!(pixels(&widget.surface), before);
        set(&mut widget, "New ", "second", false);
        assert!(widget.surface.draw());
        assert_ne!(pixels(&widget.surface), before);
        set(&mut widget, "", "second", true);
        assert!(widget.surface.draw());
        assert_ne!(pixels(&widget.surface), before);
        assert_eq!(
            widget
                .buttons()
                .map(|rect| (rect.left, rect.top, rect.right, rect.bottom)),
            buttons
        );
    }

    #[test]
    fn clears_timeline_and_images_when_the_session_ends() {
        let platform = WidgetPlatform::install(None).unwrap();
        let mut widget = MediaWidget::new(&platform).unwrap();
        let artwork = Arc::new(Pixels {
            width: 64,
            height: 64,
            rgba: vec![255; 64 * 64 * 4],
            premultiplied: false,
        });
        widget.set_track(Some(Track {
            artwork: Some(artwork),
            progress: Some(crate::providers::media::Progress {
                elapsed: 70,
                remaining: 130,
                fraction: 350,
            }),
            ..Track::default()
        }));
        let component = &widget.component;
        assert!(component.get_has_timeline());
        assert_eq!(component.get_elapsed(), "1:10");
        assert_eq!(component.get_remaining(), "-2:10");
        let pixels = component.get_artwork().to_rgba8().unwrap();
        assert_eq!(pixels.as_slice()[0].a, 0);
        assert_eq!(pixels.as_slice()[32 * 64 + 32].a, 255);

        widget.set_track(None);
        assert!(!widget.component.get_has_timeline());
        assert!(!widget.component.get_has_artwork());
        assert!(widget.component.get_artwork().to_rgba8().is_none());
        assert!(!widget.component.get_has_session());
    }
}
