use std::{error::Error, path::Path, rc::Rc, time::Instant};

use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize, PlatformError, platform};

use crate::desktop::{Button, ButtonAreas, DesktopClock};
use crate::layout::{ClockPreferences, Layout};
use crate::pomodoro::Pomodoro;
use crate::tray::{Event, Tray};
use crate::win32::{LocalTime, Point, Rect};

slint::slint! { export { ClockWindow } from "../ui/clock.slint"; }

struct ClockPlatform(Rc<MinimalSoftwareWindow>);

impl Platform for ClockPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

struct Widgets {
    window: Rc<MinimalSoftwareWindow>,
    component: ClockWindow,
    size: PhysicalSize,
    frame: Vec<PremultipliedRgbaColor>,
    minute: Option<(u16, u16, bool)>,
    date: Option<(u16, u16, u16, u16)>,
    second: Option<u16>,
    countdown_seconds: Option<u64>,
}

impl Widgets {
    fn new() -> Result<Self, Box<dyn Error>> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        platform::set_platform(Box::new(ClockPlatform(window.clone())))?;
        let component = ClockWindow::new()?;
        let size = PhysicalSize::new(
            component.get_widget_width() as u32,
            component.get_widget_height() as u32,
        );
        window.set_size(size);
        component.show()?;
        Ok(Self {
            window,
            component,
            size,
            frame: vec![PremultipliedRgbaColor::default(); (size.width * size.height) as usize],
            minute: None,
            date: None,
            second: None,
            countdown_seconds: None,
        })
    }

    fn set_time(&mut self, time: &LocalTime, prefs: ClockPreferences) -> u32 {
        let minute = (time.hour, time.minute, prefs.twelve_hour);
        if self.minute != Some(minute) {
            let (hour, period) = if prefs.twelve_hour {
                (
                    (time.hour + 11) % 12 + 1,
                    if time.hour < 12 { "AM" } else { "PM" },
                )
            } else {
                (time.hour, "")
            };
            self.component
                .set_time(format!("{hour:02}:{:02}", time.minute).into());
            self.component.set_period_label(period.into());
            self.minute = Some(minute);
        }

        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let date = (time.year, time.month, time.day, time.day_of_week);
        if self.date != Some(date) {
            let (year, month, day, weekday) = date;
            let weekday = DAYS[usize::from(weekday)];
            let month = MONTHS[usize::from(month - 1)];
            self.component
                .set_date_stamp(format!("{weekday}, {day:02} {month} {year}").into());
            self.date = Some(date);
        }

        if self.component.get_show_seconds() != prefs.show_seconds {
            self.component.set_show_seconds(prefs.show_seconds);
        }
        if prefs.show_seconds && self.second != Some(time.second) {
            self.component
                .set_seconds(format!("{:02}", time.second).into());
            self.second = Some(time.second);
        }
        let seconds_until_update = if prefs.show_seconds {
            1
        } else {
            60 - u32::from(time.second)
        };
        seconds_until_update * 1000 - u32::from(time.millis)
    }

    fn set_pomodoro(&mut self, timer: &mut Pomodoro, now: Instant) -> Option<u32> {
        timer.advance(now);
        let remaining = timer.remaining(now);
        let seconds = remaining.as_secs() + u64::from(remaining.subsec_nanos() != 0);
        if self.countdown_seconds != Some(seconds) {
            self.component
                .set_countdown(format!("{:02}:{:02}", seconds / 60, seconds % 60).into());
            self.countdown_seconds = Some(seconds);
        }

        let running = timer.is_running();
        let finished = timer.is_finished();
        if self.component.get_running() != running {
            self.component.set_running(running);
        }
        if self.component.get_finished() != finished {
            self.component.set_finished(finished);
        }

        running.then(|| {
            let fraction_ms = remaining.subsec_nanos().div_ceil(1_000_000);
            if fraction_ms == 0 { 1000 } else { fraction_ms }
        })
    }

    fn buttons(&self) -> ButtonAreas {
        let top = self.component.get_button_top() as i32;
        let width = self.component.get_button_width() as i32;
        let bottom = top + self.component.get_button_height() as i32;
        let bounds = |left| Rect {
            left,
            right: left + width,
            top,
            bottom,
        };
        ButtonAreas {
            toggle: bounds(self.component.get_toggle_left() as i32),
            reset: bounds(self.component.get_reset_left() as i32),
        }
    }

    fn create_desktop_window(&self, saved: Option<Point>) -> std::io::Result<DesktopClock> {
        DesktopClock::new(
            self.size.width,
            self.size.height,
            self.inset(),
            saved,
            self.buttons(),
        )
    }

    fn inset(&self) -> i32 {
        self.component.get_desktop_inset() as i32
    }

    fn draw(&mut self) -> bool {
        platform::update_timers_and_animations();
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut self.frame, self.size.width as usize);
        })
    }

    fn update(
        &mut self,
        desktop: &mut DesktopClock,
        tray: &Tray,
        prefs: ClockPreferences,
        timer: &mut Pomodoro,
    ) -> std::io::Result<()> {
        let clock_delay = self.set_time(&LocalTime::now(), prefs);
        let timer_delay = self.set_pomodoro(timer, Instant::now());
        self.present(desktop)?;
        tray.schedule_clock(timer_delay.map_or(clock_delay, |delay| delay.min(clock_delay)))
    }

    fn present(&mut self, desktop: &mut DesktopClock) -> std::io::Result<()> {
        if self.draw() {
            desktop.present(
                self.frame
                    .iter()
                    .map(|pixel| [pixel.blue, pixel.green, pixel.red, pixel.alpha]),
                self.component.get_editing(),
            )?;
        }
        Ok(())
    }

    fn show(
        &mut self,
        desktop: &mut DesktopClock,
        tray: &Tray,
        prefs: ClockPreferences,
        timer: &mut Pomodoro,
    ) -> std::io::Result<()> {
        self.window.request_redraw();
        self.update(desktop, tray, prefs, timer)?;
        desktop.show(self.component.get_editing())
    }
}

fn save_layout(path: Option<&Path>, layout: Layout) {
    if let Some(path) = path
        && let Err(error) = layout.save(path)
    {
        eprintln!("NanoDeck: could not save {}: {error}", path.display());
    }
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let path = Layout::path();
    let path = path.as_deref();
    let loaded = path.map(Layout::load).transpose();
    let saved = match &loaded {
        Ok(saved) => saved.flatten(),
        Err(error) => {
            eprintln!("NanoDeck: could not read the layout: {error}");
            None
        }
    };
    let tray = Tray::new()?;
    let mut widgets = Widgets::new()?;
    let mut timer = Pomodoro::default();
    let mut desktop = widgets.create_desktop_window(saved.map(|layout| layout.position))?;
    let mut layout = Layout {
        position: desktop.position()?,
        visible: saved.is_none_or(|layout| layout.visible),
        clock: saved.map_or_else(ClockPreferences::default, |layout| layout.clock),
    };
    tray.set_clock_preferences(layout.clock);
    if layout.visible {
        widgets.show(&mut desktop, &tray, layout.clock, &mut timer)?;
    }
    if loaded.is_ok() && Some(layout) != saved {
        save_layout(path, layout);
    }
    let mut editing = false;

    loop {
        match tray.next_event()? {
            Event::Quit => return Ok(()),
            Event::Toggle => {
                if layout.visible {
                    desktop.hide()?;
                    tray.stop_clock();
                } else {
                    widgets.show(&mut desktop, &tray, layout.clock, &mut timer)?;
                }
                layout.visible = !layout.visible;
                save_layout(path, layout);
            }
            Event::ToggleEdit => {
                editing = !editing;
                desktop.set_editing(editing)?;
                tray.set_editing(editing);
                widgets.component.set_editing(editing);
                if layout.visible {
                    widgets.present(&mut desktop)?;
                    if !editing {
                        desktop.show_buttons()?;
                    }
                }
            }
            Event::ResetLayout => {
                layout.position = desktop.place(None, widgets.inset())?;
                save_layout(path, layout);
            }
            Event::DragEnded => {
                let position = desktop.place(Some(desktop.position()?), widgets.inset())?;
                if position != layout.position {
                    layout.position = position;
                    save_layout(path, layout);
                }
            }
            event @ (Event::ToggleTwelveHour | Event::ToggleSeconds) => {
                match event {
                    Event::ToggleTwelveHour => layout.clock.twelve_hour = !layout.clock.twelve_hour,
                    _ => layout.clock.show_seconds = !layout.clock.show_seconds,
                }
                tray.set_clock_preferences(layout.clock);
                save_layout(path, layout);
                if layout.visible {
                    widgets.update(&mut desktop, &tray, layout.clock, &mut timer)?;
                }
            }
            Event::ButtonReleased { start, end } if layout.visible && !editing => {
                let buttons = widgets.buttons();
                let action = buttons.action_at(end);
                if action == buttons.action_at(start) {
                    match action {
                        Some(Button::Toggle) => timer.toggle(Instant::now()),
                        Some(Button::Reset) => timer.reset(),
                        None => continue,
                    }
                    widgets.update(&mut desktop, &tray, layout.clock, &mut timer)?;
                }
            }
            Event::Clock if layout.visible => {
                widgets.update(&mut desktop, &tray, layout.clock, &mut timer)?
            }
            Event::ShellChanged => {
                desktop = widgets.create_desktop_window(Some(layout.position))?;
                desktop.set_editing(editing)?;
                if layout.visible {
                    widgets.show(&mut desktop, &tray, layout.clock, &mut timer)?;
                }
                let position = desktop.position()?;
                if position != layout.position {
                    layout.position = position;
                    save_layout(path, layout);
                }
            }
            Event::Clock | Event::ButtonReleased { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn renders_cards_and_only_repaints_for_visible_changes() {
        let mut widgets = Widgets::new().unwrap();
        let mut timer = Pomodoro::default();
        let now = Instant::now();
        let mut time = LocalTime {
            year: 2026,
            month: 12,
            day: 5,
            day_of_week: 6,
            hour: 21,
            minute: 2,
            second: 7,
            millis: 500,
        };
        let mut prefs = ClockPreferences::default();

        assert_eq!(widgets.set_time(&time, prefs), 52_500);
        assert_eq!(widgets.set_pomodoro(&mut timer, now), None);
        assert_eq!(widgets.component.get_time().as_str(), "21:02");
        assert_eq!(
            widgets.component.get_date_stamp().as_str(),
            "Sat, 05 Dec 2026"
        );
        assert_eq!(widgets.component.get_countdown().as_str(), "25:00");
        assert!(!widgets.component.get_show_seconds());
        assert!(widgets.draw());
        assert_eq!(widgets.frame[0].alpha, 0);
        assert!(widgets.frame.iter().any(|pixel| pixel.alpha > 0));

        time.second += 1;
        widgets.set_time(&time, prefs);
        assert!(!widgets.draw());

        prefs.show_seconds = true;
        prefs.twelve_hour = true;
        assert_eq!(widgets.set_time(&time, prefs), 500);
        assert_eq!(widgets.component.get_time().as_str(), "09:02");
        assert_eq!(widgets.component.get_period_label().as_str(), "PM");
        assert_eq!(widgets.component.get_seconds().as_str(), "08");
        assert!(widgets.draw());

        timer.toggle(now);
        let later = now + Duration::from_millis(1250);
        assert_eq!(widgets.set_pomodoro(&mut timer, later), Some(750));
        assert_eq!(widgets.component.get_countdown().as_str(), "24:59");
        assert!(widgets.component.get_running());

        let buttons = widgets.buttons();
        let point = |rect: Rect| Point {
            x: rect.left,
            y: rect.top,
        };
        assert!(buttons.action_at(point(buttons.toggle)) == Some(Button::Toggle));
        assert!(buttons.action_at(point(buttons.reset)) == Some(Button::Reset));
        assert!(
            buttons
                .action_at(Point {
                    x: buttons.toggle.right,
                    y: buttons.toggle.top
                })
                .is_none()
        );

        widgets.component.set_editing(true);
        assert!(widgets.draw());
        assert!(widgets.frame[0].alpha > 0);
        widgets.component.set_editing(false);
        assert!(widgets.draw());
        assert_eq!(widgets.frame[0].alpha, 0);
    }
}
