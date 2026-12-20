use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, Sender};

use slint::{EventLoopError, platform::EventLoopProxy};

use crate::autostart;
use crate::f1_widget::F1Update;
use crate::launcher_widget::LauncherUpdate;
use crate::win32::{Hwnd, Point, Rect, error, instance};

const WM_NULL: u32 = 0;
const WM_CLOSE: u32 = 0x0010;
const WM_TIMECHANGE: u32 = 0x001e;
const WM_CONTEXTMENU: u32 = 0x007b;
const WM_TIMER: u32 = 0x0113;
const WM_POWERBROADCAST: u32 = 0x0218;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
const NIN_SELECT: u32 = 0x0400;
const NIN_KEYSELECT: u32 = 0x0401;
const TRAY_CALLBACK: u32 = 0x8001;
const CLOCK_TIMER: usize = 1;
const TELEMETRY_TIMER: usize = 2;
const F1_TIMER: usize = 3;
const LAUNCHER_ERROR_TIMER: usize = 4;

const TRAY_ICON: u32 = 1;
const IDI_APPLICATION: usize = 32512;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETFOCUS: u32 = 3;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 0x01;
const NIF_ICON: u32 = 0x02;
const NIF_TIP: u32 = 0x04;
const NIF_SHOWTIP: u32 = 0x80;
const NOTIFYICON_VERSION_4: u32 = 4;

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const TPM_RIGHTBUTTON: u32 = 0x0002;
const TPM_NONOTIFY: u32 = 0x0080;
const TPM_RETURNCMD: u32 = 0x0100;
const MF_CHECKED: u32 = 0x0008;
const MF_GRAYED: u32 = 0x0001;
const MENU_TOGGLE: usize = 1;
const MENU_QUIT: usize = 2;
const MENU_EDIT: usize = 3;
const MENU_RESET: usize = 4;
const MENU_CLOCK_12H: usize = 5;
const MENU_SECONDS: usize = 6;
const MENU_TELEMETRY: usize = 7;
const MENU_MEDIA: usize = 8;
const MENU_F1: usize = 9;
const MENU_LAUNCHER: usize = 10;
const MENU_AUTOSTART: usize = 11;

thread_local! {
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static MENU_OPEN: Cell<bool> = const { Cell::new(false) };
    static EDITING: Cell<bool> = const { Cell::new(false) };
    static TELEMETRY_VISIBLE: Cell<bool> = const { Cell::new(true) };
    static MEDIA_VISIBLE: Cell<bool> = const { Cell::new(true) };
    static F1_VISIBLE: Cell<bool> = const { Cell::new(true) };
    static LAUNCHER_VISIBLE: Cell<bool> = const { Cell::new(true) };
    static CLOCK_PREFERENCES: Cell<crate::layout::ClockPreferences> = Cell::new(crate::layout::ClockPreferences::default());
}

pub enum Event {
    Toggle,
    ToggleTelemetry,
    ToggleMedia,
    ToggleF1,
    ToggleLauncher,
    ToggleAutostart,
    Quit,
    Clock,
    Telemetry,
    F1Tick,
    F1Data(F1Update),
    LauncherErrorTick,
    LauncherData(LauncherUpdate),
    ShellChanged,
    ToggleEdit,
    ResetLayout,
    DragEnded(Hwnd),
    ToggleTwelveHour,
    ToggleSeconds,
    ButtonReleased {
        window: Hwnd,
        start: Point,
        end: Point,
    },
    ButtonPointer {
        window: Hwnd,
        point: Point,
        pressed: bool,
    },
    Invoke(Box<dyn FnOnce() + Send>),
}

enum LoopRequest {
    Invoke(Box<dyn FnOnce() + Send>),
    F1Data(F1Update),
    LauncherData(LauncherUpdate),
    Quit,
}

#[derive(Clone)]
pub struct TrayProxy {
    window: usize,
    sender: Sender<LoopRequest>,
}

impl TrayProxy {
    pub fn f1_data(&self, update: F1Update) -> Result<(), EventLoopError> {
        self.post(LoopRequest::F1Data(update))
    }

    pub fn launcher_update(&self, update: LauncherUpdate) -> Result<(), EventLoopError> {
        self.post(LoopRequest::LauncherData(update))
    }

    fn post(&self, request: LoopRequest) -> Result<(), EventLoopError> {
        self.sender
            .send(request)
            .map_err(|_| EventLoopError::EventLoopTerminated)?;
        // SAFETY: PostMessageW is thread-safe. This carries no pointers or owned payload.
        if unsafe { PostMessageW(self.window as Hwnd, WM_NULL, 0, 0) } == 0 {
            return Err(EventLoopError::EventLoopTerminated);
        }
        Ok(())
    }
}

impl EventLoopProxy for TrayProxy {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        self.post(LoopRequest::Quit)
    }

    fn invoke_from_event_loop(
        &self,
        callback: Box<dyn FnOnce() + Send>,
    ) -> Result<(), EventLoopError> {
        self.post(LoopRequest::Invoke(callback))
    }
}

pub struct Tray {
    window: Hwnd,
    module: *mut c_void,
    class: u16,
    requests: Receiver<LoopRequest>,
    proxy: TrayProxy,
}

impl Tray {
    pub fn new() -> io::Result<Self> {
        let module = instance()?;
        let taskbar_created = wide("TaskbarCreated");
        // SAFETY: The name is nul-terminated UTF-16 and lives through the call.
        let taskbar_created = unsafe { RegisterWindowMessageW(taskbar_created.as_ptr()) };
        if taskbar_created == 0 {
            return Err(error("register TaskbarCreated"));
        }
        TASKBAR_CREATED.set(taskbar_created);

        let class_name = wide("NanoDeckTray");
        let class = WindowClass {
            style: 0,
            procedure: Some(window_proc),
            class_extra: 0,
            window_extra: 0,
            module,
            icon: null_mut(),
            cursor: null_mut(),
            background: null_mut(),
            menu_name: null(),
            class_name: class_name.as_ptr(),
        };
        // SAFETY: The class uses a valid module, Win32 callback and terminated name.
        let class = unsafe { RegisterClassW(&class) };
        if class == 0 {
            return Err(error("register NanoDeck tray window class"));
        }

        let class_name = usize::from(class) as *const u16;
        // SAFETY: Win32 accepts the registered atom in the class argument. The popup
        // is an unowned, hidden top-level window, so it receives shell broadcasts.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class_name,
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                null_mut(),
            )
        };
        if window.is_null() {
            let failure = error("create NanoDeck tray window");
            // SAFETY: The class was registered above and has no windows after the failure.
            unsafe { UnregisterClassW(class_name, module) };
            return Err(failure);
        }

        let (sender, requests) = mpsc::channel();
        let tray = Self {
            window,
            module,
            class,
            requests,
            proxy: TrayProxy {
                window: window as usize,
                sender,
            },
        };
        register_icon(window)?;
        Ok(tray)
    }

    pub fn next_event(&self) -> io::Result<Event> {
        // SAFETY: Message contains integers and nullable raw pointers, so zero is valid.
        let mut message: Message = unsafe { std::mem::zeroed() };
        loop {
            if let Some(event) = EVENTS.with_borrow_mut(VecDeque::pop_front) {
                return Ok(event);
            }
            if let Ok(request) = self.requests.try_recv() {
                return Ok(match request {
                    LoopRequest::Invoke(callback) => Event::Invoke(callback),
                    LoopRequest::F1Data(update) => Event::F1Data(update),
                    LoopRequest::LauncherData(update) => Event::LauncherData(update),
                    LoopRequest::Quit => Event::Quit,
                });
            }

            // SAFETY: Message is writable, and the null HWND selects the whole UI thread.
            match unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } {
                -1 => return Err(error("read NanoDeck window message")),
                0 => return Ok(Event::Quit),
                _ => {
                    // SAFETY: GetMessageW populated this message on the owning thread.
                    unsafe {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }
        }
    }

    pub fn schedule_clock(&self, delay_ms: u32) -> io::Result<()> {
        self.schedule(CLOCK_TIMER, delay_ms)
    }

    pub fn schedule_telemetry(&self, delay_ms: u32) -> io::Result<()> {
        self.schedule(TELEMETRY_TIMER, delay_ms)
    }

    pub fn schedule_f1(&self) -> io::Result<()> {
        self.schedule(F1_TIMER, 60_000)
    }

    pub fn schedule_launcher_error(&self, delay_ms: u32) -> io::Result<()> {
        self.schedule(LAUNCHER_ERROR_TIMER, delay_ms)
    }

    fn schedule(&self, timer: usize, delay_ms: u32) -> io::Result<()> {
        // SAFETY: The tray HWND belongs to this thread. No callback pointer is supplied.
        if unsafe { SetTimer(self.window, timer, delay_ms, None) } == 0 {
            return Err(error("schedule NanoDeck widget tick"));
        }
        Ok(())
    }

    pub fn stop_clock(&self) {
        stop_timer(self.window, CLOCK_TIMER);
    }

    pub fn stop_telemetry(&self) {
        stop_timer(self.window, TELEMETRY_TIMER);
    }

    pub fn stop_f1(&self) {
        stop_timer(self.window, F1_TIMER);
    }

    pub fn stop_launcher_error(&self) {
        stop_timer(self.window, LAUNCHER_ERROR_TIMER);
    }

    pub fn set_telemetry_visible(&self, visible: bool) {
        TELEMETRY_VISIBLE.set(visible);
    }

    pub fn set_media_visible(&self, visible: bool) {
        MEDIA_VISIBLE.set(visible);
    }

    pub fn set_f1_visible(&self, visible: bool) {
        F1_VISIBLE.set(visible);
    }

    pub fn set_launcher_visible(&self, visible: bool) {
        LAUNCHER_VISIBLE.set(visible);
    }

    pub fn proxy(&self) -> TrayProxy {
        self.proxy.clone()
    }

    pub fn set_editing(&self, editing: bool) {
        EDITING.set(editing);
    }

    pub fn set_clock_preferences(&self, preferences: crate::layout::ClockPreferences) {
        CLOCK_PREFERENCES.set(preferences);
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let icon = NotifyIconData::new(self.window);
        self.stop_clock();
        self.stop_telemetry();
        self.stop_f1();
        self.stop_launcher_error();
        // SAFETY: The live tray HWND and registered class belong to the current thread.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &icon);
            DestroyWindow(self.window);
            UnregisterClassW(usize::from(self.class) as *const u16, self.module);
        }
        EVENTS.with_borrow_mut(VecDeque::clear);
    }
}

extern "system" fn window_proc(window: Hwnd, message: u32, wparam: usize, lparam: isize) -> isize {
    match message {
        TRAY_CALLBACK => {
            if matches!(
                lparam as u32 & 0xffff,
                WM_CONTEXTMENU | NIN_SELECT | NIN_KEYSELECT
            ) && !MENU_OPEN.replace(true)
            {
                show_menu(window);
                MENU_OPEN.set(false);
            }
        }
        WM_CLOSE => queue_event(window, Event::Quit),
        WM_TIMECHANGE => queue_event(window, Event::Clock),
        WM_POWERBROADCAST if wparam == PBT_APMRESUMEAUTOMATIC => {
            queue_event(window, Event::Clock);
            return 1;
        }
        WM_TIMER if wparam == CLOCK_TIMER => {
            stop_timer(window, CLOCK_TIMER);
            EVENTS.with_borrow_mut(|events| events.push_back(Event::Clock));
        }
        WM_TIMER if wparam == TELEMETRY_TIMER => {
            stop_timer(window, TELEMETRY_TIMER);
            EVENTS.with_borrow_mut(|events| events.push_back(Event::Telemetry));
        }
        WM_TIMER if wparam == F1_TIMER => {
            stop_timer(window, F1_TIMER);
            EVENTS.with_borrow_mut(|events| events.push_back(Event::F1Tick));
        }
        WM_TIMER if wparam == LAUNCHER_ERROR_TIMER => {
            stop_timer(window, LAUNCHER_ERROR_TIMER);
            EVENTS.with_borrow_mut(|events| events.push_back(Event::LauncherErrorTick));
        }
        taskbar_created if taskbar_created != 0 && taskbar_created == TASKBAR_CREATED.get() => {
            let _ = register_icon(window);
            queue_event(window, Event::ShellChanged);
        }
        _ => {
            // SAFETY: Pass the original system message and arguments to the default procedure.
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
    }
    0
}

fn stop_timer(window: Hwnd, timer: usize) {
    // SAFETY: The caller owns the window on this thread and the ID identifies its timer.
    unsafe { KillTimer(window, timer) };
}

pub fn queue_event(window: Hwnd, event: Event) {
    EVENTS.with_borrow_mut(|events| events.push_back(event));
    // SAFETY: A pointer-free message wakes GetMessageW when the event was sent synchronously.
    unsafe { PostMessageW(window, WM_NULL, 0, 0) };
}

fn register_icon(window: Hwnd) -> io::Result<()> {
    let mut icon = NotifyIconData::new(window);
    icon.flags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    icon.callback_message = TRAY_CALLBACK;
    // SAFETY: This resource ID with a null instance requests a shared system icon.
    icon.icon = unsafe { LoadIconW(null_mut(), IDI_APPLICATION as *const u16) };
    if icon.icon.is_null() {
        return Err(error("load NanoDeck tray icon"));
    }
    for (slot, character) in icon.tip.iter_mut().zip("NanoDeck".encode_utf16()) {
        *slot = character;
    }

    // SAFETY: The sized icon struct owns its tooltip and refers to valid HWND and HICON handles.
    if unsafe {
        Shell_NotifyIconW(NIM_ADD, &icon) == 0 && Shell_NotifyIconW(NIM_MODIFY, &icon) == 0
    } {
        return Err(io::Error::other(
            "Windows could not add the NanoDeck tray icon",
        ));
    }
    icon.version = NOTIFYICON_VERSION_4;
    // SAFETY: The icon was added or found above, and the version field is set for this call.
    if unsafe { Shell_NotifyIconW(NIM_SETVERSION, &icon) } == 0 {
        return Err(io::Error::other(
            "Windows could not set the NanoDeck tray icon version",
        ));
    }
    Ok(())
}

fn show_menu(window: Hwnd) {
    let toggle = wide("Show/Hide");
    let telemetry = wide(if TELEMETRY_VISIBLE.get() {
        "Hide System Telemetry"
    } else {
        "Show System Telemetry"
    });
    let media = wide(if MEDIA_VISIBLE.get() {
        "Hide Now Playing"
    } else {
        "Show Now Playing"
    });
    let f1 = wide(if F1_VISIBLE.get() {
        "Hide F1 Countdown"
    } else {
        "Show F1 Countdown"
    });
    let launcher = wide(if LAUNCHER_VISIBLE.get() {
        "Hide Launcher"
    } else {
        "Show Launcher"
    });
    let start_with_windows = wide("Start with Windows");
    let autostart_flags = match autostart::enabled() {
        Ok(true) => MF_CHECKED,
        Ok(false) => 0,
        Err(error) => {
            eprintln!("NanoDeck: could not read Start with Windows: {error}");
            MF_GRAYED
        }
    };
    let edit = wide("Edit Layout");
    let reset = wide("Reset Layout");
    let quit = wide("Quit");
    let twelve_hour = wide("12-hour clock");
    let seconds = wide("Show seconds");
    let preferences = CLOCK_PREFERENCES.get();
    let twelve_hour_flags = if preferences.twelve_hour {
        MF_CHECKED
    } else {
        0
    };
    let seconds_flags = if preferences.show_seconds {
        MF_CHECKED
    } else {
        0
    };
    let edit_flags = if EDITING.get() { MF_CHECKED } else { 0 };
    // SAFETY: CreatePopupMenu takes no inputs and returns an owned menu handle or null.
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }

    // SAFETY: The menu is live and the item names are terminated UTF-16 strings.
    let populated = unsafe {
        AppendMenuW(menu, 0, MENU_TOGGLE, toggle.as_ptr()) != 0
            && AppendMenuW(menu, 0, MENU_TELEMETRY, telemetry.as_ptr()) != 0
            && AppendMenuW(menu, 0, MENU_MEDIA, media.as_ptr()) != 0
            && AppendMenuW(menu, 0, MENU_F1, f1.as_ptr()) != 0
            && AppendMenuW(menu, 0, MENU_LAUNCHER, launcher.as_ptr()) != 0
            && AppendMenuW(menu, edit_flags, MENU_EDIT, edit.as_ptr()) != 0
            && AppendMenuW(menu, 0, MENU_RESET, reset.as_ptr()) != 0
            && AppendMenuW(
                menu,
                twelve_hour_flags,
                MENU_CLOCK_12H,
                twelve_hour.as_ptr(),
            ) != 0
            && AppendMenuW(menu, seconds_flags, MENU_SECONDS, seconds.as_ptr()) != 0
            && AppendMenuW(
                menu,
                autostart_flags,
                MENU_AUTOSTART,
                start_with_windows.as_ptr(),
            ) != 0
            && AppendMenuW(menu, 0, MENU_QUIT, quit.as_ptr()) != 0
    };
    let selected = match (populated, menu_position(window)) {
        (true, Some(position)) => {
            // SAFETY: The owner HWND and HMENU live through the native modal popup.
            unsafe {
                SetForegroundWindow(window);
                TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                    position.x,
                    position.y,
                    0,
                    window,
                    null(),
                ) as usize
            }
        }
        _ => 0,
    };

    // SAFETY: TrackPopupMenu has returned and the popup belongs to this function.
    unsafe { DestroyMenu(menu) };
    let event = match selected {
        MENU_TOGGLE => Some(Event::Toggle),
        MENU_TELEMETRY => Some(Event::ToggleTelemetry),
        MENU_MEDIA => Some(Event::ToggleMedia),
        MENU_F1 => Some(Event::ToggleF1),
        MENU_LAUNCHER => Some(Event::ToggleLauncher),
        MENU_AUTOSTART => Some(Event::ToggleAutostart),
        MENU_EDIT => Some(Event::ToggleEdit),
        MENU_RESET => Some(Event::ResetLayout),
        MENU_CLOCK_12H => Some(Event::ToggleTwelveHour),
        MENU_SECONDS => Some(Event::ToggleSeconds),
        MENU_QUIT => Some(Event::Quit),
        _ => None,
    };
    if let Some(event) = event {
        EVENTS.with_borrow_mut(|events| events.push_back(event));
    }
    let icon = NotifyIconData::new(window);
    // SAFETY: The tray HWND and icon ID are live. WM_NULL ends the menu's foreground turn.
    unsafe {
        PostMessageW(window, WM_NULL, 0, 0);
        Shell_NotifyIconW(NIM_SETFOCUS, &icon);
    }
}

fn menu_position(window: Hwnd) -> Option<Point> {
    let identifier = NotifyIconIdentifier {
        size: size_of::<NotifyIconIdentifier>() as u32,
        window,
        id: TRAY_ICON,
        guid: Guid::default(),
    };
    let mut rect = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: The sized identifier names the tray icon, and RECT is writable.
    if unsafe { Shell_NotifyIconGetRect(&identifier, &mut rect) } == 0 {
        return Some(Point {
            x: rect.left,
            y: rect.top,
        });
    }

    let mut cursor = Point { x: 0, y: 0 };
    // SAFETY: The cursor output points to a live writable POINT.
    (unsafe { GetCursorPos(&mut cursor) } != 0).then_some(cursor)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[repr(C)]
#[derive(Default)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
struct NotifyIconData {
    size: u32,
    window: Hwnd,
    id: u32,
    flags: u32,
    callback_message: u32,
    icon: *mut c_void,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: Guid,
    balloon_icon: *mut c_void,
}

impl NotifyIconData {
    fn new(window: Hwnd) -> Self {
        // SAFETY: This C struct contains only integer data and nullable raw pointers.
        let mut data: Self = unsafe { std::mem::zeroed() };
        data.size = size_of::<Self>() as u32;
        data.window = window;
        data.id = TRAY_ICON;
        data
    }
}

#[repr(C)]
struct NotifyIconIdentifier {
    size: u32,
    window: Hwnd,
    id: u32,
    guid: Guid,
}

#[repr(C)]
struct Message {
    window: Hwnd,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    point: Point,
    private: u32,
}

#[repr(C)]
struct WindowClass {
    style: u32,
    procedure: Option<extern "system" fn(Hwnd, u32, usize, isize) -> isize>,
    class_extra: i32,
    window_extra: i32,
    module: *mut c_void,
    icon: *mut c_void,
    cursor: *mut c_void,
    background: *mut c_void,
    menu_name: *const u16,
    class_name: *const u16,
}

// SAFETY: These declarations match the User32 ABI and use C-layout Win32 structs.
#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn UnregisterClassW(class: *const u16, module: *mut c_void) -> i32;
    fn CreateWindowExW(
        extended_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Hwnd,
        menu: *mut c_void,
        module: *mut c_void,
        parameter: *mut c_void,
    ) -> Hwnd;
    fn DestroyWindow(window: Hwnd) -> i32;
    fn DefWindowProcW(window: Hwnd, message: u32, wparam: usize, lparam: isize) -> isize;
    fn GetMessageW(message: *mut Message, window: Hwnd, min: u32, max: u32) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn PostMessageW(window: Hwnd, message: u32, wparam: usize, lparam: isize) -> i32;
    fn SetTimer(
        window: Hwnd,
        id: usize,
        delay: u32,
        callback: Option<extern "system" fn(Hwnd, u32, usize, u32)>,
    ) -> usize;
    fn KillTimer(window: Hwnd, id: usize) -> i32;
    fn LoadIconW(module: *mut c_void, resource: *const u16) -> *mut c_void;
    fn CreatePopupMenu() -> *mut c_void;
    fn AppendMenuW(menu: *mut c_void, flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenu(
        menu: *mut c_void,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        window: Hwnd,
        exclude: *const Rect,
    ) -> i32;
    fn DestroyMenu(menu: *mut c_void) -> i32;
    fn SetForegroundWindow(window: Hwnd) -> i32;
    fn GetCursorPos(point: *mut Point) -> i32;
}

// SAFETY: These declarations match the Shell32 ABI and use C-layout Win32 structs.
#[link(name = "shell32")]
unsafe extern "system" {
    fn Shell_NotifyIconW(message: u32, data: *const NotifyIconData) -> i32;
    fn Shell_NotifyIconGetRect(identifier: *const NotifyIconIdentifier, rect: *mut Rect) -> i32;
}
