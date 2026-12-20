use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;

use windows::core::w;

const HKCU: *mut c_void = 0x8000_0001_u32 as i32 as isize as *mut c_void;
const RUN_KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run").as_ptr();
const VALUE_NAME: *const u16 = w!("NanoDeck").as_ptr();
const RRF_RT_ANY: u32 = 0x0000_ffff;
const KEY_SET_VALUE: u32 = 0x0002;
const REG_SZ: u32 = 1;
const FILE_NOT_FOUND: i32 = 2;

pub fn enabled() -> io::Result<bool> {
    let mut length = 0;
    // SAFETY: HKCU is a predefined key. Both names are NUL-terminated, and the size
    // points to writable storage. A null data buffer queries the value without reading it.
    match unsafe {
        RegGetValueW(
            HKCU,
            RUN_KEY,
            VALUE_NAME,
            RRF_RT_ANY,
            null_mut(),
            null_mut(),
            &mut length,
        )
    } {
        0 => Ok(true),
        FILE_NOT_FOUND => Ok(false),
        error => Err(io::Error::from_raw_os_error(error)),
    }
}

pub fn toggle() -> io::Result<()> {
    if enabled()? {
        let Some(key) = RunKey::open()? else {
            return Ok(());
        };
        // SAFETY: The handle is open for value writes and the name identifies only NanoDeck.
        match unsafe { RegDeleteValueW(key.0, VALUE_NAME) } {
            0 | FILE_NOT_FOUND => Ok(()),
            error => Err(io::Error::from_raw_os_error(error)),
        }
    } else {
        let command = startup_command(&std::env::current_exe()?)?;
        let key = RunKey::open()?.ok_or_else(|| io::Error::from_raw_os_error(FILE_NOT_FOUND))?;
        // SAFETY: The handle is open for value writes. The UTF-16 buffer is NUL-terminated
        // and its byte length includes the terminator. No other value can be changed here.
        let status = unsafe {
            RegSetValueExW(
                key.0,
                VALUE_NAME,
                0,
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as u32,
            )
        };
        status_result(status)
    }
}

fn startup_command(exe: &Path) -> io::Result<Vec<u16>> {
    let quote = u16::from(b'"');
    let mut command = Vec::with_capacity(261);
    command.push(quote);
    for unit in exe.as_os_str().encode_wide() {
        if unit == 0 || unit == quote || command.len() == 259 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "The executable path cannot be registered in the Windows Run key",
            ));
        }
        command.push(unit);
    }
    command.extend([quote, 0]);
    Ok(command)
}

struct RunKey(*mut c_void);

impl RunKey {
    fn open() -> io::Result<Option<Self>> {
        let mut key = null_mut();
        // SAFETY: HKCU and the terminated subkey name are valid. The output can hold one HKEY.
        match unsafe { RegOpenKeyExW(HKCU, RUN_KEY, 0, KEY_SET_VALUE, &mut key) } {
            0 => Ok(Some(Self(key))),
            FILE_NOT_FOUND => Ok(None),
            error => Err(io::Error::from_raw_os_error(error)),
        }
    }
}

impl Drop for RunKey {
    fn drop(&mut self) {
        // SAFETY: RegOpenKeyExW returned this owned handle and no longer borrows it.
        let status = unsafe { RegCloseKey(self.0) };
        if let Err(error) = status_result(status) {
            eprintln!("NanoDeck: could not close the startup registry key: {error}");
        }
    }
}

fn status_result(status: i32) -> io::Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status))
    }
}

// SAFETY: These declarations match the Windows SDK registry ABI and LSTATUS return type.
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: *mut c_void,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> i32;
    fn RegOpenKeyExW(
        key: *mut c_void,
        subkey: *const u16,
        options: u32,
        access: u32,
        result: *mut *mut c_void,
    ) -> i32;
    fn RegCloseKey(key: *mut c_void) -> i32;
    fn RegDeleteValueW(key: *mut c_void, value: *const u16) -> i32;
    fn RegSetValueExW(
        key: *mut c_void,
        value: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        size: u32,
    ) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_only_the_executable_path_and_checks_the_run_key_limit() {
        let path = Path::new(r"C:\Tools and Apps\NanoDeck.exe");
        let command = startup_command(path).unwrap();
        assert_eq!(command.last(), Some(&0));
        assert_eq!(
            String::from_utf16_lossy(&command[..command.len() - 1]),
            format!("\"{}\"", path.display())
        );
        assert_eq!(
            startup_command(Path::new(&"x".repeat(258))).unwrap().len(),
            261
        );
        assert!(startup_command(Path::new(&"x".repeat(259))).is_err());
        assert!(startup_command(Path::new("bad\"name")).is_err());
    }
}
