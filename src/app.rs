use std::{error::Error, path::Path, rc::Rc};

use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize, PlatformError, platform};

use crate::desktop::DesktopClock;
use crate::layout::Layout;
use crate::tray::{Event, Tray};
use crate::win32::{LocalTime, Point};

slint::slint! { export { ClockWindow } from "../ui/clock.slint"; }

struct ClockPlatform(Rc<MinimalSoftwareWindow>);

impl Platform for ClockPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

struct Clock {
    window: Rc<MinimalSoftwareWindow>,
    component: ClockWindow,
    size: PhysicalSize,
    frame: Vec<PremultipliedRgbaColor>,
    time: Option<(u16, u16, u16)>,
}

impl Clock {
    fn new() -> Result<Self, Box<dyn Error>> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        platform::set_platform(Box::new(ClockPlatform(window.clone())))?;
        let component = ClockWindow::new()?;
        let size = PhysicalSize::new(
            component.get_clock_width() as u32,
            component.get_clock_height() as u32,
        );
        window.set_size(size);
        component.show()?;
        Ok(Self {
            window,
            component,
            size,
            frame: vec![PremultipliedRgbaColor::default(); (size.width * size.height) as usize],
            time: None,
        })
    }

    fn set_time(&mut self, time: &LocalTime) {
        let digits = (time.hour, time.minute, time.second);
        if self.time != Some(digits) {
            let (hour, minute, second) = digits;
            self.component
                .set_time(format!("{hour:02}:{minute:02}:{second:02}").into());
            self.time = Some(digits);
        }
    }

    fn create_desktop_window(&self, saved: Option<Point>) -> std::io::Result<DesktopClock> {
        DesktopClock::new(self.size.width, self.size.height, self.inset(), saved)
    }

    fn inset(&self) -> i32 {
        self.component.get_desktop_inset() as i32
    }

    fn draw(&mut self, target: &mut [[u8; 4]]) -> bool {
        platform::update_timers_and_animations();
        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut self.frame, self.size.width as usize);
            for (pixel, bgra) in self.frame.iter().zip(target) {
                *bgra = [pixel.blue, pixel.green, pixel.red, pixel.alpha];
            }
        })
    }

    fn update(&mut self, desktop: &mut DesktopClock, tray: &Tray) -> std::io::Result<()> {
        let time = LocalTime::now();
        self.set_time(&time);
        self.present(desktop)?;
        tray.schedule_clock(1000 - u32::from(time.millis))
    }

    fn present(&mut self, desktop: &mut DesktopClock) -> std::io::Result<()> {
        if self.draw(desktop.pixels()) {
            desktop.present()?;
        }
        Ok(())
    }

    fn show(&mut self, desktop: &mut DesktopClock, tray: &Tray) -> std::io::Result<()> {
        self.window.request_redraw();
        self.update(desktop, tray)?;
        desktop.show()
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
    let mut clock = Clock::new()?;
    let mut desktop = clock.create_desktop_window(saved.map(|layout| layout.position))?;
    let mut layout = Layout {
        position: desktop.position()?,
        visible: saved.is_none_or(|layout| layout.visible),
    };
    if layout.visible {
        clock.show(&mut desktop, &tray)?;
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
                    clock.show(&mut desktop, &tray)?;
                }
                layout.visible = !layout.visible;
                save_layout(path, layout);
            }
            Event::ToggleEdit => {
                editing = !editing;
                desktop.set_editing(editing)?;
                tray.set_editing(editing);
                clock.component.set_editing(editing);
                if layout.visible {
                    clock.present(&mut desktop)?;
                }
            }
            Event::ResetLayout => {
                layout.position = desktop.place(None, clock.inset())?;
                save_layout(path, layout);
            }
            Event::DragEnded => {
                let position = desktop.place(Some(desktop.position()?), clock.inset())?;
                if position != layout.position {
                    layout.position = position;
                    save_layout(path, layout);
                }
            }
            Event::Clock if layout.visible => clock.update(&mut desktop, &tray)?,
            Event::ShellChanged => {
                desktop = clock.create_desktop_window(Some(layout.position))?;
                desktop.set_editing(editing)?;
                if layout.visible {
                    clock.show(&mut desktop, &tray)?;
                }
                let position = desktop.position()?;
                if position != layout.position {
                    layout.position = position;
                    save_layout(path, layout);
                }
            }
            Event::Clock => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_renders_transparent_pixels_and_skips_unchanged_time() {
        let mut clock = Clock::new().unwrap();
        let mut frame = vec![[0; 4]; clock.frame.len()];
        let mut time = LocalTime::default();
        time.hour = 9;
        time.minute = 2;
        time.second = 7;

        clock.set_time(&time);
        assert_eq!(clock.component.get_time().as_str(), "09:02:07");
        assert!(clock.draw(&mut frame));
        assert_eq!(frame[0], [0; 4]);
        assert!(frame.iter().any(|pixel| pixel[3] > 0));

        clock.set_time(&time);
        assert!(!clock.draw(&mut frame));

        let previous_frame = frame.clone();
        time.second += 1;
        clock.set_time(&time);
        assert!(clock.draw(&mut frame));
        assert_ne!(frame, previous_frame);

        clock.component.set_editing(true);
        assert!(clock.draw(&mut frame));
        assert!(frame[0][3] > frame[8][3]);
        assert!(frame[8][3] > 0);
        clock.component.set_editing(false);
        assert!(clock.draw(&mut frame));
        assert_eq!(frame[0], [0; 4]);
    }
}
