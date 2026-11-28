use std::cell::Cell;
use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::ptr::{null, null_mut};

use crate::layout::clamp_position;
use crate::tray::{Event, queue_event};
use crate::win32::{Hwnd, Point, Rect, error, instance};

const SPI_GETWORKAREA: u32 = 0x0030;
const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_TOPMOST: i32 = 0x0000_0008;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const GW_HWNDPREV: u32 = 3;
const GWL_EXSTYLE: i32 = -20;
const MONITOR_DEFAULTTONEAREST: u32 = 2;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_FRAMECHANGED: u32 = 0x0020;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SWP_HIDEWINDOW: u32 = 0x0080;
const SWP_NOOWNERZORDER: u32 = 0x0200;
const ULW_ALPHA: u32 = 0x0000_0002;
const AC_SRC_OVER: u8 = 0;
const AC_SRC_ALPHA: u8 = 1;
const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;
const WM_CANCELMODE: u32 = 0x001f;
const WM_NCHITTEST: u32 = 0x0084;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_CAPTURECHANGED: u32 = 0x0215;
const HTCLIENT: isize = 1;
const CLOCK_SUBCLASS: usize = 1;

#[repr(C)]
struct Size {
    width: i32,
    height: i32,
}

#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

#[repr(C)]
struct BlendFunction {
    operation: u8,
    flags: u8,
    opacity: u8,
    alpha_format: u8,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits_per_pixel: u16,
    compression: u32,
    image_size: u32,
    x_pixels_per_meter: i32,
    y_pixels_per_meter: i32,
    colors_used: u32,
    colors_important: u32,
}

type Handle = *mut c_void;

// SAFETY: These declarations match the User32 ABI and use C-layout Win32 structs.
#[link(name = "user32")]
unsafe extern "system" {
    fn GetShellWindow() -> Hwnd;
    fn GetWindow(window: Hwnd, command: u32) -> Hwnd;
    fn GetWindowLongW(window: Hwnd, index: i32) -> i32;
    fn SetWindowLongW(window: Hwnd, index: i32, value: i32) -> i32;
    fn GetWindowRect(window: Hwnd, rect: *mut Rect) -> i32;
    fn GetWindowDpiAwarenessContext(window: Hwnd) -> Handle;
    fn SetThreadDpiAwarenessContext(context: Handle) -> Handle;
    fn MonitorFromRect(rect: *const Rect, flags: u32) -> Handle;
    fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> i32;
    fn SystemParametersInfoW(action: u32, parameter: u32, data: *mut c_void, flags: u32) -> i32;
    fn GetCursorPos(point: *mut Point) -> i32;
    fn SetCapture(window: Hwnd) -> Hwnd;
    fn GetCapture() -> Hwnd;
    fn ReleaseCapture() -> i32;
    fn CreateWindowExW(
        extended_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        owner: Hwnd,
        menu: Handle,
        instance: Handle,
        parameters: *mut c_void,
    ) -> Hwnd;
    fn DestroyWindow(window: Hwnd) -> i32;
    fn SetWindowPos(
        window: Hwnd,
        after: Hwnd,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    fn UpdateLayeredWindow(
        window: Hwnd,
        screen: Handle,
        position: *const Point,
        size: *const Size,
        source_dc: Handle,
        source_point: *const Point,
        key: u32,
        blend: *const BlendFunction,
        flags: u32,
    ) -> i32;
}

type SubclassProc = extern "system" fn(Hwnd, u32, usize, isize, usize, usize) -> isize;

// SAFETY: These declarations match the Common Controls window subclassing API.
#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(window: Hwnd, procedure: SubclassProc, id: usize, data: usize) -> i32;
    fn RemoveWindowSubclass(window: Hwnd, procedure: SubclassProc, id: usize) -> i32;
    fn DefSubclassProc(window: Hwnd, message: u32, wparam: usize, lparam: isize) -> isize;
}

// SAFETY: These declarations match the GDI32 ABI and use C-layout bitmap structs.
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(source: Handle) -> Handle;
    fn CreateDIBSection(
        dc: Handle,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: Handle,
        offset: u32,
    ) -> Handle;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn DeleteDC(dc: Handle) -> i32;
}

pub struct DesktopClock {
    window: Hwnd,
    desktop: Hwnd,
    bitmap: Bitmap,
    size: Size,
}

impl DesktopClock {
    pub fn new(width: u32, height: u32, inset: i32, saved: Option<Point>) -> io::Result<Self> {
        let dimensions_error = || io::Error::new(io::ErrorKind::InvalidInput, "Invalid clock size");
        let size = Size {
            width: i32::try_from(width).map_err(|_| dimensions_error())?,
            height: i32::try_from(height).map_err(|_| dimensions_error())?,
        };
        let pixel_count = (width as usize)
            .checked_mul(height as usize)
            .filter(|&count| count > 0 && count <= isize::MAX as usize / 4)
            .ok_or_else(dimensions_error)?;
        let bitmap = Bitmap::new(&size, pixel_count)?;
        // SAFETY: GetShellWindow takes no arguments and returns a borrowed shell HWND.
        let desktop = unsafe { GetShellWindow() };
        if desktop.is_null() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Windows Explorer desktop is unavailable",
            ));
        }
        let application = instance()?;

        let _dpi = DpiContext::for_window(desktop)?;
        let position = layout_position(saved, &size, inset)?;
        let window = create_clock_window(desktop, application, &size, position)?;
        Ok(Self {
            window,
            desktop,
            bitmap,
            size,
        })
    }

    pub fn position(&self) -> io::Result<Point> {
        let _dpi = DpiContext::for_window(self.window)?;
        window_position(self.window)
    }

    pub fn place(&self, saved: Option<Point>, inset: i32) -> io::Result<Point> {
        let _dpi = DpiContext::for_window(self.window)?;
        let position = layout_position(saved, &self.size, inset)?;
        if window_position(self.window)? != position {
            move_window(self.window, position)?;
        }
        Ok(position)
    }

    pub fn set_editing(&self, editing: bool) -> io::Result<()> {
        if !editing {
            finish_drag(self.window);
        }
        // SAFETY: This window belongs to the current thread and has nonzero extended styles.
        // Preserve the layering, activation and task switcher styles while changing hit testing.
        unsafe {
            let style = GetWindowLongW(self.window, GWL_EXSTYLE);
            let transparent = WS_EX_TRANSPARENT as i32;
            let updated = if editing {
                style & !transparent
            } else {
                style | transparent
            };
            if updated != style {
                if SetWindowLongW(self.window, GWL_EXSTYLE, updated) == 0 {
                    return Err(error("SetWindowLongW(clock hit testing)"));
                }
                if SetWindowPos(
                    self.window,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOSIZE
                        | SWP_NOMOVE
                        | SWP_NOACTIVATE
                        | SWP_NOZORDER
                        | SWP_NOOWNERZORDER
                        | SWP_FRAMECHANGED,
                ) == 0
                {
                    return Err(error("SetWindowPos(clock hit testing)"));
                }
            }
        }
        Ok(())
    }

    pub fn pixels(&mut self) -> &mut [[u8; 4]] {
        // SAFETY: The selected top-down 32-bpp DIB has exactly this initialized pixel storage.
        // This borrow is exclusive and the bitmap lives until DesktopClock is dropped.
        unsafe { std::slice::from_raw_parts_mut(self.bitmap.pixels, self.bitmap.len) }
    }

    pub fn present(&self) -> io::Result<()> {
        let source = Point { x: 0, y: 0 };
        let blend = BlendFunction {
            operation: AC_SRC_OVER,
            flags: 0,
            opacity: 255,
            alpha_format: AC_SRC_ALPHA,
        };
        // SAFETY: The window and selected DIB belong to this thread. All pointers passed to
        // UpdateLayeredWindow refer to live values for the duration of this call.
        let updated = unsafe {
            UpdateLayeredWindow(
                self.window,
                null_mut(),
                null(),
                &self.size,
                self.bitmap.dc,
                &source,
                0,
                &blend,
                ULW_ALPHA,
            )
        };
        if updated == 0 {
            return Err(error("UpdateLayeredWindow"));
        }
        Ok(())
    }

    pub fn show(&self) -> io::Result<()> {
        // Win+D raises the shell desktop. Place the popup immediately above it so a tray
        // toggle works in that state and the owner moves the clock when the desktop changes.
        // SAFETY: User32 only inspects the desktop and its preceding window here.
        let (after, flags) = unsafe {
            let previous = GetWindow(self.desktop, GW_HWNDPREV);
            if previous == self.window {
                (null_mut(), SWP_SHOWWINDOW | SWP_NOZORDER)
            } else if previous.is_null()
                || GetWindowLongW(previous, GWL_EXSTYLE) & WS_EX_TOPMOST != 0
            {
                // HWND_TOP keeps a non-topmost window below the topmost band.
                (null_mut(), SWP_SHOWWINDOW)
            } else {
                (previous, SWP_SHOWWINDOW)
            }
        };
        self.set_visibility(after, flags)
    }

    pub fn hide(&self) -> io::Result<()> {
        finish_drag(self.window);
        self.set_visibility(null_mut(), SWP_HIDEWINDOW | SWP_NOZORDER)
    }

    fn set_visibility(&self, after: Hwnd, flags: u32) -> io::Result<()> {
        // SAFETY: This HWND belongs to this thread. The flags preserve its dimensions and
        // position and prevent activation.
        let changed = unsafe {
            SetWindowPos(
                self.window,
                after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | flags,
            )
        };
        if changed == 0 {
            return Err(error("SetWindowPos(clock visibility)"));
        }
        Ok(())
    }
}

impl Drop for DesktopClock {
    fn drop(&mut self) {
        finish_drag(self.window);
        // SAFETY: This destroys the clock on its creating thread before its DIB is freed.
        unsafe {
            RemoveWindowSubclass(self.window, clock_proc, CLOCK_SUBCLASS);
            DestroyWindow(self.window);
        }
    }
}

struct DpiContext(Handle);

impl DpiContext {
    fn for_window(window: Hwnd) -> io::Result<Self> {
        // SAFETY: The caller supplies a live Win32 window. User32 returns its DPI context.
        let context = unsafe { GetWindowDpiAwarenessContext(window) };
        if context.is_null() {
            return Err(error("GetWindowDpiAwarenessContext"));
        }
        // SAFETY: Apply the context returned by User32 on the current thread.
        let previous = unsafe { SetThreadDpiAwarenessContext(context) };
        if previous.is_null() {
            return Err(error("SetThreadDpiAwarenessContext"));
        }
        Ok(Self(previous))
    }
}

impl Drop for DpiContext {
    fn drop(&mut self) {
        // SAFETY: Restore the context returned on this same thread.
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

fn layout_position(saved: Option<Point>, size: &Size, inset: i32) -> io::Result<Point> {
    if let Some(position) = saved {
        let bounds = Rect {
            left: position.x,
            top: position.y,
            right: position.x.saturating_add(size.width),
            bottom: position.y.saturating_add(size.height),
        };
        let mut info = MonitorInfo {
            size: size_of::<MonitorInfo>() as u32,
            monitor: Rect::default(),
            work: Rect::default(),
            flags: 0,
        };
        // SAFETY: The RECT is readable, and the sized MONITORINFO is writable for User32.
        let found = unsafe {
            let monitor = MonitorFromRect(&bounds, MONITOR_DEFAULTTONEAREST);
            !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0
        };
        if found {
            return Ok(clamp_position(
                position,
                &info.work,
                size.width,
                size.height,
            ));
        }
    }

    let mut area = Rect::default();
    // SAFETY: SPI_GETWORKAREA writes a RECT, which this pointer provides.
    if unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut Rect).cast(), 0) } == 0
    {
        return Err(error("SystemParametersInfoW(SPI_GETWORKAREA)"));
    }
    let position = saved.unwrap_or(Point {
        x: area.right.saturating_sub(size.width).saturating_sub(inset),
        y: area.top.saturating_add(inset),
    });
    Ok(clamp_position(position, &area, size.width, size.height))
}

fn create_clock_window(
    desktop: Hwnd,
    application: Handle,
    size: &Size,
    origin: Point,
) -> io::Result<Hwnd> {
    let static_class: Vec<_> = "Static\0".encode_utf16().collect();
    // SAFETY: The shell handle owns the popup, and the class name is terminated UTF-16.
    let window = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            static_class.as_ptr(),
            null(),
            WS_POPUP,
            origin.x,
            origin.y,
            size.width,
            size.height,
            desktop,
            null_mut(),
            application,
            null_mut(),
        )
    };
    if window.is_null() {
        return Err(error("CreateWindowExW(clock)"));
    }
    // SAFETY: The window and subclass procedure both live on the UI thread.
    if unsafe { SetWindowSubclass(window, clock_proc, CLOCK_SUBCLASS, 0) } == 0 {
        // SAFETY: Clean up the just-created window on this thread.
        unsafe { DestroyWindow(window) };
        return Err(io::Error::other("could not subclass NanoDeck clock window"));
    }
    Ok(window)
}

fn window_position(window: Hwnd) -> io::Result<Point> {
    let mut rect = Rect::default();
    // SAFETY: The caller supplies a live HWND and rect is writable.
    if unsafe { GetWindowRect(window, &mut rect) } == 0 {
        return Err(error("GetWindowRect(clock)"));
    }
    Ok(Point {
        x: rect.left,
        y: rect.top,
    })
}

fn move_window(window: Hwnd, point: Point) -> io::Result<()> {
    // SAFETY: The window belongs to this UI thread. Move it without changing its activation,
    // size or desktop stacking order.
    if unsafe {
        SetWindowPos(
            window,
            null_mut(),
            point.x,
            point.y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )
    } == 0
    {
        return Err(error("SetWindowPos(clock position)"));
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Drag {
    window: Hwnd,
    cursor: Point,
    origin: Point,
}

thread_local! {
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
}

fn cursor_position() -> Option<Point> {
    let mut cursor = Point::default();
    // SAFETY: cursor provides writable storage for a POINT.
    (unsafe { GetCursorPos(&mut cursor) } != 0).then_some(cursor)
}

fn finish_drag(window: Hwnd) {
    if DRAG.get().is_some_and(|drag| drag.window == window) {
        DRAG.set(None);
        // SAFETY: Capture is only released if this UI thread still owns it for the clock.
        unsafe {
            if GetCapture() == window {
                ReleaseCapture();
            }
        }
        queue_event(window, Event::DragEnded);
    }
}

extern "system" fn clock_proc(
    window: Hwnd,
    message: u32,
    wparam: usize,
    lparam: isize,
    _id: usize,
    _data: usize,
) -> isize {
    match message {
        // The layered window handles click-through with WS_EX_TRANSPARENT outside edit mode.
        WM_NCHITTEST => return HTCLIENT,
        WM_LBUTTONDOWN => {
            // SAFETY: This is the live clock HWND invoking its own subclass procedure.
            let editable =
                unsafe { GetWindowLongW(window, GWL_EXSTYLE) } & WS_EX_TRANSPARENT as i32 == 0;
            if editable
                && let (Some(cursor), Ok(origin)) = (cursor_position(), window_position(window))
            {
                // SAFETY: SetCapture targets a window on this UI thread.
                unsafe { SetCapture(window) };
                DRAG.set(Some(Drag {
                    window,
                    cursor,
                    origin,
                }));
            }
            return 0;
        }
        WM_MOUSEMOVE | WM_LBUTTONUP => {
            if let Some(drag) = DRAG.get().filter(|drag| drag.window == window)
                && let Some(cursor) = cursor_position()
            {
                let position = Point {
                    x: drag
                        .origin
                        .x
                        .saturating_add(cursor.x.saturating_sub(drag.cursor.x)),
                    y: drag
                        .origin
                        .y
                        .saturating_add(cursor.y.saturating_sub(drag.cursor.y)),
                };
                if window_position(window).is_ok_and(|current| current != position) {
                    let _ = move_window(window, position);
                }
            }
            if message == WM_LBUTTONUP {
                finish_drag(window);
            }
            return 0;
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => finish_drag(window),
        _ => {}
    }
    // SAFETY: Forward the original subclass message and parameters to the next procedure.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

struct Bitmap {
    dc: Handle,
    dib: Handle,
    previous: Handle,
    pixels: *mut [u8; 4],
    len: usize,
}

impl Bitmap {
    fn new(size: &Size, len: usize) -> io::Result<Self> {
        let info = BitmapInfo {
            header: BitmapInfoHeader {
                size: size_of::<BitmapInfoHeader>() as u32,
                width: size.width,
                height: -size.height,
                planes: 1,
                bits_per_pixel: 32,
                compression: BI_RGB,
                image_size: 0,
                x_pixels_per_meter: 0,
                y_pixels_per_meter: 0,
                colors_used: 0,
                colors_important: 0,
            },
            colors: [0],
        };
        // SAFETY: The buffer description and output pointer are valid for CreateDIBSection. A
        // 32-bpp BI_RGB row is exactly width * 4 bytes. The DC and DIB are owned by this thread.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(error("CreateCompatibleDC"));
            }
            let mut bits = null_mut();
            let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if dib.is_null() {
                let err = error("CreateDIBSection");
                DeleteDC(dc);
                return Err(err);
            }
            let previous = SelectObject(dc, dib);
            if previous.is_null() {
                let err = error("SelectObject(bitmap)");
                DeleteObject(dib);
                DeleteDC(dc);
                return Err(err);
            }
            let pixels = bits.cast::<[u8; 4]>();
            pixels.write_bytes(0, len);
            Ok(Self {
                dc,
                dib,
                previous,
                pixels,
                len,
            })
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: The original bitmap belongs to this DC. Restore it before deleting our DIB,
        // then free the owned memory DC on its creating thread.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.dib);
            DeleteDC(self.dc);
        }
    }
}
