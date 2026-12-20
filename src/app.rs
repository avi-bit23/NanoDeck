use std::{cell::Cell, error::Error, path::Path, rc::Rc, time::Instant};

use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{EventLoopProxy, Platform, WindowAdapter};
use slint::{
    Color, ComponentHandle, PhysicalSize, PlatformError, SharedString, VecModel, platform,
};

use crate::desktop::{DesktopWidget, primary_work_area};
use crate::f1_widget::F1Widget;
use crate::launcher_widget::LauncherWidget;
use crate::layout::{ClockAppearance, ClockPreferences, Layout, default_rectangles};
use crate::media_widget::MediaWidget;
use crate::pomodoro::Pomodoro;
use crate::telemetry_widget::TelemetryWidget;
use crate::tray::{Event, Tray, TrayProxy};
use crate::win32::{LocalTime, Point, Rect};

slint::slint! {
    export { ClockWindow } from "../ui/clock.slint";
    export { PomodoroWindow } from "../ui/pomodoro.slint";
}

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

    pub(crate) fn dimensions(&self) -> (i32, i32) {
        (self.size.width as i32, self.size.height as i32)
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
    timer_surface: Surface,
    timer_component: PomodoroWindow,
    minute: Option<(u16, u16, bool)>,
    date: Option<(u16, u16)>,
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
        let window = platform.prepare_window();
        let timer_component = PomodoroWindow::new()?;
        let timer_surface = Surface::new(
            window,
            timer_component.get_widget_width(),
            timer_component.get_widget_height(),
        );
        timer_component.show()?;
        Ok(Self {
            surface,
            component,
            timer_surface,
            timer_component,
            minute: None,
            date: None,
            second: None,
            countdown_seconds: None,
        })
    }

    fn set_appearance(&self, appearance: &ClockAppearance) {
        if let Some([r, g, b]) = appearance.digit_color {
            self.component.set_digit_color(Color::from_rgb_u8(r, g, b));
        }
        if let Some([r, g, b]) = appearance.date_color {
            self.component.set_date_color(Color::from_rgb_u8(r, g, b));
        }
        if let Some(tagline) = &appearance.tagline {
            self.component.set_tagline(tagline.as_str().into());
        }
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
            let time = format!("{hour:02}{:02}", time.minute);
            let digits = [0, 1, 2, 3].map(|i| SharedString::from(&time[i..i + 1]));
            self.component
                .set_digits(Rc::new(VecModel::from(Vec::from(digits))).into());
            self.component.set_period_label(period.into());
            self.minute = Some(minute);
        }

        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let date = (time.day, time.day_of_week);
        if self.date != Some(date) {
            let (day, weekday) = date;
            let weekday = DAYS[usize::from(weekday)];
            self.component
                .set_date_stamp(format!("{weekday} {day:02}").into());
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
            self.timer_component
                .set_countdown(format!("{:02}:{:02}", seconds / 60, seconds % 60).into());
            self.countdown_seconds = Some(seconds);
        }

        let running = timer.is_running();
        let finished = timer.is_finished();
        if self.timer_component.get_running() != running {
            self.timer_component.set_running(running);
        }
        if self.timer_component.get_finished() != finished {
            self.timer_component.set_finished(finished);
        }

        running.then(|| {
            let fraction_ms = remaining.subsec_nanos().div_ceil(1_000_000);
            if fraction_ms == 0 { 1000 } else { fraction_ms }
        })
    }

    fn buttons(&self) -> [Rect; 2] {
        let top = self.timer_component.get_button_top() as i32;
        let width = self.timer_component.get_button_width() as i32;
        let bottom = top + self.timer_component.get_button_height() as i32;
        let bounds = |left| Rect {
            left,
            right: left + width,
            top,
            bottom,
        };
        [
            bounds(self.timer_component.get_toggle_left() as i32),
            bounds(self.timer_component.get_reset_left() as i32),
        ]
    }

    fn create_clock_window(
        &self,
        default: Point,
        saved: Option<Point>,
    ) -> std::io::Result<DesktopWidget> {
        DesktopWidget::new(
            self.surface.size.width,
            self.surface.size.height,
            default,
            saved,
            &[],
        )
    }

    fn create_pomodoro_window(
        &self,
        default: Point,
        saved: Option<Point>,
    ) -> std::io::Result<DesktopWidget> {
        DesktopWidget::new(
            self.timer_surface.size.width,
            self.timer_surface.size.height,
            default,
            saved,
            &self.buttons(),
        )
    }

    fn defaults(
        &self,
        telemetry: &TelemetryWidget,
        media: &MediaWidget,
        f1: &F1Widget,
        launcher: &LauncherWidget,
    ) -> std::io::Result<[Point; 6]> {
        Ok(self
            .default_widget_rectangles(primary_work_area()?, telemetry, media, f1, launcher)
            .map(|rect| Point {
                x: rect.left,
                y: rect.top,
            }))
    }

    fn default_widget_rectangles(
        &self,
        area: Rect,
        telemetry: &TelemetryWidget,
        media: &MediaWidget,
        f1: &F1Widget,
        launcher: &LauncherWidget,
    ) -> [Rect; 6] {
        let sizes = [
            self.surface.dimensions(),
            self.timer_surface.dimensions(),
            telemetry.card_size(),
            media.card_size(),
            f1.card_size(),
            launcher.card_size(),
        ];
        default_rectangles(
            area,
            sizes,
            self.component.get_desktop_inset() as i32,
            self.component.get_widget_gap() as i32,
        )
    }

    fn update(
        &mut self,
        desktops: [&mut DesktopWidget; 2],
        tray: &Tray,
        prefs: ClockPreferences,
        timer: &mut Pomodoro,
    ) -> std::io::Result<()> {
        let clock_delay = self.set_time(&LocalTime::now(), prefs);
        let timer_delay = self.set_pomodoro(timer, Instant::now());
        self.present(desktops)?;
        tray.schedule_clock(timer_delay.map_or(clock_delay, |delay| delay.min(clock_delay)))
    }

    fn present(&mut self, [clock, pomodoro]: [&mut DesktopWidget; 2]) -> std::io::Result<()> {
        let editing = self.component.get_editing();
        self.surface.present(clock, editing)?;
        self.timer_surface.present(pomodoro, editing)
    }

    fn show(
        &mut self,
        [clock, pomodoro]: [&mut DesktopWidget; 2],
        tray: &Tray,
        prefs: ClockPreferences,
        timer: &mut Pomodoro,
    ) -> std::io::Result<()> {
        self.surface.request_redraw();
        self.timer_surface.request_redraw();
        self.update([clock, pomodoro], tray, prefs, timer)?;
        let editing = self.component.get_editing();
        clock.show(editing)?;
        pomodoro.show(editing)
    }
}

fn save_layout(path: Option<&Path>, layout: &Layout) {
    if let Some(path) = path
        && let Err(error) = layout.save(path)
    {
        eprintln!("NanoDeck: could not save {}: {error}", path.display());
    }
}

fn relayout_defaults(
    widgets: &Widgets,
    telemetry: &TelemetryWidget,
    media: &MediaWidget,
    f1: &F1Widget,
    launcher: &LauncherWidget,
    desktops: [&DesktopWidget; 6],
    positions: [&mut Option<Point>; 6],
) -> std::io::Result<()> {
    let defaults = widgets.defaults(telemetry, media, f1, launcher)?;
    for ((window, saved), default) in desktops.into_iter().zip(positions).zip(defaults) {
        if saved.is_none() {
            window.move_to(default)?;
        }
    }
    Ok(())
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let path = Layout::path();
    let path = path.as_deref();
    let loaded = path.map_or(Ok(None), Layout::load);
    let should_save = loaded.as_ref().is_ok_and(|saved| saved.is_none());
    let mut layout = match loaded {
        Ok(saved) => saved.unwrap_or_default(),
        Err(error) => {
            eprintln!("NanoDeck: could not read the layout: {error}");
            Layout::default()
        }
    };
    let tray = Tray::new()?;
    let platform = WidgetPlatform::install(Some(tray.proxy()))?;
    let mut widgets = Widgets::new(&platform)?;
    widgets.set_appearance(&layout.appearance);
    let mut telemetry = TelemetryWidget::new(&platform)?;
    telemetry.refresh_battery();
    let mut media = MediaWidget::new(&platform)?;
    let mut f1 = F1Widget::new(&platform, path)?;
    let mut launcher = LauncherWidget::new(&platform, &layout.shortcuts)?;
    let mut timer = Pomodoro::default();
    let [
        clock_default,
        pomodoro_default,
        telemetry_default,
        media_default,
        f1_default,
        launcher_default,
    ] = widgets.defaults(&telemetry, &media, &f1, &launcher)?;
    let mut desktop = widgets.create_clock_window(clock_default, layout.position)?;
    let mut pomodoro_desktop =
        widgets.create_pomodoro_window(pomodoro_default, layout.pomodoro_position)?;
    let mut telemetry_desktop =
        telemetry.create_desktop_window(telemetry_default, layout.telemetry_position)?;
    let mut media_desktop = media.create_desktop_window(media_default, layout.media_position)?;
    let mut f1_desktop = f1.create_desktop_window(f1_default, layout.f1_position)?;
    let mut launcher_desktop =
        launcher.create_desktop_window(launcher_default, layout.launcher_position)?;
    tray.set_clock_preferences(layout.clock);
    tray.set_telemetry_visible(layout.telemetry_visible);
    tray.set_media_visible(layout.media_visible);
    tray.set_f1_visible(layout.f1_visible);
    tray.set_launcher_visible(layout.launcher_visible);
    if layout.visible {
        widgets.show(
            [&mut desktop, &mut pomodoro_desktop],
            &tray,
            layout.clock,
            &mut timer,
        )?;
    }
    if layout.telemetry_visible {
        telemetry.start(&mut telemetry_desktop, &tray)?;
    }
    if layout.media_visible {
        media.start(&mut media_desktop)?;
    }
    if layout.f1_visible {
        f1.show(&mut f1_desktop, &tray)?;
    }
    if layout.launcher_visible {
        launcher.show(&mut launcher_desktop, &tray)?;
    }
    if should_save {
        save_layout(path, &layout);
    }
    let mut editing = false;

    loop {
        match tray.next_event()? {
            Event::Quit => return Ok(()),
            Event::Toggle => {
                if layout.visible {
                    desktop.hide()?;
                    pomodoro_desktop.hide()?;
                    tray.stop_clock();
                } else {
                    widgets.show(
                        [&mut desktop, &mut pomodoro_desktop],
                        &tray,
                        layout.clock,
                        &mut timer,
                    )?;
                }
                layout.visible = !layout.visible;
                save_layout(path, &layout);
            }
            Event::ToggleTelemetry => {
                if layout.telemetry_visible {
                    telemetry.stop(&telemetry_desktop, &tray)?;
                } else {
                    telemetry.start(&mut telemetry_desktop, &tray)?;
                }
                layout.telemetry_visible = !layout.telemetry_visible;
                tray.set_telemetry_visible(layout.telemetry_visible);
                save_layout(path, &layout);
            }
            Event::ToggleMedia => {
                if layout.media_visible {
                    media.stop(&media_desktop)?;
                } else {
                    media.start(&mut media_desktop)?;
                }
                layout.media_visible = !layout.media_visible;
                tray.set_media_visible(layout.media_visible);
                save_layout(path, &layout);
            }
            Event::ToggleF1 => {
                if layout.f1_visible {
                    f1.hide(&f1_desktop, &tray)?;
                } else {
                    f1.show(&mut f1_desktop, &tray)?;
                }
                layout.f1_visible = !layout.f1_visible;
                tray.set_f1_visible(layout.f1_visible);
                save_layout(path, &layout);
            }
            Event::ToggleLauncher => {
                if layout.launcher_visible {
                    launcher.hide(&launcher_desktop, &tray)?;
                } else {
                    launcher.show(&mut launcher_desktop, &tray)?;
                }
                layout.launcher_visible = !layout.launcher_visible;
                tray.set_launcher_visible(layout.launcher_visible);
                save_layout(path, &layout);
            }
            Event::ToggleAutostart => {
                if let Err(error) = crate::autostart::toggle() {
                    eprintln!("NanoDeck: could not change Start with Windows: {error}");
                }
            }
            Event::ToggleEdit => {
                editing = !editing;
                desktop.set_editing(editing)?;
                pomodoro_desktop.set_editing(editing)?;
                telemetry_desktop.set_editing(editing)?;
                media_desktop.set_editing(editing)?;
                f1_desktop.set_editing(editing)?;
                launcher_desktop.set_editing(editing)?;
                tray.set_editing(editing);
                widgets.component.set_editing(editing);
                widgets.timer_component.set_editing(editing);
                telemetry.set_editing(editing);
                media.set_editing(editing);
                f1.set_editing(editing);
                launcher.set_editing(editing);
                if layout.visible {
                    widgets.present([&mut desktop, &mut pomodoro_desktop])?;
                    if !editing {
                        pomodoro_desktop.show_buttons()?;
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
                if layout.f1_visible {
                    f1.present(&mut f1_desktop)?;
                }
                if layout.launcher_visible {
                    launcher.present(&mut launcher_desktop)?;
                    if !editing {
                        launcher_desktop.show_buttons()?;
                    }
                }
            }
            Event::ResetLayout => {
                let defaults = widgets.defaults(&telemetry, &media, &f1, &launcher)?;
                let desktops = [
                    &desktop,
                    &pomodoro_desktop,
                    &telemetry_desktop,
                    &media_desktop,
                    &f1_desktop,
                    &launcher_desktop,
                ];
                for ((window, position), default) in
                    desktops.into_iter().zip(layout.positions()).zip(defaults)
                {
                    window.move_to(default)?;
                    *position = None;
                }
                save_layout(path, &layout);
            }
            Event::DragEnded(window) => {
                let desktops = [
                    &desktop,
                    &pomodoro_desktop,
                    &telemetry_desktop,
                    &media_desktop,
                    &f1_desktop,
                    &launcher_desktop,
                ];
                let target = desktops
                    .into_iter()
                    .zip(layout.positions())
                    .find(|(widget, _)| widget.owns(window));
                if let Some((widget, saved)) = target {
                    let position = Some(widget.place(widget.position()?)?);
                    if position != *saved {
                        *saved = position;
                        save_layout(path, &layout);
                    }
                }
            }
            event @ (Event::ToggleTwelveHour | Event::ToggleSeconds) => {
                match event {
                    Event::ToggleTwelveHour => layout.clock.twelve_hour = !layout.clock.twelve_hour,
                    _ => layout.clock.show_seconds = !layout.clock.show_seconds,
                }
                tray.set_clock_preferences(layout.clock);
                save_layout(path, &layout);
                if layout.visible {
                    widgets.update(
                        [&mut desktop, &mut pomodoro_desktop],
                        &tray,
                        layout.clock,
                        &mut timer,
                    )?;
                }
            }
            Event::ButtonPointer {
                window,
                point,
                pressed,
            } => {
                if !editing && layout.launcher_visible {
                    let over_add = launcher_desktop
                        .button_at_point(window, point)
                        .is_some_and(|button| launcher.is_add_button(Some(button)));
                    launcher.set_add_pointer(
                        over_add,
                        pressed && over_add,
                        &mut launcher_desktop,
                    )?;
                }
            }
            Event::ButtonReleased { window, start, end } if !editing => {
                if layout.visible
                    && let Some(button) = pomodoro_desktop.button_click(window, start, end)
                {
                    match button {
                        0 => timer.toggle(Instant::now()),
                        1 => timer.reset(),
                        _ => continue,
                    }
                    widgets.update(
                        [&mut desktop, &mut pomodoro_desktop],
                        &tray,
                        layout.clock,
                        &mut timer,
                    )?;
                } else if layout.media_visible
                    && let Some(button) = media_desktop.button_click(window, start, end)
                {
                    media.control(button);
                } else if layout.launcher_visible
                    && let Some(button) = launcher_desktop.button_click(window, start, end)
                {
                    launcher.click(button, &tray);
                    launcher.present(&mut launcher_desktop)?;
                }
            }
            Event::Invoke(callback) => {
                callback();
                if layout.media_visible {
                    media.present(&mut media_desktop)?;
                }
            }
            Event::Clock if layout.visible => widgets.update(
                [&mut desktop, &mut pomodoro_desktop],
                &tray,
                layout.clock,
                &mut timer,
            )?,
            Event::F1Tick if layout.f1_visible => {
                let before = f1.card_size();
                f1.tick(&mut f1_desktop, &tray)?;
                if before != f1.card_size() {
                    relayout_defaults(
                        &widgets,
                        &telemetry,
                        &media,
                        &f1,
                        &launcher,
                        [
                            &desktop,
                            &pomodoro_desktop,
                            &telemetry_desktop,
                            &media_desktop,
                            &f1_desktop,
                            &launcher_desktop,
                        ],
                        layout.positions(),
                    )?;
                }
            }
            Event::F1Data(update) => {
                f1.receive(update);
                if layout.f1_visible {
                    let before = f1.card_size();
                    f1.update(&mut f1_desktop, &tray)?;
                    if before != f1.card_size() {
                        relayout_defaults(
                            &widgets,
                            &telemetry,
                            &media,
                            &f1,
                            &launcher,
                            [
                                &desktop,
                                &pomodoro_desktop,
                                &telemetry_desktop,
                                &media_desktop,
                                &f1_desktop,
                                &launcher_desktop,
                            ],
                            layout.positions(),
                        )?;
                    }
                }
            }
            Event::LauncherData(update) => {
                launcher.receive(update, layout.launcher_visible, &tray);
                if layout.launcher_visible {
                    launcher.present(&mut launcher_desktop)?;
                }
            }
            Event::LauncherErrorTick if layout.launcher_visible => {
                launcher.refresh_error_timer(&tray);
                launcher.present(&mut launcher_desktop)?;
            }
            Event::Telemetry => {
                let before = telemetry.card_size();
                telemetry.update(&mut telemetry_desktop, &tray)?;
                if before != telemetry.card_size() {
                    relayout_defaults(
                        &widgets,
                        &telemetry,
                        &media,
                        &f1,
                        &launcher,
                        [
                            &desktop,
                            &pomodoro_desktop,
                            &telemetry_desktop,
                            &media_desktop,
                            &f1_desktop,
                            &launcher_desktop,
                        ],
                        layout.positions(),
                    )?;
                }
            }
            Event::ShellChanged => {
                let [
                    clock_default,
                    pomodoro_default,
                    telemetry_default,
                    media_default,
                    f1_default,
                    launcher_default,
                ] = widgets.defaults(&telemetry, &media, &f1, &launcher)?;
                desktop = widgets.create_clock_window(clock_default, layout.position)?;
                pomodoro_desktop =
                    widgets.create_pomodoro_window(pomodoro_default, layout.pomodoro_position)?;
                telemetry_desktop = telemetry
                    .create_desktop_window(telemetry_default, layout.telemetry_position)?;
                media_desktop =
                    media.create_desktop_window(media_default, layout.media_position)?;
                f1_desktop = f1.create_desktop_window(f1_default, layout.f1_position)?;
                launcher_desktop =
                    launcher.create_desktop_window(launcher_default, layout.launcher_position)?;
                desktop.set_editing(editing)?;
                pomodoro_desktop.set_editing(editing)?;
                telemetry_desktop.set_editing(editing)?;
                media_desktop.set_editing(editing)?;
                f1_desktop.set_editing(editing)?;
                launcher_desktop.set_editing(editing)?;
                if layout.visible {
                    widgets.show(
                        [&mut desktop, &mut pomodoro_desktop],
                        &tray,
                        layout.clock,
                        &mut timer,
                    )?;
                }
                if layout.telemetry_visible {
                    telemetry.show(&mut telemetry_desktop)?;
                }
                if layout.media_visible {
                    media.show(&mut media_desktop)?;
                }
                if layout.f1_visible {
                    f1.show(&mut f1_desktop, &tray)?;
                }
                if layout.launcher_visible {
                    launcher.show(&mut launcher_desktop, &tray)?;
                }
            }
            Event::Clock
            | Event::F1Tick
            | Event::LauncherErrorTick
            | Event::ButtonReleased { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;
    use std::time::Duration;

    #[test]
    fn defaults_fit_real_widget_windows_with_seconds_enabled() {
        let platform = WidgetPlatform::install(None).unwrap();
        let widgets = Widgets::new(&platform).unwrap();
        let telemetry = TelemetryWidget::new(&platform).unwrap();
        let media = MediaWidget::new(&platform).unwrap();
        let f1 = F1Widget::new(&platform, None).unwrap();
        let launcher = LauncherWidget::new(&platform, &Layout::default().shortcuts).unwrap();
        widgets.component.set_show_seconds(true);

        let sizes = [
            widgets.surface.dimensions(),
            widgets.timer_surface.dimensions(),
            telemetry.card_size(),
            media.card_size(),
            f1.card_size(),
            launcher.card_size(),
        ];
        assert_eq!(sizes[4], (340, 164));
        assert_eq!(sizes[5], (340, 160));
        assert!(sizes[1..].iter().all(|&(width, _)| width == 340));
        let stack_height = sizes.iter().map(|size| size.1).sum::<i32>() + 5 * 12 + 2 * 24;
        for height in [stack_height, stack_height - 1, 580, 500] {
            let area = Rect {
                left: -100,
                top: 10,
                right: if height == 500 { 1100 } else { 700 },
                bottom: 10 + height,
            };
            let rects = widgets.default_widget_rectangles(area, &telemetry, &media, &f1, &launcher);
            let mut column_start = 0;
            for (index, rect) in rects.iter().enumerate() {
                assert_eq!(
                    (rect.right - rect.left, rect.bottom - rect.top),
                    sizes[index]
                );
                assert!(rect.left >= area.left + 24 && rect.top >= area.top + 24);
                assert!(rect.right <= area.right - 24 && rect.bottom <= area.bottom - 24);
                if height == stack_height {
                    assert_eq!(rect.right, area.right - 24 - if index == 0 { 2 } else { 0 });
                    if index > 0 {
                        assert_eq!(rect.left, rects[1].left);
                    }
                }
                if index == 0 {
                    assert_eq!((rect.right, rect.top), (area.right - 26, area.top + 24));
                } else {
                    let previous = rects[index - 1];
                    if rect.top != previous.bottom + 12 {
                        assert_eq!(rect.top, area.top + 24);
                        let column_left = rects[column_start..index]
                            .iter()
                            .map(|other| other.left)
                            .min()
                            .unwrap();
                        assert_eq!(rect.right, column_left - 12);
                        column_start = index;
                    }
                }
                for other in &rects[..index] {
                    assert!(
                        rect.left >= other.right
                            || rect.right <= other.left
                            || rect.top >= other.bottom
                            || rect.bottom <= other.top
                    );
                }
            }
        }
    }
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
        let digits = |widgets: &Widgets| {
            widgets
                .component
                .get_digits()
                .iter()
                .map(|digit| digit.to_string())
                .collect::<String>()
        };

        assert_eq!(widgets.set_time(&time, prefs), 52_500);
        assert_eq!(widgets.set_pomodoro(&mut timer, now), None);
        assert_eq!(digits(&widgets), "2102");
        assert_eq!(widgets.component.get_date_stamp().as_str(), "Sat 05");
        assert_eq!(widgets.timer_component.get_countdown().as_str(), "25:00");
        assert!(!widgets.component.get_show_seconds());
        assert!(widgets.surface.draw());
        assert_eq!(widgets.surface.pixels()[0].alpha, 0);
        assert!(widgets.surface.pixels().iter().any(|pixel| pixel.alpha > 0));
        let width = widgets.surface.size.width as usize;
        assert!(
            widgets.surface.pixels()[..22 * width]
                .iter()
                .any(|pixel| pixel.alpha > 0)
        );
        let colon = |surface: &Surface| {
            surface
                .pixels()
                .chunks_exact(width)
                .map(|row| row[width / 2].alpha > 0)
                .skip(22)
                .collect::<Vec<_>>()
        };
        let first_colon = colon(&widgets.surface);
        assert_eq!(
            first_colon
                .windows(2)
                .filter(|pair| *pair == [false, true])
                .count(),
            2
        );

        time.second += 1;
        widgets.set_time(&time, prefs);
        assert!(!widgets.surface.draw());

        prefs.show_seconds = true;
        prefs.twelve_hour = true;
        assert_eq!(widgets.set_time(&time, prefs), 500);
        assert_eq!(digits(&widgets), "0902");
        assert_eq!(widgets.component.get_period_label().as_str(), "PM");
        assert_eq!(widgets.component.get_seconds().as_str(), "08");
        assert!(widgets.surface.draw());
        assert_eq!(colon(&widgets.surface), first_colon);

        timer.toggle(now);
        let later = now + Duration::from_millis(1250);
        assert_eq!(widgets.set_pomodoro(&mut timer, later), Some(750));
        assert_eq!(widgets.timer_component.get_countdown().as_str(), "24:59");
        assert!(widgets.timer_component.get_running());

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
