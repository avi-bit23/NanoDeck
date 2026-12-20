use std::{io, time::Instant};

use slint::{ComponentHandle, PlatformError};

use crate::app::{Surface, WidgetPlatform};
use crate::desktop::DesktopWidget;
use crate::providers::telemetry::{Level, Snapshot, Telemetry, read_battery};
use crate::tray::Tray;
use crate::win32::Point;

slint::slint! { export { TelemetryWindow, Metric } from "../ui/telemetry.slint"; }

pub struct TelemetryWidget {
    surface: Surface,
    component: TelemetryWindow,
    provider: Option<Telemetry>,
    displayed: Snapshot,
}

impl TelemetryWidget {
    pub fn new(platform: &WidgetPlatform) -> Result<Self, PlatformError> {
        let window = platform.prepare_window();
        let component = TelemetryWindow::new()?;
        let surface = Surface::new(
            window,
            component.get_widget_width(),
            component.get_widget_height(),
        );
        component.show()?;
        Ok(Self {
            surface,
            component,
            provider: None,
            displayed: Snapshot::default(),
        })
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

    pub fn card_size(&self) -> (i32, i32) {
        (
            self.surface.size.width as i32,
            self.component.get_card_height() as i32,
        )
    }

    pub fn refresh_battery(&mut self) {
        self.set_snapshot(Snapshot {
            battery: read_battery(),
            ..self.displayed
        });
    }

    pub fn set_editing(&mut self, editing: bool) {
        self.component.set_editing(editing);
    }

    pub fn present(&mut self, desktop: &mut DesktopWidget) -> io::Result<()> {
        desktop.resize_height(self.card_size().1 as u32)?;
        self.surface.present(desktop, self.component.get_editing())
    }

    pub fn show(&mut self, desktop: &mut DesktopWidget) -> io::Result<()> {
        self.surface.request_redraw();
        self.present(desktop)?;
        desktop.show(self.component.get_editing())
    }

    pub fn start(&mut self, desktop: &mut DesktopWidget, tray: &Tray) -> io::Result<()> {
        self.provider = Some(Telemetry::new());
        self.poll(tray)?;
        self.show(desktop)
    }

    pub fn stop(&mut self, desktop: &DesktopWidget, tray: &Tray) -> io::Result<()> {
        tray.stop_telemetry();
        self.provider = None;
        desktop.hide()
    }

    pub fn update(&mut self, desktop: &mut DesktopWidget, tray: &Tray) -> io::Result<()> {
        if self.poll(tray)? {
            self.present(desktop)?;
        }
        Ok(())
    }

    fn poll(&mut self, tray: &Tray) -> io::Result<bool> {
        let Some(provider) = &mut self.provider else {
            return Ok(false);
        };
        let snapshot = provider.poll(Instant::now());
        tray.schedule_telemetry(provider.next_delay_ms(Instant::now()))?;
        Ok(snapshot.is_some_and(|snapshot| self.set_snapshot(snapshot)))
    }

    fn set_snapshot(&mut self, snapshot: Snapshot) -> bool {
        if self.displayed == snapshot {
            return false;
        }
        if self.displayed.cpu != snapshot.cpu {
            self.component
                .set_cpu(snapshot.cpu.map_or_else(unavailable, percent_metric));
        }
        if self.displayed.memory != snapshot.memory {
            self.component.set_memory(
                snapshot
                    .memory
                    .map_or_else(unavailable, |memory| metric(memory.label(), memory.level)),
            );
        }
        if self.displayed.battery != snapshot.battery {
            if let Some(battery) = snapshot.battery {
                self.component.set_battery(percent_metric(battery));
            }
            if self.displayed.battery.is_some() != snapshot.battery.is_some() {
                self.component.set_has_battery(snapshot.battery.is_some());
            }
        }
        self.displayed = snapshot;
        true
    }
}

fn metric(label: String, level: Level) -> Metric {
    Metric {
        value: label.into(),
        percent: i32::from(level.percent),
        warning: level.warning,
        charging: level.charging,
    }
}

fn percent_metric(level: Level) -> Metric {
    metric(level.label(), level)
}

fn unavailable() -> Metric {
    Metric {
        value: "—".into(),
        ..Metric::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paints_only_for_display_changes_and_collapses_the_battery_row() {
        let platform = WidgetPlatform::install(None).unwrap();
        let mut widget = TelemetryWidget::new(&platform).unwrap();
        let collapsed_height = widget.component.get_card_height();
        assert_eq!(widget.component.get_cpu().value.as_str(), "—");
        assert!(widget.surface.draw());

        let sample = Snapshot {
            cpu: Some(Level {
                percent: 86,
                warning: true,
                charging: false,
            }),
            battery: Some(Level {
                percent: 75,
                warning: false,
                charging: true,
            }),
            ..Snapshot::default()
        };
        assert!(widget.set_snapshot(sample));
        assert!(widget.surface.draw());
        assert!(widget.component.get_cpu().warning);
        assert!(widget.component.get_card_height() > collapsed_height);
        assert!(!widget.set_snapshot(sample));
        assert!(!widget.surface.draw());

        assert!(widget.set_snapshot(Snapshot {
            battery: None,
            ..sample
        }));
        assert!(widget.surface.draw());
        assert_eq!(widget.component.get_card_height(), collapsed_height);
        let y = collapsed_height as usize;
        let width = widget.surface.size.width as usize;
        assert!(
            widget.surface.pixels()[y * width..]
                .iter()
                .all(|pixel| pixel.alpha == 0)
        );
    }

    #[test]
    fn anchors_clamped_bars_at_the_row_start_and_shows_the_charging_mark() {
        let platform = WidgetPlatform::install(None).unwrap();
        let mut widget = TelemetryWidget::new(&platform).unwrap();
        let battery = |charging| {
            Some(Level {
                percent: 50,
                warning: false,
                charging,
            })
        };
        let sample = Snapshot {
            cpu: Some(Level {
                percent: 150,
                warning: true,
                charging: false,
            }),
            memory: None,
            battery: battery(true),
        };
        assert!(widget.set_snapshot(sample));
        assert!(widget.surface.draw());
        let width = widget.surface.size.width as usize;
        fn pixel(surface: &Surface, width: usize, x: usize, y: usize) -> [u8; 4] {
            let p = surface.pixels()[y * width + x];
            [p.red, p.green, p.blue, p.alpha]
        }

        // The CPU bar is clamped to the row: orange starts at the left padding and
        // does not bleed past the 308 px track into the right card padding.
        assert_eq!(pixel(&widget.surface, width, 20, 71), [255, 79, 0, 255]);
        assert_eq!(pixel(&widget.surface, width, 320, 71), [255, 79, 0, 255]);
        let card = pixel(&widget.surface, width, 10, 71);
        assert_ne!(card, [255, 79, 0, 255]);
        assert_eq!(pixel(&widget.surface, width, 326, 71), card);

        // The 50% battery bar starts at the row's left edge and leaves the track
        // exposed on the right, with the charging mark in the label gap.
        assert_eq!(pixel(&widget.surface, width, 20, 143), [84, 36, 214, 255]);
        assert_eq!(pixel(&widget.surface, width, 250, 143), [20, 18, 31, 255]);
        let charge = |surface: &Surface| {
            (74..85)
                .flat_map(|x| (124..135).map(move |y| (x, y)))
                .any(|(x, y)| {
                    let [r, g, b, a] = pixel(surface, width, x, y);
                    a == 255 && r > 170 && g > 170 && b > 180
                })
        };
        assert!(charge(&widget.surface));

        assert!(widget.set_snapshot(Snapshot {
            battery: battery(false),
            ..sample
        }));
        assert!(widget.surface.draw());
        assert!(!charge(&widget.surface));
    }
}
