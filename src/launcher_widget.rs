use std::io;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use slint::{
    ComponentHandle, Image, Model, PlatformError, Rgba8Pixel, SharedPixelBuffer, VecModel,
};

use crate::app::{Surface, WidgetPlatform};
use crate::desktop::DesktopWidget;
use crate::launcher;
use crate::layout::{SHORTCUT_COUNT, Shortcut};
use crate::providers::media::Pixels;
use crate::tray::Tray;
use crate::win32::{Point, Rect};

slint::slint! { export { LauncherWindow, LauncherSlot } from "../ui/launcher.slint"; }

pub enum LauncherUpdate {
    Icon(usize, Pixels),
    Opened(usize, io::Result<()>),
}

pub struct LauncherWidget {
    surface: Surface,
    component: LauncherWindow,
    tiles: Rc<VecModel<LauncherSlot>>,
    shortcuts: [Shortcut; SHORTCUT_COUNT],
    launching: [bool; SHORTCUT_COUNT],
    errors: [Option<Instant>; SHORTCUT_COUNT],
    icons_requested: bool,
    has_empty_slot: bool,
}

impl LauncherWidget {
    pub fn new(
        platform: &WidgetPlatform,
        shortcuts: &[Shortcut; SHORTCUT_COUNT],
    ) -> Result<Self, PlatformError> {
        let window = platform.prepare_window();
        let component = LauncherWindow::new()?;
        let surface = Surface::new(
            window,
            component.get_widget_width(),
            component.get_widget_height(),
        );
        component.show()?;
        let has_empty_slot = shortcuts.iter().any(|shortcut| shortcut.label.is_none());
        let tiles = Rc::new(VecModel::from(
            shortcuts
                .iter()
                .map(|shortcut| LauncherSlot {
                    label: shortcut.label.as_deref().unwrap_or_default().into(),
                    icon: Image::default(),
                    has_icon: false,
                    failed: false,
                })
                .collect::<Vec<_>>(),
        ));
        component.set_slots(tiles.clone().into());
        component.set_has_empty_slot(has_empty_slot);
        component.show()?;
        Ok(Self {
            surface,
            component,
            tiles,
            shortcuts: shortcuts.clone(),
            launching: [false; SHORTCUT_COUNT],
            errors: [None; SHORTCUT_COUNT],
            icons_requested: false,
            has_empty_slot,
        })
    }

    pub fn card_size(&self) -> (i32, i32) {
        self.surface.dimensions()
    }

    fn buttons(&self) -> Vec<Rect> {
        let left = self.component.get_slot_left() as i32;
        let top = self.component.get_slot_top() as i32;
        let width = self.component.get_slot_width() as i32;
        let height = self.component.get_slot_height() as i32;
        let gap = self.component.get_slot_gap() as i32;
        let mut buttons: Vec<Rect> = self
            .shortcuts
            .iter()
            .enumerate()
            .filter_map(|(index, shortcut)| {
                shortcut.label.as_ref()?;
                let left = left + (index % 2) as i32 * (width + gap);
                let top = top + (index / 2) as i32 * (height + gap);
                Some(Rect {
                    left,
                    top,
                    right: left + width,
                    bottom: top + height,
                })
            })
            .collect();
        if self.has_empty_slot {
            let left = self.component.get_add_left() as i32;
            let top = self.component.get_add_top() as i32;
            let width = self.component.get_add_width() as i32;
            let height = self.component.get_add_height() as i32;
            buttons.push(Rect {
                left,
                top,
                right: left + width,
                bottom: top + height,
            });
        }
        buttons
    }

    fn configured_count(&self) -> usize {
        self.shortcuts
            .iter()
            .filter(|shortcut| shortcut.label.is_some())
            .count()
    }

    pub fn is_add_button(&self, index: Option<usize>) -> bool {
        self.has_empty_slot && index == Some(self.configured_count())
    }

    pub fn set_add_pointer(
        &mut self,
        hovered: bool,
        pressed: bool,
        desktop: &mut DesktopWidget,
    ) -> io::Result<()> {
        if self.component.get_add_hovered() != hovered
            || self.component.get_add_pressed() != pressed
        {
            self.component.set_add_hovered(hovered);
            self.component.set_add_pressed(pressed);
            self.present(desktop)?;
        }
        Ok(())
    }

    pub fn create_desktop_window(
        &self,
        default: Point,
        saved: Option<Point>,
    ) -> io::Result<DesktopWidget> {
        DesktopWidget::new(
            self.surface.size.width,
            self.surface.size.height,
            default,
            saved,
            &self.buttons(),
        )
    }

    pub fn set_editing(&self, editing: bool) {
        if editing {
            self.component.set_add_hovered(false);
            self.component.set_add_pressed(false);
        }
        self.component.set_editing(editing);
    }

    pub fn present(&mut self, desktop: &mut DesktopWidget) -> io::Result<()> {
        self.surface.present(desktop, self.component.get_editing())
    }

    pub fn show(&mut self, desktop: &mut DesktopWidget, tray: &Tray) -> io::Result<()> {
        self.request_icons(tray);
        self.surface.request_redraw();
        self.present(desktop)?;
        desktop.show(self.component.get_editing())
    }

    pub fn hide(&mut self, desktop: &DesktopWidget, tray: &Tray) -> io::Result<()> {
        tray.stop_launcher_error();
        self.component.set_add_hovered(false);
        self.component.set_add_pressed(false);
        self.clear_errors();
        desktop.hide()
    }

    pub fn click(&mut self, button: usize, tray: &Tray) {
        if self.is_add_button(Some(button)) {
            let _ = tray;
            self.component.set_add_pressed(false);
            let open = || {
                if let Err(error) = launcher::open_config() {
                    eprintln!("NanoDeck: could not open the Launcher config: {error}");
                }
            };
            if let Err(error) = thread::Builder::new()
                .name("NanoDeck Launcher config".into())
                .spawn(open)
            {
                eprintln!("NanoDeck: could not start the Launcher config worker: {error}");
            }
            return;
        }
        let Some((slot, shortcut)) = self
            .shortcuts
            .iter()
            .enumerate()
            .filter(|(_, shortcut)| shortcut.label.is_some())
            .nth(button)
        else {
            return;
        };
        if self.launching[slot] {
            return;
        }
        let Some(target) = shortcut.target.clone() else {
            self.mark_failed(slot, tray);
            return;
        };
        let proxy = tray.proxy();
        match thread::Builder::new()
            .name("NanoDeck Launcher".into())
            .spawn(move || {
                let _ =
                    proxy.launcher_update(LauncherUpdate::Opened(slot, launcher::open(&target)));
            }) {
            Ok(_) => self.launching[slot] = true,
            Err(error) => {
                eprintln!("NanoDeck: could not start the Launcher worker: {error}");
                self.mark_failed(slot, tray);
            }
        }
    }

    pub fn receive(&mut self, update: LauncherUpdate, visible: bool, tray: &Tray) {
        match update {
            LauncherUpdate::Icon(slot, pixels) => {
                if let Some(mut tile) = self.tiles.row_data(slot) {
                    let mut buffer =
                        SharedPixelBuffer::<Rgba8Pixel>::new(pixels.width, pixels.height);
                    buffer.make_mut_bytes().copy_from_slice(&pixels.rgba);
                    tile.icon = if pixels.premultiplied {
                        Image::from_rgba8_premultiplied(buffer)
                    } else {
                        Image::from_rgba8(buffer)
                    };
                    tile.has_icon = true;
                    self.tiles.set_row_data(slot, tile);
                }
            }
            LauncherUpdate::Opened(slot, result) => {
                self.launching[slot] = false;
                if let Err(error) = result {
                    eprintln!(
                        "NanoDeck: Launcher slot {} could not open: {error}",
                        slot + 1
                    );
                    if visible {
                        self.mark_failed(slot, tray);
                    }
                } else if self.errors[slot].take().is_some() {
                    self.set_error(slot, false);
                    self.refresh_error_timer(tray);
                }
            }
        }
    }

    pub fn refresh_error_timer(&mut self, tray: &Tray) {
        let now = Instant::now();
        for slot in 0..SHORTCUT_COUNT {
            if self.errors[slot].is_some_and(|deadline| deadline <= now) {
                self.errors[slot] = None;
                self.set_error(slot, false);
            }
        }
        if let Some(deadline) = self.errors.iter().flatten().min() {
            let delay = deadline.saturating_duration_since(now).as_millis() as u32 + 1;
            if let Err(error) = tray.schedule_launcher_error(delay) {
                eprintln!("NanoDeck: could not schedule the Launcher error timeout: {error}");
                self.clear_errors();
            }
        } else {
            tray.stop_launcher_error();
        }
    }

    fn mark_failed(&mut self, slot: usize, tray: &Tray) {
        self.errors[slot] = Some(Instant::now() + Duration::from_secs(2));
        self.set_error(slot, true);
        self.refresh_error_timer(tray);
    }

    fn clear_errors(&mut self) {
        for slot in 0..SHORTCUT_COUNT {
            if self.errors[slot].take().is_some() {
                self.set_error(slot, false);
            }
        }
    }

    fn set_error(&self, slot: usize, failed: bool) {
        if let Some(mut tile) = self.tiles.row_data(slot)
            && tile.failed != failed
        {
            tile.failed = failed;
            self.tiles.set_row_data(slot, tile);
        }
    }

    fn request_icons(&mut self, tray: &Tray) {
        if std::mem::replace(&mut self.icons_requested, true) {
            return;
        }
        let targets: Vec<_> = self
            .shortcuts
            .iter()
            .enumerate()
            .filter_map(|(slot, shortcut)| {
                if shortcut.icon && shortcut.label.is_some() {
                    Some((slot, shortcut.target.clone()?))
                } else {
                    None
                }
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        let proxy = tray.proxy();
        if let Err(error) = thread::Builder::new()
            .name("NanoDeck Launcher icons".into())
            .spawn(move || {
                for (slot, target) in targets {
                    if let Some(pixels) = launcher::icon(&target) {
                        let _ = proxy.launcher_update(LauncherUpdate::Icon(slot, pixels));
                    }
                }
            })
        {
            eprintln!("NanoDeck: could not start the Launcher icon worker: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::button_at;

    #[test]
    fn only_configured_tiles_have_hit_rectangles_and_error_text_repaints() {
        let platform = WidgetPlatform::install(None).unwrap();
        let mut shortcuts: [Shortcut; SHORTCUT_COUNT] = Default::default();
        shortcuts[0].label = Some("First".into());
        shortcuts[3].label = Some("Fourth".into());
        let mut widget = LauncherWidget::new(&platform, &shortcuts).unwrap();
        let buttons = widget.buttons();
        assert_eq!(buttons.len(), 3);
        assert_eq!(button_at(&buttons, Point { x: 20, y: 52 }), Some(0));
        assert_eq!(button_at(&buttons, Point { x: 180, y: 104 }), Some(1));
        assert_eq!(button_at(&buttons, Point { x: 260, y: 20 }), Some(2));
        assert!(widget.is_add_button(Some(2)));
        assert!(!widget.is_add_button(Some(0)));
        assert_eq!(button_at(&buttons, Point { x: 180, y: 52 }), None);
        assert_eq!(button_at(&buttons, Point { x: 20, y: 104 }), None);
        assert_eq!(button_at(&buttons, Point { x: 169, y: 52 }), None);
        assert!(widget.surface.draw());
        assert_eq!(widget.surface.pixels()[0].alpha, 0);
        widget.set_error(3, true);
        assert!(widget.tiles.row_data(3).unwrap().failed);
        assert!(widget.surface.draw());
        widget.set_error(3, true);
        assert!(!widget.surface.draw());

        let full: [Shortcut; SHORTCUT_COUNT] = std::array::from_fn(|index| Shortcut {
            label: Some(format!("Slot {}", index + 1)),
            target: None,
            icon: false,
        });
        let full_widget = LauncherWidget::new(&platform, &full).unwrap();
        assert_eq!(full_widget.buttons().len(), 4);
        assert!(!full_widget.is_add_button(Some(4)));
        assert!(!full_widget.component.get_has_empty_slot());
    }

    #[test]
    #[ignore = "requires an interactive Windows Explorer session"]
    fn launcher_round_trip_uses_the_windows_shell_and_clears_a_failed_slot() {
        use slint::platform::EventLoopProxy;
        use std::{fs, path::Path};

        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("launcher test {}", std::process::id()));
        fs::create_dir_all(&fixture).unwrap();
        let script = fixture.join("open test.cmd");
        let marker = fixture.join("opened.txt");
        fs::write(&script, "@echo off\r\necho opened> \"%~dp0opened.txt\"\r\n").unwrap();

        let tray = Tray::new().unwrap();
        let platform = WidgetPlatform::install(Some(tray.proxy())).unwrap();
        let mut shortcuts: [Shortcut; SHORTCUT_COUNT] = Default::default();
        shortcuts[0].label = Some("Run test script".into());
        shortcuts[0].target = Some(script.to_str().unwrap().into());
        shortcuts[2].label = Some("Missing target".into());
        shortcuts[2].target = Some(fixture.join("absent.exe").to_str().unwrap().into());
        let mut widget = LauncherWidget::new(&platform, &shortcuts).unwrap();
        let mut desktop = widget
            .create_desktop_window(Point { x: 24, y: 24 }, None)
            .unwrap();
        widget.show(&mut desktop, &tray).unwrap();

        let timeout = tray.proxy();
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(8));
            let _ = timeout.quit_event_loop();
        });
        widget.click(0, &tray);
        widget.click(1, &tray);
        let mut script_opened = false;
        let mut error_seen = false;
        loop {
            match tray.next_event().unwrap() {
                crate::tray::Event::LauncherData(update) => {
                    if let LauncherUpdate::Opened(0, result) = &update {
                        assert!(result.is_ok(), "{result:?}");
                        script_opened = true;
                    }
                    widget.receive(update, true, &tray);
                    error_seen |= widget.tiles.row_data(2).unwrap().failed;
                }
                crate::tray::Event::LauncherErrorTick => widget.refresh_error_timer(&tray),
                crate::tray::Event::Quit => panic!("Launcher shell test timed out"),
                _ => {}
            }
            widget.present(&mut desktop).unwrap();
            if script_opened && error_seen && !widget.tiles.row_data(2).unwrap().failed {
                assert_eq!(fs::read_to_string(marker).unwrap().trim(), "opened");
                break;
            }
        }
        assert!(crate::autostart::enabled().is_ok());
    }
}
