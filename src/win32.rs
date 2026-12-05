use std::{ffi::c_void, io, ptr};

pub type Hwnd = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Default)]
pub struct LocalTime {
    pub year: u16,
    pub month: u16,
    pub day_of_week: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub millis: u16,
}

// SAFETY: These kernel32 imports use the Win32 ABI and SYSTEMTIME layout.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetLocalTime(system_time: *mut LocalTime);
}

impl LocalTime {
    pub fn now() -> Self {
        let mut time = Self::default();
        // SAFETY: `time` is writable storage for one SYSTEMTIME.
        unsafe { GetLocalTime(&mut time) };
        time
    }
}

pub fn instance() -> io::Result<*mut c_void> {
    // SAFETY: NULL requests the handle of the current executable, which is borrowed.
    let module = unsafe { GetModuleHandleW(ptr::null()) };
    if module.is_null() {
        return Err(error("GetModuleHandleW"));
    }
    Ok(module)
}

pub fn error(operation: &str) -> io::Error {
    io::Error::other(format!("{operation}: {}", io::Error::last_os_error()))
}
