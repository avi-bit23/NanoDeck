use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::ptr::{null, null_mut};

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
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SWP_HIDEWINDOW: u32 = 0x0080;
const SWP_NOOWNERZORDER: u32 = 0x0200;
const ULW_ALPHA: u32 = 0x0000_0002;
const AC_SRC_OVER: u8 = 0;
const AC_SRC_ALPHA: u8 = 1;
const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;

#[repr(C)]
struct Size {
    width: i32,
    height: i32,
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
    fn GetWindowDpiAwarenessContext(window: Hwnd) -> Handle;
    fn SetThreadDpiAwarenessContext(context: Handle) -> Handle;
    fn SystemParametersInfoW(action: u32, parameter: u32, data: *mut c_void, flags: u32) -> i32;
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
    pub fn new(width: u32, height: u32, inset: i32) -> io::Result<Self> {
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

        // SAFETY: The shell handle came from User32. Its DPI context keeps the new window's
        // placement in the same coordinate space as the primary monitor's work area.
        let previous_context = unsafe {
            let context = GetWindowDpiAwarenessContext(desktop);
            if context.is_null() {
                return Err(error("GetWindowDpiAwarenessContext"));
            }
            let previous = SetThreadDpiAwarenessContext(context);
            if previous.is_null() {
                return Err(error("SetThreadDpiAwarenessContext"));
            }
            previous
        };
        let window = create_clock_window(desktop, application, &size, inset);
        // SAFETY: This restores the valid context returned on this thread by User32 above.
        unsafe { SetThreadDpiAwarenessContext(previous_context) };
        Ok(Self {
            window: window?,
            desktop,
            bitmap,
            size,
        })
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
        // SAFETY: This destroys the clock on its creating thread before its DIB is freed.
        unsafe { DestroyWindow(self.window) };
    }
}

fn create_clock_window(
    desktop: Hwnd,
    application: Handle,
    size: &Size,
    inset: i32,
) -> io::Result<Hwnd> {
    let static_class: Vec<_> = "Static\0".encode_utf16().collect();
    let mut area = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: SPI_GETWORKAREA writes a RECT, which this pointer provides. The shell handle is
    // the owner of the popup. The system Static class needs no custom procedure or creation data.
    unsafe {
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut Rect).cast(), 0) == 0 {
            return Err(error("SystemParametersInfoW(SPI_GETWORKAREA)"));
        }
        let origin = Point {
            x: area
                .right
                .saturating_sub(size.width)
                .saturating_sub(inset)
                .max(area.left),
            y: area.top.saturating_add(inset),
        };
        let window = CreateWindowExW(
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
        );
        if window.is_null() {
            return Err(error("CreateWindowExW(clock)"));
        }
        Ok(window)
    }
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
