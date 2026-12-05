use std::{cell::Cell, error::Error, path::Path, rc::Rc, time::Instant};

use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{EventLoopProxy, Platform, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize, PlatformError, platform};

use crate::desktop::DesktopWidget;
use crate::layout::{ClockPreferences, Layout};
use crate::media_widget::MediaWidget;
use crate::pomodoro::Pomodoro;
use crate::telemetry_widget::TelemetryWidget;
use crate::tray::{Event, Tray, TrayProxy};
use crate::win32::{LocalTime, Point, Rect};

slint::slint! { export { ClockWindow } from "../ui/clock.slint"; }

#[derive(Clone)]
pub(crate) struct WidgetPlatform {
    next_window: Rc<Cell<Option<Rc<MinimalSoftwareWindow>>>>,
    proxy: Option<TrayProxy>,
}

impl Platform for WidgetPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        self.next_window
            .take()
            .map(|window| window as Rc<dyn WindowAdapter>)
            .ok_or_else(|| PlatformError::Other("No NanoDeck software window prepared".into()))
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        self.proxy
            .clone()
            .map(|proxy| Box::new(proxy) as Box<dyn EventLoopProxy>)
    }
}

impl WidgetPlatform {
    pub(crate) fn install(proxy: Option<TrayProxy>) -> Result<Self, platform::SetPlatformError> {
        let platform = Self {
            next_window: Rc::default(),
            proxy,
        };
        platform::set_platform(Box::new(platform.clone()))?;
        Ok(platform)
    }

    pub(crate) fn prepare_window(&self) -> Rc<MinimalSoftwareWindow> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        self.next_window.set(Some(window.clone()));
        window
    }
}

pub(crate) struct Surface {
    window: Rc<MinimalSoftwareWindow>,
    pub(crate) size: PhysicalSize,
    frame: Vec<PremultipliedRgbaColor>,
}

impl Surface {
    pub(crate) fn new(window: Rc<MinimalSoftwareWindow>, width: f32, height: f32) -> Self {
        let size = PhysicalSize::new(width as u32, height as u32);
        window.set_size(size);
        Self {
            window,
            size,
            frame: vec![PremultipliedRgbaColor::default(); (size.width * size.height) as usize],
        }
    }

    pub(crate) fn request_redraw(&self) {
        self.window.request_redraw();
    }

    pub(crate) fn draw(&mut self) -> bool {
        platform::update_timers_and_animations();
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut self.frame, self.size.width as usize);
        })
    }

    #[cfg(test)]
    pub(crate) fn pixels(&self) -> &[PremultipliedRgbaColor] {
        &self.frame
    }

    pub(crate) fn present(
        &mut self,
        desktop: &mut DesktopWidget,
        editing: bool,
    ) -> std::io::Result<()> {
        if self.draw() {
            desktop.present(
                self.frame.iter().map(|p| [p.blue, p.green, p.red, p.alpha]),
                editing,
            )?;
        }
        Ok(())
    }
}

struct Widgets {
    surface: Surface,
    component: ClockWindow,
    minute: Option<(u16, u16, bool)>,
    date: Option<(u16, u16, u16, u16)>,
    second: Option<u16>,
    countdown_seconds: Option<u64>,
}

impl Widgets {
    fn new(platform: &WidgetPlatform) -> Result<Self, Box<dyn Error>> {
        let window = platform.prepare_window();
        let component = ClockWindow::new()?;
        let surface = Surface::new(
            window,
            component.get_widget_width(),
            component.get_widget_height(),
        );
        component.show()?;
        Ok(Self {
            surface,
            component,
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

    fn buttons(&self) -> [Rect; 2] {
        let top = self.component.get_button_top() as i32;
        let width = self.component.get_button_width() as i32;
        let bottom = top + self.component.get_button_height() as i32;
        let bounds = |left| Rect {
            left,
            right: left + width,
            top,
            bottom,
        };
        [
            bounds(self.component.get_toggle_left() as i32),
            bounds(self.component.get_reset_left() as i32),
        ]
    }

    fn create_desktop_window(&self, saved: Option<Point>) -> std::io::Result<DesktopWidget> {
        DesktopWidget::new(
            self.surface.size.width,
            self.surface.size.height,
            self.inset(),
            saved,
            &self.buttons(),
        )
    }

    fn inset(&self) -> Point {
        let inset = self.component.get_desktop_inset() as i32;
        Point { x: inset, y: inset }
    }

    fn update(
        &mut self,
        desktop: &mut DesktopWidget,
        tray: &Tray,
        prefs: ClockPreferences,
        timer: &mut Pomodoro,
    ) -> std::io::Result<()> {
        let clock_delay = self.set_time(&LocalTime::now(), prefs);
        let timer_delay = self.set_pomodoro(timer, Instant::now());
        self.present(desktop)?;
        tray.schedule_clock(timer_delay.map_or(clock_delay, |delay| delay.min(clock_delay)))
    }

    fn present(&mut self, desktop: &mut DesktopWidget) -> std::io::Result<()> {
        self.surface.present(desktop, self.component.get_editing())
    }

    fn show(
        &mut self,
        desktop: &mut DesktopWidget,
        tray: &Tray,
        prefs: ClockPreferences,
        timer: &mut Pomodoro,
    ) -> std::io::Result<()> {
        self.surface.request_redraw();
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
    let platform = WidgetPlatform::install(Some(tray.proxy()))?;
    let mut widgets = Widgets::new(&platform)?;
    let mut telemetry = TelemetryWidget::new(&platform)?;
    let mut media = MediaWidget::new(&platform)?;
    let mut timer = Pomodoro::default();
    let mut desktop = widgets.create_desktop_window(saved.map(|layout| layout.position))?;
    let mut telemetry_desktop =
        telemetry.create_desktop_window(saved.and_then(|layout| layout.telemetry_position))?;
    let mut media_desktop =
        media.create_desktop_window(saved.and_then(|layout| layout.media_position))?;
    let mut layout = Layout {
        position: desktop.position()?,
        visible: saved.is_none_or(|layout| layout.visible),
        clock: saved.map_or_else(ClockPreferences::default, |layout| layout.clock),
        telemetry_position: Some(telemetry_desktop.position()?),
        telemetry_visible: saved.is_none_or(|layout| layout.telemetry_visible),
        media_position: Some(media_desktop.position()?),
        media_visible: saved.is_none_or(|layout| layout.media_visible),
    };
    tray.set_clock_preferences(layout.clock);
    tray.set_telemetry_visible(layout.telemetry_visible);
    tray.set_media_visible(layout.media_visible);
    if layout.visible {
        widgets.show(&mut desktop, &tray, layout.clock, &mut timer)?;
    }
    if layout.telemetry_visible {
        telemetry.start(&mut telemetry_desktop, &tray)?;
    }
    if layout.media_visible {
        media.start(&mut media_desktop)?;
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
            Event::ToggleTelemetry => {
                if layout.telemetry_visible {
                    telemetry.stop(&telemetry_desktop, &tray)?;
                } else {
                    telemetry.start(&mut telemetry_desktop, &tray)?;
                }
                layout.telemetry_visible = !layout.telemetry_visible;
                tray.set_telemetry_visible(layout.telemetry_visible);
                save_layout(path, layout);
            }
            Event::ToggleMedia => {
                if layout.media_visible {
                    media.stop(&media_desktop)?;
                } else {
                    media.start(&mut media_desktop)?;
                }
                layout.media_visible = !layout.media_visible;
                tray.set_media_visible(layout.media_visible);
                save_layout(path, layout);
            }
            Event::ToggleEdit => {
                editing = !editing;
                desktop.set_editing(editing)?;
                telemetry_desktop.set_editing(editing)?;
                media_desktop.set_editing(editing)?;
                tray.set_editing(editing);
                widgets.component.set_editing(editing);
                telemetry.set_editing(editing);
                media.set_editing(editing);
                if layout.visible {
                    widgets.present(&mut desktop)?;
                    if !editing {
                        desktop.show_buttons()?;
                    }
                }
                if layout.telemetry_visible {
                    telemetry.present(&mut telemetry_desktop)?;
                }
                if layout.media_visible {
                    media.present(&mut media_desktop)?;
                    if !editing {
                        media_desktop.show_buttons()?;
                    }
                }
            }
            Event::ResetLayout => {
                layout.position = desktop.place(None, widgets.inset())?;
                layout.telemetry_position = Some(telemetry_desktop.place(None, telemetry.inset())?);
                layout.media_position = Some(media_desktop.place(None, media.inset())?);
                save_layout(path, layout);
            }
            Event::DragEnded(window) if desktop.owns(window) => {
                let position = desktop.place(Some(desktop.position()?), widgets.inset())?;
                if position != layout.position {
                    layout.position = position;
                    save_layout(path, layout);
                }
            }
            Event::DragEnded(window) if telemetry_desktop.owns(window) => {
                let position = telemetry_desktop
                    .place(Some(telemetry_desktop.position()?), telemetry.inset())?;
                if Some(position) != layout.telemetry_position {
                    layout.telemetry_position = Some(position);
                    save_layout(path, layout);
                }
            }
            Event::DragEnded(window) if media_desktop.owns(window) => {
                let position =
                    media_desktop.place(Some(media_desktop.position()?), media.inset())?;
                if Some(position) != layout.media_position {
                    layout.media_position = Some(position);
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
            Event::ButtonReleased { window, start, end } if !editing => {
                if layout.visible
                    && let Some(button) = desktop.button_click(window, start, end)
                {
                    match button {
                        0 => timer.toggle(Instant::now()),
                        1 => timer.reset(),
                        _ => continue,
                    }
                    widgets.update(&mut desktop, &tray, layout.clock, &mut timer)?;
                } else if layout.media_visible
                    && let Some(button) = media_desktop.button_click(window, start, end)
                {
                    media.control(button);
                }
            }
            Event::Invoke(callback) => {
                callback();
                if layout.media_visible {
                    media.present(&mut media_desktop)?;
                }
            }
            Event::Clock if layout.visible => {
                widgets.update(&mut desktop, &tray, layout.clock, &mut timer)?
            }
            Event::Telemetry => telemetry.update(&mut telemetry_desktop, &tray)?,
            Event::ShellChanged => {
                desktop = widgets.create_desktop_window(Some(layout.position))?;
                telemetry_desktop = telemetry.create_desktop_window(layout.telemetry_position)?;
                media_desktop = media.create_desktop_window(layout.media_position)?;
                desktop.set_editing(editing)?;
                telemetry_desktop.set_editing(editing)?;
                media_desktop.set_editing(editing)?;
                if layout.visible {
                    widgets.show(&mut desktop, &tray, layout.clock, &mut timer)?;
                }
                if layout.telemetry_visible {
                    telemetry.show(&mut telemetry_desktop)?;
                }
                if layout.media_visible {
                    media.show(&mut media_desktop)?;
                }
                let position = desktop.position()?;
                let telemetry_position = Some(telemetry_desktop.position()?);
                let media_position = Some(media_desktop.position()?);
                if position != layout.position
                    || telemetry_position != layout.telemetry_position
                    || media_position != layout.media_position
                {
                    layout.position = position;
                    layout.telemetry_position = telemetry_position;
                    layout.media_position = media_position;
                    save_layout(path, layout);
                }
            }
            Event::Clock | Event::DragEnded(_) | Event::ButtonReleased { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn renders_cards_and_only_repaints_for_visible_changes() {
        let platform = WidgetPlatform::install(None).unwrap();
        let mut widgets = Widgets::new(&platform).unwrap();
        let _telemetry = TelemetryWidget::new(&platform).unwrap();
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
        assert!(widgets.surface.draw());
        assert_eq!(widgets.surface.pixels()[0].alpha, 0);
        assert!(widgets.surface.pixels().iter().any(|pixel| pixel.alpha > 0));

        time.second += 1;
        widgets.set_time(&time, prefs);
        assert!(!widgets.surface.draw());

        prefs.show_seconds = true;
        prefs.twelve_hour = true;
        assert_eq!(widgets.set_time(&time, prefs), 500);
        assert_eq!(widgets.component.get_time().as_str(), "09:02");
        assert_eq!(widgets.component.get_period_label().as_str(), "PM");
        assert_eq!(widgets.component.get_seconds().as_str(), "08");
        assert!(widgets.surface.draw());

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
        use crate::desktop::button_at;
        assert_eq!(button_at(&buttons, point(buttons[0])), Some(0));
        assert_eq!(button_at(&buttons, point(buttons[1])), Some(1));
        assert!(
            button_at(
                &buttons,
                Point {
                    x: buttons[0].right,
                    y: buttons[0].top
                }
            )
            .is_none()
        );

        widgets.component.set_editing(true);
        assert!(widgets.surface.draw());
        assert!(widgets.surface.pixels()[0].alpha > 0);
        widgets.component.set_editing(false);
        assert!(widgets.surface.draw());
        assert_eq!(widgets.surface.pixels()[0].alpha, 0);
    }
}
