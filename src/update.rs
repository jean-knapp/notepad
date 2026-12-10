//! Installs, updates and uninstalls the program through Velopack without the Velopack
//! library, which needs Rust's standard library and would make the program 15 times larger.
//!
//! - Setup and Update.exe start the program with `--veloapp-*` to let it react; it
//!   registers or removes the .txt file type and exits.
//! - An installed copy starts itself once more with `--check-update`. That short-lived
//!   process asks GitHub for a newer release and downloads it, so the networking code
//!   never takes memory in the editor.
//! - When the last window closes, Update.exe installs what was downloaded.
//!
//! Release Manager leaves this alone because Cargo.toml says `updater = "built-in"`.

use crate::sys::*;
use alloc::{string::String, vec, vec::Vec};
use core::ffi::c_void;
use core::ptr;
use windows_sys::Win32::Storage::FileSystem::DeleteFileW;
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcessId, CREATE_NO_WINDOW, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows_sys::Win32::UI::Shell::{SHChangeNotify, SetCurrentProcessExplicitAppUserModelID};
use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;

/// The GitHub repository releases are published to.
const REPOSITORY_URL: &str = "https://github.com/jean-knapp/notepad";
/// The package id Release Manager packs the program as.
const PACKAGE_ID: &str = "Notepad";
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Handles the command lines that are not about editing. True means: exit now.
pub fn startup(args: &[String]) -> bool {
    match args.first().map(String::as_str) {
        Some("--veloapp-install" | "--veloapp-updated") => register_file_type(),
        Some("--veloapp-uninstall") => unregister_file_type(),
        Some("--check-update") => {
            if let Some(root) = install_root() {
                unsafe { check(&root) };
            }
        }
        Some(a) if a.starts_with("--veloapp-") => {}
        _ => return false,
    }
    true
}

/// Called when the editor starts. `first` is true for the first window.
pub fn launched(first: bool) {
    if install_root().is_none() {
        return;
    }
    // The id on the shortcuts Setup creates, so the taskbar groups the window with them.
    unsafe { SetCurrentProcessExplicitAppUserModelID(wide(&["velopack.", PACKAGE_ID].concat()).as_ptr()) };
    if first {
        spawn(&exe_path(), "--check-update");
    }
}

/// Called after a window has closed: installs a downloaded update if it was the last one.
pub fn closing(first_class: &str) {
    let Some(root) = install_root() else { return };
    // Update.exe closes every running copy, which could lose another window's text.
    for class in [first_class, "NotepadLiteSecondary"] {
        if !unsafe { FindWindowW(wide(class).as_ptr(), ptr::null()) }.is_null() {
            return;
        }
    }
    let marker = pending_marker(&root);
    let Some(text) = read_file(&marker).and_then(|b| String::from_utf8(b).ok()) else { return };
    unsafe { DeleteFileW(wide(&marker).as_ptr()) };
    let Some((version, file)) = text.split_once('\n') else { return };
    let packages = [&root, "\\packages"].concat();
    let package = [&packages, "\\", file].concat();
    if !newer(version, VERSION) || file_time(&package) == 0 {
        return;
    }
    let mut digits = [0u8; 10];
    let pid = decimal(unsafe { GetCurrentProcessId() }, &mut digits);
    let args = [
        "apply --package \"", &package, "\" --waitPid ", pid, " --silent --norestart --root \"", &root,
        "\" --packageDir \"", &packages, "\"",
    ]
    .concat();
    spawn(&[&root, "\\Update.exe"].concat(), &args);
}

fn exe_path() -> String {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(ptr::null_mut(), buf.as_mut_ptr(), 1024) };
    from_wide(&buf[..n as usize])
}

/// Velopack's folder, when this copy was installed by it: the program is in
/// `<root>\current` and Update.exe is in `<root>`.
fn install_root() -> Option<String> {
    let exe = exe_path();
    let (folder, _) = exe.rsplit_once('\\')?;
    let (root, name) = folder.rsplit_once('\\')?;
    let installed = name.eq_ignore_ascii_case("current") && file_time(&[root, "\\Update.exe"].concat()) != 0;
    installed.then(|| root.into())
}

fn pending_marker(root: &str) -> String {
    [root, "\\packages\\update.pending"].concat()
}

fn decimal(mut n: u32, buf: &mut [u8; 10]) -> &str {
    let mut at = buf.len();
    loop {
        at -= 1;
        buf[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    core::str::from_utf8(&buf[at..]).unwrap_or("")
}

fn spawn(program: &str, args: &str) {
    let mut line = wide(&["\"", program, "\" ", args].concat());
    unsafe {
        let mut startup: STARTUPINFOW = core::mem::zeroed();
        startup.cb = core::mem::size_of::<STARTUPINFOW>() as u32;
        let mut process: PROCESS_INFORMATION = core::mem::zeroed();
        if CreateProcessW(
            wide(program).as_ptr(), line.as_mut_ptr(), ptr::null(), ptr::null(), 0, CREATE_NO_WINDOW,
            ptr::null(), ptr::null(), &startup, &mut process,
        ) != 0
        {
            windows_sys::Win32::Foundation::CloseHandle(process.hThread);
            windows_sys::Win32::Foundation::CloseHandle(process.hProcess);
        }
    }
}

// ---- Checking and downloading ------------------------------------------------

#[derive(Default)]
struct Asset {
    id: String,
    version: String,
    kind: String,
    file: String,
    sha256: String,
}

/// Where the latest release's files are. Pre-releases are not "latest".
fn feed() -> String {
    #[cfg(feature = "testhooks")]
    {
        let url = env("NOTEPADLITE_FEED");
        if !url.is_empty() {
            return url;
        }
    }
    [REPOSITORY_URL, "/releases/latest/download/"].concat()
}

/// Downloads a newer full package, if there is one. Any failure just leaves it for
/// the next start.
unsafe fn check(root: &str) -> Option<()> {
    let feed = feed();
    let list = fetch(&[&feed, "releases.win.json"].concat())?;
    let latest = assets(core::str::from_utf8(&list).ok()?)
        .into_iter()
        .filter(|a| a.id == PACKAGE_ID && a.kind == "Full" && newer(&a.version, VERSION))
        .reduce(|best, a| if newer(&a.version, &best.version) { a } else { best })?;
    // The name comes from the network: it must stay inside the packages folder.
    if !latest.file.ends_with(".nupkg") || latest.file.contains(['\\', '/', ':', '"']) {
        return None;
    }
    let packages = [root, "\\packages"].concat();
    make_dir(&packages);
    let path = [&packages, "\\", &latest.file].concat();
    if file_time(&path) == 0 {
        let data = fetch(&[feed.as_str(), latest.file.as_str()].concat())?;
        if !sha256_matches(&data, &latest.sha256) || !write_file_atomic(&path, &data) {
            return None;
        }
    }
    write_file(&pending_marker(root), [&latest.version, "\n", &latest.file].concat().as_bytes());
    Some(())
}

/// The entries of releases.win.json: the objects one level down. Only plain string
/// values are read, so escapes just need skipping.
fn assets(json: &str) -> Vec<Asset> {
    let b = json.as_bytes();
    let mut found = Vec::new();
    let mut asset = Asset::default();
    let mut key = "";
    let (mut depth, mut i) = (0, 0);
    while i < b.len() {
        match b[i] {
            b'{' => {
                depth += 1;
                if depth == 2 {
                    asset = Asset::default();
                }
            }
            b'}' => {
                if depth == 2 {
                    found.push(core::mem::take(&mut asset));
                }
                depth -= 1;
            }
            b'"' => {
                let start = i + 1;
                i = start;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                let Some(text) = json.get(start..i) else { break };
                if json[i + 1..].trim_start().starts_with(':') {
                    key = text;
                } else if depth == 2 {
                    let field = match key {
                        "PackageId" => &mut asset.id,
                        "Version" => &mut asset.version,
                        "Type" => &mut asset.kind,
                        "FileName" => &mut asset.file,
                        "SHA256" => &mut asset.sha256,
                        _ => {
                            i += 1;
                            continue;
                        }
                    };
                    *field = text.into();
                }
            }
            _ => {}
        }
        i += 1;
    }
    found
}

fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| {
        let mut n = [0u32; 3];
        for (slot, part) in n.iter_mut().zip(v.split(['.', '-', '+'])) {
            *slot = part.parse().unwrap_or(0);
        }
        n
    };
    parts(a) > parts(b)
}

/// A system function, loaded only when needed so the editor never loads these DLLs.
macro_rules! api {
    ($dll:literal, $name:literal, $signature:ty) => {
        core::mem::transmute::<unsafe extern "system" fn() -> isize, $signature>(proc_address(
            $dll,
            concat!($name, "\0").as_ptr(),
        )?)
    };
}

type Handle = *mut c_void;

/// An HTTP(S) GET that follows redirects. Handles are left for process exit to close.
unsafe fn fetch(url: &str) -> Option<Vec<u8>> {
    type Open = unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> Handle;
    type Connect = unsafe extern "system" fn(Handle, *const u16, u16, u32) -> Handle;
    type Request = unsafe extern "system" fn(Handle, *const u16, *const u16, *const u16, *const u16, *const c_void, u32) -> Handle;
    type Send = unsafe extern "system" fn(Handle, *const u16, u32, *const c_void, u32, u32, usize) -> i32;
    type Receive = unsafe extern "system" fn(Handle, *const c_void) -> i32;
    type Query = unsafe extern "system" fn(Handle, u32, *const u16, *mut c_void, *mut u32, *mut u32) -> i32;
    type Read = unsafe extern "system" fn(Handle, *mut u8, u32, *mut u32) -> i32;
    let open = api!("winhttp.dll", "WinHttpOpen", Open);
    let connect = api!("winhttp.dll", "WinHttpConnect", Connect);
    let request = api!("winhttp.dll", "WinHttpOpenRequest", Request);
    let send = api!("winhttp.dll", "WinHttpSendRequest", Send);
    let receive = api!("winhttp.dll", "WinHttpReceiveResponse", Receive);
    let query = api!("winhttp.dll", "WinHttpQueryHeaders", Query);
    let read = api!("winhttp.dll", "WinHttpReadData", Read);

    let (secure, rest) = match url.strip_prefix("https://") {
        Some(rest) => (true, rest),
        // Plain HTTP is only for the tests' local server.
        None if cfg!(feature = "testhooks") => (false, url.strip_prefix("http://")?),
        None => return None,
    };
    let slash = rest.find('/')?;
    let (host, path) = rest.split_at(slash);
    let (host, port) = match host.split_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (host, if secure { 443 } else { 80 }),
    };
    let session = open(wide("NotepadLite").as_ptr(), 4, ptr::null(), ptr::null(), 0);
    let connection = connect(session, wide(host).as_ptr(), port, 0);
    let flags = if secure { 0x0080_0000 } else { 0 }; // WINHTTP_FLAG_SECURE
    let r = request(connection, wide("GET").as_ptr(), wide(path).as_ptr(), ptr::null(), ptr::null(), ptr::null(), flags);
    if r.is_null() || send(r, ptr::null(), 0, ptr::null(), 0, 0, 0) == 0 || receive(r, ptr::null()) == 0 {
        return None;
    }
    let (mut status, mut size) = (0u32, 4u32);
    // WINHTTP_QUERY_STATUS_CODE as a number.
    query(r, 0x2000_0013, ptr::null(), &mut status as *mut u32 as _, &mut size, ptr::null_mut());
    if status != 200 {
        return None;
    }
    let mut data = Vec::new();
    let mut chunk = vec![0u8; 65536];
    loop {
        let mut n = 0;
        if read(r, chunk.as_mut_ptr(), chunk.len() as u32, &mut n) == 0 || data.len() > 100 << 20 {
            return None;
        }
        if n == 0 {
            return Some(data);
        }
        data.extend_from_slice(&chunk[..n as usize]);
    }
}

fn sha256_matches(data: &[u8], hex: &str) -> bool {
    unsafe fn hash(data: &[u8]) -> Option<[u8; 32]> {
        type Hash = unsafe extern "system" fn(usize, *const u8, u32, *const u8, u32, *mut u8, u32) -> i32;
        let hash = api!("bcrypt.dll", "BCryptHash", Hash);
        let mut out = [0u8; 32];
        // 0x41 is BCRYPT_SHA256_ALG_HANDLE.
        (hash(0x41, ptr::null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32) == 0).then_some(out)
    }
    let Some(sum) = (unsafe { hash(data) }) else { return false };
    let digit = |c: u8| (c as char).to_digit(16).unwrap_or(99);
    hex.len() == 64
        && hex.as_bytes().chunks(2).zip(sum).all(|(pair, byte)| digit(pair[0]) * 16 + digit(pair[1]) == byte as u32)
}

// ---- The .txt file type ------------------------------------------------------

const PROG_ID: &str = "Notepad.txt";
/// Where the program .txt opened with before is kept, to give it back on uninstall.
const PREVIOUS: &str = "PreviousDefault";

fn classes(sub: &str) -> String {
    #[cfg(feature = "testhooks")]
    {
        let root = env("NOTEPADLITE_CLASSES");
        if !root.is_empty() {
            return [&root, "\\", sub].concat();
        }
    }
    ["Software\\Classes\\", sub].concat()
}

/// Sets a string value (`""` names the default value), creating the key.
fn set(key: &str, name: &str, value: &str) {
    let data = wide(value);
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), REG_SZ, data.as_ptr() as _, data.len() as u32 * 2);
    }
}

fn get(key: &str, name: &str) -> String {
    let mut buf = [0u16; 520];
    let mut size = 1040u32;
    let found = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, ptr::null_mut(), buf.as_mut_ptr() as _, &mut size)
    };
    if found != 0 {
        return String::new();
    }
    from_wide(&buf[..(size as usize / 2).saturating_sub(1)])
}

fn delete_value(key: &str, name: &str) {
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) };
}

fn register_file_type() {
    let exe = exe_path();
    let class = classes(PROG_ID);
    let extension = classes(".txt");
    let command = ["\"", &exe, "\" \"%1\""].concat();
    set(&class, "", "Text Document");
    set(&[&class, "\\DefaultIcon"].concat(), "", &["\"", &exe, "\",0"].concat());
    set(&[&class, "\\shell\\open\\command"].concat(), "", &command);
    // No Applications\Notepad.exe key: it would also redirect Windows' own notepad.exe.
    let previous = get(&extension, "");
    if !previous.is_empty() && previous != PROG_ID {
        set(&class, PREVIOUS, &previous);
    }
    set(&extension, "", PROG_ID);
    set(&[&extension, "\\OpenWithProgids"].concat(), PROG_ID, "");
    notify_shell();
}

fn unregister_file_type() {
    let class = classes(PROG_ID);
    let extension = classes(".txt");
    let previous = get(&class, PREVIOUS);
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&class).as_ptr()) };
    // Another program may have become the default since.
    if get(&extension, "") == PROG_ID {
        if previous.is_empty() {
            delete_value(&extension, "");
        } else {
            set(&extension, "", &previous);
        }
    }
    delete_value(&[&extension, "\\OpenWithProgids"].concat(), PROG_ID);
    notify_shell();
}

/// Makes Explorer pick up the change at once (SHCNE_ASSOCCHANGED).
fn notify_shell() {
    unsafe { SHChangeNotify(0x0800_0000, 0, ptr::null(), ptr::null()) };
}
