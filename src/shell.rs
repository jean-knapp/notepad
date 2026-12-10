//! File dialogs, printing, page setup, spelling suggestions and links.
//! Everything here is loaded only when first used.

use crate::app;
use crate::doc::{Encoding, ENCODINGS};
use crate::sys::*;
use alloc::{string::String, vec::Vec};
use core::{ffi::c_void, ptr};
use windows_sys::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;

const FILE_OPEN: GUID = guid(0xDC1C5A9C, 0xE88A, 0x4DDE, 0xA5A160F82A20AEF7);
const FILE_SAVE: GUID = guid(0xC0B4E2F3, 0xBA21, 0x4773, 0x8DBA335EC946EB8B);
const IID_FILE_OPEN: GUID = guid(0xD57C7288, 0xD4AD, 0x4768, 0xBE029D969532D960);
const IID_FILE_SAVE: GUID = guid(0x84BCCD23, 0x5FDE, 0x4CDB, 0xAEA4AF64B83D78AB);
const IID_CUSTOMIZE: GUID = guid(0xE6FDD21A, 0x163F, 0x4975, 0x9C8CA69F1BA37034);

#[repr(C)]
struct Filter {
    name: *const u16,
    spec: *const u16,
}

unsafe fn set_filters(d: &Com, markdown_first: bool) {
    let mut names = [
        (wide("Text documents (*.txt)"), wide("*.txt")),
        (wide("Markdown file (*.md)"), wide("*.md;*.markdown")),
        (wide("All files "), wide("*.*")),
    ];
    if markdown_first {
        names.swap(0, 1);
    }
    let filters: Vec<Filter> = names.iter().map(|(n, s)| Filter { name: n.as_ptr(), spec: s.as_ptr() }).collect();
    com!(d, 4, (u32, *const Filter), 3, filters.as_ptr());
}

unsafe fn item_path(item: &Com) -> Option<String> {
    let mut p: *mut u16 = ptr::null_mut();
    // SIGDN_FILESYSPATH
    if com!(item, 5, (u32, *mut *mut u16), 0x8005_8000, &mut p) < 0 {
        return None;
    }
    let s = from_pwstr(p);
    co_free(p);
    Some(s)
}

/// Returns the selected files (empty when cancelled).
pub fn open_dialog() -> Vec<String> {
    let mut out = Vec::new();
    let Some(d) = Com::create(&FILE_OPEN, &IID_FILE_OPEN) else { return out };
    unsafe {
        set_filters(&d, false);
        com!(d, 9, (u32), 0x1000 | 0x200 | 0x40); // must exist, multi-select, file system only
        com!(d, 17, (*const u16), wide("Open").as_ptr());
        if com!(d, 3, (HWND), app().hwnd) < 0 {
            return out;
        }
        let mut raw = ptr::null_mut();
        if com!(d, 27, (*mut *mut c_void), &mut raw) < 0 {
            return out;
        }
        let list = Com(raw);
        let mut n = 0u32;
        com!(list, 7, (*mut u32), &mut n);
        for i in 0..n {
            let mut raw = ptr::null_mut();
            if com!(list, 8, (u32, *mut *mut c_void), i, &mut raw) >= 0 {
                out.extend(item_path(&Com(raw)));
            }
        }
    }
    out
}

pub fn save_dialog(name: &str, encoding: Encoding, markdown: bool) -> Option<(String, Encoding)> {
    let d = Com::create(&FILE_SAVE, &IID_FILE_SAVE)?;
    unsafe {
        set_filters(&d, markdown);
        com!(d, 9, (u32), 0x2 | 0x40); // overwrite prompt, file system only
        com!(d, 17, (*const u16), wide("Save as").as_ptr());
        com!(d, 15, (*const u16), wide(name).as_ptr());
        com!(d, 22, (*const u16), wide(if markdown { "md" } else { "txt" }).as_ptr());
        let custom = d.query(&IID_CUSTOMIZE);
        if let Some(c) = &custom {
            com!(c, 26, (u32, *const u16), 10, wide("Encoding:").as_ptr()); // StartVisualGroup
            com!(c, 6, (u32), 11); // AddComboBox
            for (i, e) in ENCODINGS.iter().enumerate() {
                com!(c, 19, (u32, u32, *const u16), 11, i as u32, wide(e.name()).as_ptr());
            }
            let sel = ENCODINGS.iter().position(|&e| e == encoding).unwrap_or(4);
            com!(c, 25, (u32, u32), 11, sel as u32);
            com!(c, 27, ()); // EndVisualGroup
        }
        if com!(d, 3, (HWND), app().hwnd) < 0 {
            return None;
        }
        let mut chosen = encoding;
        if let Some(c) = &custom {
            let mut i = 0u32;
            if com!(c, 24, (u32, *mut u32), 11, &mut i) >= 0 {
                chosen = Encoding::from_index(i);
            }
        }
        let mut raw = ptr::null_mut();
        if com!(d, 20, (*mut *mut c_void), &mut raw) < 0 {
            return None;
        }
        Some((item_path(&Com(raw))?, chosen))
    }
}

pub fn open_url(url: &str) {
    unsafe {
        ShellExecuteW(app().hwnd, wide("open").as_ptr(), wide(url).as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL);
    }
}

pub fn bing_search(query: &str, define: bool) {
    let mut url = String::from("https://www.bing.com/search?q=");
    if define {
        url.push_str("define+");
    }
    for &b in query.trim().as_bytes().iter().take(1000) {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&alloc::format!("%{b:02X}"));
        }
    }
    open_url(&url);
}

pub fn page_setup() {
    let a = app();
    unsafe {
        let mut d: PAGESETUPDLGW = core::mem::zeroed();
        d.lStructSize = core::mem::size_of::<PAGESETUPDLGW>() as u32;
        d.hwndOwner = a.hwnd;
        d.Flags = PSD_MARGINS | PSD_INTHOUSANDTHSOFINCHES;
        let m = a.cfg.margins;
        d.rtMargin = RECT { left: m[0], top: m[1], right: m[2], bottom: m[3] };
        if PageSetupDlgW(&mut d) != 0 {
            let r = d.rtMargin;
            a.cfg.margins = [r.left, r.top, r.right, r.bottom];
            a.cfg.save();
        }
    }
}

/// Shows the print dialog and prints; `quiet` uses the default printer.
pub fn print(text: &[u16], title: &str, quiet: bool) -> bool {
    let a = app();
    unsafe {
        let mut d: PRINTDLGW = core::mem::zeroed();
        d.lStructSize = core::mem::size_of::<PRINTDLGW>() as u32;
        d.hwndOwner = a.hwnd;
        d.Flags = PD_RETURNDC | PD_NOSELECTION | PD_NOPAGENUMS | PD_USEDEVMODECOPIESANDCOLLATE;
        if quiet {
            d.Flags |= PD_RETURNDEFAULT;
        }
        if PrintDlgW(&mut d) == 0 {
            return false;
        }
        let dc = d.hDC;
        if dc.is_null() {
            return false;
        }
        let ok = render(dc, text, title);
        DeleteDC(dc);
        ok
    }
}

unsafe fn render(dc: HDC, text: &[u16], title: &str) -> bool {
    let a = app();
    let dpi_x = GetDeviceCaps(dc, LOGPIXELSX as i32);
    let dpi_y = GetDeviceCaps(dc, LOGPIXELSY as i32);
    let off_x = GetDeviceCaps(dc, PHYSICALOFFSETX as i32);
    let off_y = GetDeviceCaps(dc, PHYSICALOFFSETY as i32);
    let page_w = GetDeviceCaps(dc, PHYSICALWIDTH as i32);
    let page_h = GetDeviceCaps(dc, PHYSICALHEIGHT as i32);
    let m = a.cfg.margins;
    let left = m[0] * dpi_x / 1000 - off_x;
    let right = page_w - m[2] * dpi_x / 1000 - off_x;
    let top = m[1] * dpi_y / 1000 - off_y;
    let bottom = page_h - m[3] * dpi_y / 1000 - off_y;

    let height = -(a.cfg.font_size as i32 * dpi_y / 72);
    let font = crate::gfx::make_font(&a.cfg.font, height, a.cfg.font_weight as i32, a.cfg.italic, DEFAULT_QUALITY);
    let old = SelectObject(dc, font);
    let mut tm: TEXTMETRICW = core::mem::zeroed();
    GetTextMetricsW(dc, &mut tm);
    let line_h = (tm.tmHeight + tm.tmExternalLeading).max(1);
    let width = (right - left).max(tm.tmAveCharWidth * 4);

    let name = wide(title);
    let mut info: DOCINFOW = core::mem::zeroed();
    info.cbSize = core::mem::size_of::<DOCINFOW>() as i32;
    info.lpszDocName = name.as_ptr();
    let mut ok = StartDocW(dc, &info) > 0;

    // Header is the file name, footer the page number, as Notepad prints by default.
    let mut page = 1;
    let mut y = top;
    let mut open = false;
    let centred = |s: &str, y: i32| {
        let w: Vec<u16> = s.encode_utf16().collect();
        let mut size = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut size);
        TextOutW(dc, left + (right - left - size.cx) / 2, y, w.as_ptr(), w.len() as i32);
    };
    let mut expanded: Vec<u16> = Vec::new();
    for line in text.split(|&c| c == 13) {
        expanded.clear();
        for &c in line {
            if c == 9 {
                let pad = 8 - expanded.len() % 8;
                expanded.extend(core::iter::repeat(32).take(pad));
            } else {
                expanded.push(c);
            }
        }
        let mut rest = &expanded[..];
        loop {
            if !ok {
                break;
            }
            if !open {
                ok = StartPage(dc) > 0;
                SelectObject(dc, font);
                centred(title, (top - line_h * 2).max(0));
                y = top;
                open = true;
            }
            let mut fit = 0i32;
            let mut size = SIZE { cx: 0, cy: 0 };
            let probe = rest.len().min(2000) as i32;
            GetTextExtentExPointW(dc, rest.as_ptr(), probe, width, &mut fit, ptr::null_mut(), &mut size);
            let mut cut = (fit.max(1) as usize).min(rest.len());
            if cut < rest.len() {
                if let Some(space) = rest[..cut].iter().rposition(|&c| c == 32) {
                    cut = space + 1;
                }
            }
            TextOutW(dc, left, y, rest.as_ptr(), cut as i32);
            rest = &rest[cut..];
            y += line_h;
            if y + line_h > bottom {
                centred(&alloc::format!("Page {page}"), bottom + line_h);
                ok = ok && EndPage(dc) > 0;
                open = false;
                page += 1;
            }
            if rest.is_empty() {
                break;
            }
        }
    }
    if open {
        centred(&alloc::format!("Page {page}"), bottom + line_h);
        ok = ok && EndPage(dc) > 0;
    }
    if ok {
        EndDoc(dc);
    } else {
        AbortDoc(dc);
    }
    SelectObject(dc, old);
    DeleteObject(font);
    ok
}

/// Up to five suggestions for a misspelled word; None if the word is fine.
pub fn spelling(word: &str) -> Option<Vec<String>> {
    const FACTORY: GUID = guid(0x7AB36653, 0x1796, 0x484B, 0xBDFAE74F1DB7C1DC);
    const IID_FACTORY: GUID = guid(0x8E018A9D, 0x2415, 0x4677, 0xBF08794EA61F94BB);
    let factory = Com::create(&FACTORY, &IID_FACTORY)?;
    unsafe {
        let mut lang = [0u16; 85];
        windows_sys::Win32::Globalization::GetUserDefaultLocaleName(lang.as_mut_ptr(), 85);
        let mut raw = ptr::null_mut();
        if com!(factory, 5, (*const u16, *mut *mut c_void), lang.as_ptr(), &mut raw) < 0 {
            return None;
        }
        let checker = Com(raw);
        let w = wide(word);
        let mut raw = ptr::null_mut();
        if com!(checker, 4, (*const u16, *mut *mut c_void), w.as_ptr(), &mut raw) < 0 {
            return None;
        }
        let errors = Com(raw);
        let mut first = ptr::null_mut();
        if com!(errors, 3, (*mut *mut c_void), &mut first) != 0 || first.is_null() {
            return None;
        }
        drop(Com(first));
        let mut raw = ptr::null_mut();
        let mut out = Vec::new();
        if com!(checker, 5, (*const u16, *mut *mut c_void), w.as_ptr(), &mut raw) >= 0 {
            let list = Com(raw);
            while out.len() < 5 {
                let mut p: *mut u16 = ptr::null_mut();
                let mut got = 0u32;
                if com!(list, 3, (u32, *mut *mut u16, *mut u32), 1, &mut p, &mut got) != 0 {
                    break;
                }
                out.push(from_pwstr(p));
                co_free(p);
            }
        }
        Some(out)
    }
}
