use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::ptr::null_mut;

use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};

use super::Pixels;

const SIDE: i32 = 24;
const APPS_FOLDER: GUID = GUID::from_u128(0x1e87508d_89c2_42f0_8a7e_645a0f50ca58);
const IMAGE_FACTORY: GUID = GUID::from_u128(0xbcc18b79_ba16_442f_80c4_8a59c30c463b);
const ICON_ONLY: u32 = 0x0000_0004;
const SCALE_UP: u32 = 0x0000_0100;

#[repr(C)]
struct Size {
    width: i32,
    height: i32,
}

#[repr(C)]
struct ShellImageFactoryVTable {
    base: IUnknown_Vtbl,
    get_image: unsafe extern "system" fn(*mut c_void, Size, u32, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct Bitmap {
    kind: i32,
    width: i32,
    height: i32,
    stride: i32,
    planes: u16,
    bit_count: u16,
    bits: *mut c_void,
}

#[repr(C)]
struct BitmapHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    image_size: u32,
    x_density: i32,
    y_density: i32,
    colors: u32,
    important_colors: u32,
}

pub(super) fn load(id: &str) -> Option<Pixels> {
    if id.is_empty() || id.contains('\0') {
        return None;
    }
    let name: Vec<_> = id.encode_utf16().chain([0]).collect();
    let mut item = null_mut();
    // SAFETY: The path is NUL-terminated and the Shell writes an owned interface pointer on success.
    let result = unsafe {
        SHCreateItemInKnownFolder(&APPS_FOLDER, 0, name.as_ptr(), &IMAGE_FACTORY, &mut item)
    };
    if let Some(icon) = shell_image(result, item) {
        return Some(icon);
    }

    for_path(&local_executable(id)?)
}

pub(crate) fn for_path(path: &Path) -> Option<Pixels> {
    let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    if name[..name.len() - 1].contains(&0) {
        return None;
    }
    let mut item = null_mut();
    // SAFETY: The path is NUL-terminated and the Shell writes an owned interface pointer on success.
    let result = unsafe {
        SHCreateItemFromParsingName(name.as_ptr(), null_mut(), &IMAGE_FACTORY, &mut item)
    };
    shell_image(result, item)
}

fn local_executable(id: &str) -> Option<PathBuf> {
    let path = Path::new(id);
    if matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        && path.is_absolute()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && path.is_file()
    {
        return Some(path.to_owned());
    }

    // Some unpackaged media apps use an explicit AUMID even without a Start shortcut.
    let (roots, relative): (&[&str], &str) = match id {
        id if id.eq_ignore_ascii_case("Chrome") => (
            &["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"],
            r"Google\Chrome\Application\chrome.exe",
        ),
        id if id.eq_ignore_ascii_case("MSEdge") => (
            &["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"],
            r"Microsoft\Edge\Application\msedge.exe",
        ),
        id if id.eq_ignore_ascii_case("Spotify") => (&["APPDATA"], r"Spotify\Spotify.exe"),
        _ => return None,
    };
    roots
        .iter()
        .filter_map(std::env::var_os)
        .map(|root| Path::new(&root).join(relative))
        .find(|path| path.is_file())
}

fn shell_image(result: HRESULT, item: *mut c_void) -> Option<Pixels> {
    if result.is_err() || item.is_null() {
        return None;
    }
    // SAFETY: The successful Shell call returned an owned IShellItemImageFactory reference.
    let factory = unsafe { IUnknown::from_raw(item) };
    let mut bitmap = null_mut();
    // SAFETY: The live interface was requested with the IShellItemImageFactory IID and
    // the output points to writable HBITMAP storage.
    let result = unsafe {
        let vtable = &**item.cast::<*const ShellImageFactoryVTable>();
        (vtable.get_image)(
            factory.as_raw(),
            Size {
                width: SIDE,
                height: SIDE,
            },
            ICON_ONLY | SCALE_UP,
            &mut bitmap,
        )
    };
    (result.is_ok() && !bitmap.is_null())
        .then(|| ShellBitmap(bitmap))?
        .pixels()
}

struct ShellBitmap(*mut c_void);

impl ShellBitmap {
    fn pixels(&self) -> Option<Pixels> {
        // SAFETY: BITMAP has only integer fields and a nullable pointer.
        let mut bitmap: Bitmap = unsafe { std::mem::zeroed() };
        // SAFETY: The handle is live and the output points to a correctly sized BITMAP.
        let size = unsafe { GetObjectW(self.0, size_of::<Bitmap>() as i32, &mut bitmap) };
        if size == 0 || !(1..=SIDE).contains(&bitmap.width) || !(1..=SIDE).contains(&bitmap.height)
        {
            return None;
        }
        let mut header = BitmapHeader {
            size: size_of::<BitmapHeader>() as u32,
            width: bitmap.width,
            height: -bitmap.height,
            planes: 1,
            bit_count: 32,
            compression: 0,
            image_size: 0,
            x_density: 0,
            y_density: 0,
            colors: 0,
            important_colors: 0,
        };
        let mut rgba = vec![0; (bitmap.width * bitmap.height * 4) as usize];
        // SAFETY: A null template requests a new thread-owned memory DC.
        let dc = unsafe { CreateCompatibleDC(null_mut()) };
        if dc.is_null() {
            return None;
        }
        // SAFETY: The owned bitmap is not selected into a DC. The destination has room for
        // every top-down 32-bit row and the BI_RGB header requires no color table.
        let rows = unsafe {
            let rows = GetDIBits(
                dc,
                self.0,
                0,
                bitmap.height as u32,
                rgba.as_mut_ptr(),
                &mut header,
                0,
            );
            DeleteDC(dc);
            rows
        };
        let (pixels, _) = rgba.as_chunks_mut::<4>();
        if rows != bitmap.height || pixels.iter().all(|pixel| pixel[3] == 0) {
            return None;
        }
        for pixel in pixels {
            pixel.swap(0, 2);
        }
        Some(Pixels {
            width: bitmap.width as u32,
            height: bitmap.height as u32,
            rgba,
            premultiplied: true,
        })
    }
}

impl Drop for ShellBitmap {
    fn drop(&mut self) {
        // SAFETY: GetImage transferred ownership and the bitmap was never selected into a DC.
        unsafe { DeleteObject(self.0) };
    }
}

// SAFETY: These declarations match the Windows SDK Shell and GDI ABI.
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHCreateItemInKnownFolder(
        folder: *const GUID,
        flags: u32,
        name: *const u16,
        iid: *const GUID,
        item: *mut *mut c_void,
    ) -> HRESULT;
    fn SHCreateItemFromParsingName(
        path: *const u16,
        bind: *mut c_void,
        iid: *const GUID,
        item: *mut *mut c_void,
    ) -> HRESULT;
}

// SAFETY: These declarations match the Windows SDK GDI ABI.
#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(handle: *mut c_void, size: i32, bitmap: *mut Bitmap) -> i32;
    fn CreateCompatibleDC(dc: *mut c_void) -> *mut c_void;
    fn GetDIBits(
        dc: *mut c_void,
        bitmap: *mut c_void,
        start: u32,
        lines: u32,
        pixels: *mut u8,
        info: *mut BitmapHeader,
        usage: u32,
    ) -> i32;
    fn DeleteDC(dc: *mut c_void) -> i32;
    fn DeleteObject(handle: *mut c_void) -> i32;
}
