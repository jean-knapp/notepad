//! Thin helpers over Win32: strings, files, registry, COM and the RichEdit constants.

use alloc::{string::String, vec::Vec};
use core::{ffi::c_void, ptr};
pub use windows_sys::core::GUID;
pub use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
pub use windows_sys::Win32::Graphics::Gdi::*;
pub use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
pub use windows_sys::Win32::UI::WindowsAndMessaging::*;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Registry::*;

pub const WM_MOUSELEAVE: u32 = 0x02A3;

// RichEdit messages and flags (richedit.h).
pub const EM_REPLACESEL: u32 = 0x00C2;
pub const EM_UNDO: u32 = 0x00C7;
pub const EM_CANUNDO: u32 = 0x00C6;
pub const EM_SETSEL: u32 = 0x00B1;
pub const EM_SCROLLCARET: u32 = 0x00B7;
pub const EM_EXGETSEL: u32 = 0x0434;
pub const EM_EXLIMITTEXT: u32 = 0x0435;
pub const EM_EXSETSEL: u32 = 0x0437;
pub const EM_GETEVENTMASK: u32 = 0x043B;
pub const EM_GETOLEINTERFACE: u32 = 0x043C;
pub const EM_PASTESPECIAL: u32 = 0x0440;
pub const EM_SETBKGNDCOLOR: u32 = 0x0443;
pub const EM_SETCHARFORMAT: u32 = 0x0444;
pub const EM_SETEVENTMASK: u32 = 0x0445;
pub const EM_SETTARGETDEVICE: u32 = 0x0448;
pub const EM_STREAMIN: u32 = 0x0449;
pub const EM_REDO: u32 = 0x0454;
pub const EM_GETTEXTEX: u32 = 0x045E;
pub const EM_GETTEXTLENGTHEX: u32 = 0x045F;
pub const EM_SETLANGOPTIONS: u32 = 0x0478;
pub const EM_GETLANGOPTIONS: u32 = 0x0479;
pub const EM_SETEDITSTYLE: u32 = 0x04CC;
pub const EM_SETZOOM: u32 = 0x04E1;
pub const EN_CHANGE: u32 = 0x0300;
pub const EN_SELCHANGE: u32 = 0x0702;
pub const ENM_CHANGE: isize = 1;
pub const ENM_SELCHANGE: isize = 0x80000;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CharRange {
    pub min: i32,
    pub max: i32,
}

#[repr(C, packed(4))]
pub struct EditStream {
    pub cookie: usize,
    pub error: u32,
    pub callback: unsafe extern "system" fn(usize, *mut u8, i32, *mut i32) -> u32,
}

#[repr(C)]
pub struct CharFormat {
    pub size: u32,
    pub mask: u32,
    pub effects: u32,
    pub height: i32,
    pub offset: i32,
    pub color: u32,
    pub charset: u8,
    pub pitch: u8,
    pub face: [u16; 32],
    pub weight: u16,
    pub spacing: i16,
    pub back: u32,
    pub lcid: u32,
    pub cookie: u32,
    pub style: i16,
    pub kerning: u16,
    pub underline: u8,
    pub anim: u8,
    pub author: u8,
    pub underline_color: u8,
}

pub const CFM_BOLD: u32 = 1;
pub const CFM_ITALIC: u32 = 2;
pub const CFM_UNDERLINE: u32 = 4;
pub const CFM_STRIKEOUT: u32 = 8;
pub const CFM_HIDDEN: u32 = 0x100;
pub const CFM_SIZE: u32 = 0x8000_0000;
pub const CFM_COLOR: u32 = 0x4000_0000;
pub const CFM_FACE: u32 = 0x2000_0000;
pub const CFM_CHARSET: u32 = 0x0800_0000;
pub const SCF_SELECTION: usize = 1;
pub const SCF_ALL: usize = 4;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn from_wide(s: &[u16]) -> String {
    let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..n])
}

pub unsafe fn from_pwstr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(core::slice::from_raw_parts(p, n))
}

pub fn instance() -> *mut c_void {
    unsafe { GetModuleHandleW(ptr::null()) }
}

pub unsafe fn send(h: HWND, m: u32, w: usize, l: isize) -> isize {
    SendMessageW(h, m, w, l)
}

pub fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

pub fn contains(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub fn client_rect(h: HWND) -> RECT {
    let mut r = rect(0, 0, 0, 0);
    unsafe { GetClientRect(h, &mut r) };
    r
}

pub fn key_down(vk: u16) -> bool {
    unsafe { GetKeyState(vk as i32) < 0 }
}

pub fn read_file(path: &str) -> Option<Vec<u8>> {
    unsafe {
        let h = CreateFileW(wide(path).as_ptr(), 0x8000_0000, 7, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut size = 0i64;
        if GetFileSizeEx(h, &mut size) == 0 || size > 0x3FFF_FFFF {
            CloseHandle(h);
            return None;
        }
        let mut buf = alloc::vec![0u8; size as usize];
        let mut done = 0usize;
        while done < buf.len() {
            let mut n = 0u32;
            if ReadFile(h, buf.as_mut_ptr().add(done), (buf.len() - done) as u32, &mut n, ptr::null_mut()) == 0 || n == 0 {
                break;
            }
            done += n as usize;
        }
        CloseHandle(h);
        buf.truncate(done);
        Some(buf)
    }
}

pub fn write_file(path: &str, data: &[u8]) -> bool {
    unsafe {
        // OPEN_ALWAYS + SetEndOfFile keeps hidden/system attributes and alternate streams.
        let h = CreateFileW(wide(path).as_ptr(), 0x4000_0000, 1, ptr::null(), OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut n = 0u32;
        let ok = WriteFile(h, data.as_ptr(), data.len() as u32, &mut n, ptr::null_mut()) != 0
            && n as usize == data.len()
            && SetEndOfFile(h) != 0;
        CloseHandle(h);
        ok
    }
}

/// Writes through a temporary file so a crash never leaves a half-written file.
pub fn write_file_atomic(path: &str, data: &[u8]) -> bool {
    let mut tmp = String::from(path);
    tmp.push_str(".tmp");
    write_file(&tmp, data)
        && unsafe { MoveFileExW(wide(&tmp).as_ptr(), wide(path).as_ptr(), MOVEFILE_REPLACE_EXISTING) != 0 }
}

pub fn file_time(path: &str) -> u64 {
    unsafe {
        let mut d: WIN32_FILE_ATTRIBUTE_DATA = core::mem::zeroed();
        if GetFileAttributesExW(wide(path).as_ptr(), GetFileExInfoStandard, &mut d as *mut _ as *mut c_void) == 0 {
            return 0;
        }
        ((d.ftLastWriteTime.dwHighDateTime as u64) << 32) | d.ftLastWriteTime.dwLowDateTime as u64
    }
}

pub fn env(name: &str) -> String {
    let mut buf = [0u16; 520];
    let n = unsafe {
        windows_sys::Win32::System::Environment::GetEnvironmentVariableW(wide(name).as_ptr(), buf.as_mut_ptr(), 520)
    };
    if n == 0 || n >= 520 {
        return String::new();
    }
    from_wide(&buf[..n as usize])
}

pub fn make_dir(path: &str) {
    unsafe { CreateDirectoryW(wide(path).as_ptr(), ptr::null()) };
}

pub fn reg_dword(key: &str, value: &str) -> Option<u32> {
    let mut data = 0u32;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(value).as_ptr(), RRF_RT_REG_DWORD, ptr::null_mut(), &mut data as *mut _ as *mut c_void, &mut size)
    };
    (r == 0).then_some(data)
}

pub fn reg_binary(key: &str, value: &str, out: &mut [u8]) -> bool {
    let mut size = out.len() as u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(value).as_ptr(), RRF_RT_REG_BINARY, ptr::null_mut(), out.as_mut_ptr() as *mut c_void, &mut size) == 0
    }
}

/// Resolves an export that windows-sys does not declare (possibly by ordinal).
pub fn proc_address(dll: &str, name: *const u8) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe {
        let m = LoadLibraryExW(wide(dll).as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        GetProcAddress(m, name)
    }
}

// ---- Minimal COM -------------------------------------------------------------

pub const fn guid(a: u32, b: u16, c: u16, d: u64) -> GUID {
    GUID { data1: a, data2: b, data3: c, data4: d.to_be_bytes() }
}

/// An owned COM interface pointer, released on drop.
pub struct Com(pub *mut c_void);

impl Com {
    pub fn create(class: &GUID, iid: &GUID) -> Option<Com> {
        unsafe {
            CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32);
            let mut p = ptr::null_mut();
            let hr = CoCreateInstance(class, ptr::null_mut(), CLSCTX_INPROC_SERVER, iid, &mut p);
            (hr >= 0 && !p.is_null()).then_some(Com(p))
        }
    }
    /// The function pointer in vtable slot `i`.
    pub unsafe fn slot(&self, i: usize) -> *const c_void {
        *(*(self.0 as *const *const *const c_void)).add(i)
    }
    pub fn query(&self, iid: &GUID) -> Option<Com> {
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32 = core::mem::transmute(self.slot(0));
            let mut p = ptr::null_mut();
            (f(self.0, iid, &mut p) >= 0 && !p.is_null()).then_some(Com(p))
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void) -> u32 = core::mem::transmute(self.slot(2));
            f(self.0);
        }
    }
}

/// `com!(obj, slot, (types...), args...)` calls an HRESULT-returning method.
macro_rules! com {
    ($o:expr, $slot:expr, ($($t:ty),*) $(, $a:expr)*) => {{
        let f: unsafe extern "system" fn(*mut core::ffi::c_void $(, $t)*) -> i32 =
            core::mem::transmute($o.slot($slot));
        f($o.0 $(, $a)*)
    }};
}
pub unsafe fn co_free(p: *mut u16) {
    CoTaskMemFree(p as *const c_void);
}
