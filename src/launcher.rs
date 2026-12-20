use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, Prefix};
use std::ptr::{null, null_mut};

use windows::core::{HRESULT, w};

use crate::providers::media::{Pixels, source_icon};

enum Target<'a> {
    File(&'a Path),
    Web(&'a str),
}

impl<'a> Target<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        if text.contains('"') || text.chars().any(char::is_control) {
            return None;
        }
        if let Some((scheme, address)) = text.split_once("://")
            && (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        {
            let authority = address.split(['/', '?', '#']).next()?;
            return (!authority.is_empty()
                && !text.chars().any(char::is_whitespace)
                && !text.contains('\\'))
            .then_some(Self::Web(text));
        }
        let path = Path::new(text);
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return None;
        };
        (path.is_absolute()
            && matches!(
                prefix.kind(),
                Prefix::Disk(_)
                    | Prefix::VerbatimDisk(_)
                    | Prefix::UNC(_, _)
                    | Prefix::VerbatimUNC(_, _)
            ))
        .then_some(Self::File(path))
    }
}

pub fn open(text: &str) -> io::Result<()> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected an absolute path or HTTP(S) URL",
        )
    };
    let (target, directory) = match Target::parse(text).ok_or_else(invalid)? {
        Target::File(path) => {
            std::fs::metadata(path)?;
            (
                path.as_os_str()
                    .encode_wide()
                    .chain([0])
                    .collect::<Vec<_>>(),
                path.parent()
                    .map(|dir| dir.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>()),
            )
        }
        Target::Web(url) => (url.encode_utf16().chain([0]).collect(), None),
    };
    let _apartment = ShellApartment::new()?;
    // SAFETY: The target, verb, and optional working directory are terminated UTF-16
    // and outlive the call. The file/URL is the sole target and lpParameters is null.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open").as_ptr(),
            target.as_ptr(),
            null(),
            directory.as_ref().map_or(null(), |dir| dir.as_ptr()),
            1,
        )
    } as isize;
    if result > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!("ShellExecuteW returned {result}")))
    }
}

pub fn open_config() -> io::Result<()> {
    let path = crate::layout::Layout::path().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "APPDATA is unavailable for the NanoDeck config",
        )
    })?;
    if !path.exists() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, "# NanoDeck launcher shortcuts\n")?;
    }
    let mut parameters = vec![u16::from(b'"')];
    parameters.extend(path.as_os_str().encode_wide());
    parameters.push(u16::from(b'"'));
    parameters.push(0);
    let _apartment = ShellApartment::new()?;
    // SAFETY: The target, verb, and quoted parameters are terminated UTF-16 and
    // outlive the call. Notepad takes the config path as its single argument.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open").as_ptr(),
            w!("notepad.exe").as_ptr(),
            parameters.as_ptr(),
            null(),
            1,
        )
    } as isize;
    if result > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!("ShellExecuteW returned {result}")))
    }
}

pub fn icon(text: &str) -> Option<Pixels> {
    let Target::File(path) = Target::parse(text)? else {
        return None;
    };
    let _apartment = ShellApartment::new().ok()?;
    source_icon::for_path(path)
}

struct ShellApartment;

impl ShellApartment {
    fn new() -> io::Result<Self> {
        // SAFETY: The reserved pointer is null. Flags select an STA and disable legacy OLE DDE.
        unsafe { CoInitializeEx(null_mut(), 2 | 4) }
            .ok()
            .map_err(io::Error::other)?;
        Ok(Self)
    }
}

impl Drop for ShellApartment {
    fn drop(&mut self) {
        // SAFETY: This guard stays on the current worker thread after successful CoInitializeEx.
        unsafe { CoUninitialize() };
    }
}

// SAFETY: This declaration matches the Windows SDK ShellExecuteW ABI.
#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        window: *mut c_void,
        operation: *const u16,
        target: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
    ) -> *mut c_void;
}

// SAFETY: These declarations match the Windows SDK COM apartment APIs.
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> HRESULT;
    fn CoUninitialize();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_literal_file_paths_and_web_urls() {
        assert!(matches!(
            Target::parse(r"C:\Dev Tools\script.cmd"),
            Some(Target::File(_))
        ));
        assert!(matches!(
            Target::parse(r"\\server\share\tool.exe"),
            Some(Target::File(_))
        ));
        assert!(matches!(
            Target::parse("HTTPS://example.org/?one=1&two=2"),
            Some(Target::Web(_))
        ));
        for target in [
            "",
            "tool.exe",
            "C:tool.exe",
            "https:///missing-host",
            "https://example.org/a b",
            "javascript:alert(1)",
            "https://exa\\mple.org",
            "C:\\tool.exe\0x",
            "\"C:\\tool.exe\" --option",
            r"\\.\pipe\test",
        ] {
            assert!(Target::parse(target).is_none(), "{target:?}");
        }
    }
}
