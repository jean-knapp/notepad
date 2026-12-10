//! A tab's document: encodings, line endings and the RichEdit control that holds it.

use crate::sys::*;
use crate::{app, markdown, s};
use alloc::{string::String, vec::Vec};
use core::ptr;
use windows_sys::Win32::Globalization::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Encoding {
    Ansi,
    Utf16Le,
    Utf16Be,
    Utf8Bom,
    Utf8,
}

pub const ENCODINGS: [Encoding; 5] =
    [Encoding::Ansi, Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Utf8Bom, Encoding::Utf8];

impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Encoding::Ansi => "ANSI",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Utf8Bom => "UTF-8 with BOM",
            Encoding::Utf8 => "UTF-8",
        }
    }
    pub fn from_index(i: u32) -> Encoding {
        ENCODINGS.get(i as usize).copied().unwrap_or(Encoding::Utf8)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Eol {
    Crlf,
    Lf,
    Cr,
}

impl Eol {
    pub fn name(self) -> &'static str {
        match self {
            Eol::Crlf => "Windows (CRLF)",
            Eol::Lf => "Unix (LF)",
            Eol::Cr => "Macintosh (CR)",
        }
    }
    pub fn from_index(i: u32) -> Eol {
        match i {
            1 => Eol::Lf,
            2 => Eol::Cr,
            _ => Eol::Crlf,
        }
    }
}

fn multibyte(code_page: u32, bytes: &[u8], flags: u32) -> Option<Vec<u16>> {
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    unsafe {
        let n = MultiByteToWideChar(code_page, flags, bytes.as_ptr(), bytes.len() as i32, ptr::null_mut(), 0);
        if n <= 0 {
            return None;
        }
        let mut out = alloc::vec![0u16; n as usize];
        MultiByteToWideChar(code_page, flags, bytes.as_ptr(), bytes.len() as i32, out.as_mut_ptr(), n);
        Some(out)
    }
}

/// Detects the encoding and returns text with every line break turned into '\r',
/// which is what RichEdit uses internally.
pub fn decode(bytes: &[u8]) -> (Vec<u16>, Encoding, Eol) {
    let units = |b: &[u8], be: bool| -> Vec<u16> {
        b.chunks_exact(2)
            .map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
            .collect()
    };
    let (mut text, enc) = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        (multibyte(CP_UTF8, &bytes[3..], 0).unwrap_or_default(), Encoding::Utf8Bom)
    } else if bytes.starts_with(&[0xFF, 0xFE]) {
        (units(&bytes[2..], false), Encoding::Utf16Le)
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        (units(&bytes[2..], true), Encoding::Utf16Be)
    } else if let Some(t) = multibyte(CP_UTF8, bytes, MB_ERR_INVALID_CHARS) {
        (t, Encoding::Utf8)
    } else {
        (multibyte(CP_ACP, bytes, 0).unwrap_or_default(), Encoding::Ansi)
    };

    let eol = match text.iter().position(|&c| c == 13 || c == 10) {
        Some(i) if text[i] == 10 => Eol::Lf,
        Some(i) if text.get(i + 1) != Some(&10) => Eol::Cr,
        _ => Eol::Crlf,
    };
    // Normalise in place; the result is never longer than the input.
    let mut w = 0;
    let mut r = 0;
    while r < text.len() {
        let mut c = text[r];
        if c == 13 && text.get(r + 1) == Some(&10) {
            r += 1;
        }
        if c == 10 {
            c = 13;
        }
        // RichEdit stops at NUL, so show it as a space like the original does.
        text[w] = if c == 0 { 32 } else { c };
        w += 1;
        r += 1;
    }
    text.truncate(w);
    (text, enc, eol)
}

/// Returns the file bytes and whether any character could not be represented.
pub fn encode(text: &[u16], enc: Encoding, eol: Eol) -> (Vec<u8>, bool) {
    let mut t = Vec::with_capacity(text.len() + 16);
    for &c in text {
        if c == 13 {
            match eol {
                Eol::Crlf => t.extend_from_slice(&[13, 10]),
                Eol::Lf => t.push(10),
                Eol::Cr => t.push(13),
            }
        } else {
            t.push(c);
        }
    }
    let narrow = |cp: u32, prefix: &[u8], lossy: &mut bool| -> Vec<u8> {
        let mut out = prefix.to_vec();
        if t.is_empty() {
            return out;
        }
        unsafe {
            let mut used = 0i32;
            let used_ptr = if cp == CP_ACP { &mut used as *mut i32 } else { ptr::null_mut() };
            let n = WideCharToMultiByte(cp, 0, t.as_ptr(), t.len() as i32, ptr::null_mut(), 0, ptr::null(), ptr::null_mut());
            let start = out.len();
            out.resize(start + n.max(0) as usize, 0);
            WideCharToMultiByte(cp, 0, t.as_ptr(), t.len() as i32, out.as_mut_ptr().add(start), n, ptr::null(), used_ptr);
            *lossy = used != 0;
        }
        out
    };
    let mut lossy = false;
    let bytes = match enc {
        Encoding::Utf8 => narrow(CP_UTF8, &[], &mut lossy),
        Encoding::Utf8Bom => narrow(CP_UTF8, &[0xEF, 0xBB, 0xBF], &mut lossy),
        Encoding::Ansi => narrow(CP_ACP, &[], &mut lossy),
        Encoding::Utf16Le => [0xFF, 0xFE].into_iter().chain(t.iter().flat_map(|c| c.to_le_bytes())).collect(),
        Encoding::Utf16Be => [0xFE, 0xFF].into_iter().chain(t.iter().flat_map(|c| c.to_be_bytes())).collect(),
    };
    (bytes, lossy)
}

pub struct Tab {
    pub path: Option<String>,
    /// The editor is created the first time the tab is shown.
    pub edit: HWND,
    pub pending: Vec<u16>,
    pub encoding: Encoding,
    pub eol: Eol,
    pub modified: bool,
    pub markdown: bool,
    pub formatted: bool,
    pub mtime: u64,
    pub caret: i32,
}

pub fn is_markdown_path(p: &str) -> bool {
    let b = p.as_bytes();
    let ends = |s: &[u8]| b.len() >= s.len() && b[b.len() - s.len()..].eq_ignore_ascii_case(s);
    ends(b".md") || ends(b".markdown")
}

pub fn file_name(p: &str) -> &str {
    p.rsplit(['\\', '/']).next().unwrap_or(p)
}

impl Tab {
    pub fn new() -> Tab {
        Tab {
            path: None,
            edit: ptr::null_mut(),
            pending: Vec::new(),
            encoding: Encoding::Utf8,
            eol: Eol::Crlf,
            modified: false,
            markdown: false,
            formatted: false,
            mtime: 0,
            caret: 0,
        }
    }

    /// Untitled tabs are named after their first line, as Notepad does.
    pub fn title(&self) -> String {
        if let Some(p) = &self.path {
            return file_name(p).into();
        }
        let head: Vec<u16> = if self.edit.is_null() {
            self.pending.iter().take(80).copied().collect()
        } else {
            get_range(self.edit, 0, 80)
        };
        let line = head.split(|&c| c == 13).next().unwrap_or(&[]);
        let t = String::from_utf16_lossy(line);
        let t = t.trim().trim_start_matches('#').trim();
        if t.is_empty() {
            "Untitled".into()
        } else {
            t.chars().take(40).collect()
        }
    }

    pub fn text(&self) -> Vec<u16> {
        if self.edit.is_null() {
            self.pending.clone()
        } else {
            get_text(self.edit)
        }
    }

    pub fn is_blank(&self) -> bool {
        self.path.is_none() && !self.modified && self.length() == 0
    }

    pub fn length(&self) -> usize {
        if self.edit.is_null() {
            self.pending.len()
        } else {
            text_length(self.edit)
        }
    }

    pub fn realize(&mut self) {
        if !self.edit.is_null() {
            return;
        }
        self.edit = create_edit();
        let text = core::mem::take(&mut self.pending);
        set_text(self.edit, &text);
        self.apply_view();
        unsafe {
            let sel = CharRange { min: self.caret, max: self.caret };
            send(self.edit, EM_EXSETSEL, 0, &sel as *const _ as isize);
            send(self.edit, EM_SCROLLCARET, 0, 0);
        }
    }

    /// Reapplies font, colours, wrapping, zoom and Markdown styling.
    pub fn apply_view(&mut self) {
        if self.edit.is_null() {
            return;
        }
        let a = app();
        let h = self.edit;
        unsafe {
            let mask = send(h, EM_GETEVENTMASK, 0, 0);
            send(h, EM_SETEVENTMASK, 0, 0);
            let theme = if a.theme.dark { "DarkMode_Explorer" } else { "Explorer" };
            windows_sys::Win32::UI::Controls::SetWindowTheme(h, wide(theme).as_ptr(), ptr::null());
            send(h, EM_SETBKGNDCOLOR, 0, crate::gfx::colorref(a.theme.editor) as isize);
            send(h, EM_SETTARGETDEVICE, 0, if a.cfg.word_wrap { 0 } else { 1 });
            windows_sys::Win32::UI::Controls::ShowScrollBar(h, SB_HORZ, (!a.cfg.word_wrap) as i32);
            let undo = suspend_undo(h);
            let cf = a.base_format();
            send(h, EM_SETCHARFORMAT, SCF_ALL, &cf as *const _ as isize);
            drop(undo);
            send(h, EM_SETZOOM, a.zoom as usize, 100);
            set_margins(h);
            if self.formatted {
                markdown::style(h);
            }
            send(h, EM_SETEVENTMASK, 0, mask);
            InvalidateRect(h, ptr::null(), 1);
        }
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        if !self.edit.is_null() {
            unsafe { DestroyWindow(self.edit) };
        }
    }
}

/// Keeps text away from the window edges the way Notepad does.
pub fn set_margins(h: HWND) {
    let r = client_rect(h);
    let inner = RECT { left: s(16), top: s(14), right: r.right - s(8), bottom: r.bottom - s(4) };
    unsafe { send(h, 0x00B3 /* EM_SETRECT */, 0, &inner as *const _ as isize) };
}

fn create_edit() -> HWND {
    let a = app();
    unsafe {
        let h = CreateWindowExW(
            0,
            wide("RICHEDIT50W").as_ptr(),
            ptr::null(),
            WS_CHILD | WS_CLIPSIBLINGS | WS_VSCROLL | WS_HSCROLL
                | (ES_MULTILINE | ES_AUTOVSCROLL | ES_AUTOHSCROLL | ES_NOHIDESEL | ES_WANTRETURN) as u32,
            0, 0, 100, 100,
            a.hwnd,
            ptr::null_mut(),
            instance(),
            ptr::null(),
        );
        send(h, EM_EXLIMITTEXT, 0, 0x7FFF_FFF0);
        // Never let the control substitute fonts behind the user's back on plain text.
        let lang = send(h, EM_GETLANGOPTIONS, 0, 0) & !0x0002; // IMF_AUTOFONT
        let spell = if a.cfg.spell_check { 0x0800 } else { 0 }; // IMF_SPELLCHECKING
        if a.cfg.spell_check {
            send(h, EM_SETEDITSTYLE, 0x0001_0000, 0x0001_0000); // SES_USECTF
        }
        send(h, EM_SETLANGOPTIONS, 0, lang | spell);
        send(h, EM_SETEVENTMASK, 0, ENM_CHANGE | ENM_SELCHANGE);
        windows_sys::Win32::UI::Shell::DragAcceptFiles(h, 1);
        windows_sys::Win32::UI::Shell::SetWindowSubclass(h, Some(crate::edit_proc), 1, 0);
        h
    }
}

struct StreamState<'a> {
    data: &'a [u8],
}

unsafe extern "system" fn stream_in(cookie: usize, buf: *mut u8, cb: i32, done: *mut i32) -> u32 {
    let state = &mut *(cookie as *mut StreamState);
    let n = state.data.len().min(cb as usize);
    ptr::copy_nonoverlapping(state.data.as_ptr(), buf, n);
    state.data = &state.data[n..];
    *done = n as i32;
    0
}

/// Replaces the whole document. Streaming avoids treating "{\rtf" text as RTF.
pub fn set_text(h: HWND, text: &[u16]) {
    let bytes = unsafe { core::slice::from_raw_parts(text.as_ptr() as *const u8, text.len() * 2) };
    let mut state = StreamState { data: bytes };
    let mut es = EditStream { cookie: &mut state as *mut _ as usize, error: 0, callback: stream_in };
    unsafe {
        let mask = send(h, EM_GETEVENTMASK, 0, 0);
        send(h, EM_SETEVENTMASK, 0, 0);
        // SF_TEXT | SF_UNICODE
        send(h, EM_STREAMIN, 0x11, &mut es as *mut _ as isize);
        send(h, 0x00CD /* EM_EMPTYUNDOBUFFER */, 0, 0);
        send(h, EM_SETEVENTMASK, 0, mask);
    }
}

pub fn text_length(h: HWND) -> usize {
    #[repr(C)]
    struct LengthEx {
        flags: u32,
        codepage: u32,
    }
    let q = LengthEx { flags: 8 /* GTL_NUMCHARS */, codepage: 1200 };
    unsafe { send(h, EM_GETTEXTLENGTHEX, &q as *const _ as usize, 0).max(0) as usize }
}

pub fn get_text(h: HWND) -> Vec<u16> {
    #[repr(C)]
    struct TextEx {
        cb: u32,
        flags: u32,
        codepage: u32,
        default_char: *const u8,
        used: *mut i32,
    }
    let n = text_length(h);
    let mut buf = alloc::vec![0u16; n + 1];
    let q = TextEx { cb: (n as u32 + 1) * 2, flags: 0, codepage: 1200, default_char: ptr::null(), used: ptr::null_mut() };
    let got = unsafe { send(h, EM_GETTEXTEX, &q as *const _ as usize, buf.as_mut_ptr() as isize) };
    buf.truncate((got.max(0) as usize).min(n));
    buf
}

pub fn get_range(h: HWND, min: i32, max: i32) -> Vec<u16> {
    #[repr(C)]
    struct TextRange {
        range: CharRange,
        text: *mut u16,
    }
    let max = max.min(text_length(h) as i32);
    if max <= min {
        return Vec::new();
    }
    let mut buf = alloc::vec![0u16; (max - min) as usize + 1];
    let mut q = TextRange { range: CharRange { min, max }, text: buf.as_mut_ptr() };
    let got = unsafe { send(h, 0x044B /* EM_GETTEXTRANGE */, 0, &mut q as *mut _ as isize) };
    buf.truncate(got.max(0) as usize);
    buf
}

pub fn selection(h: HWND) -> (i32, i32) {
    let mut r = CharRange { min: 0, max: 0 };
    unsafe { send(h, EM_EXGETSEL, 0, &mut r as *mut _ as isize) };
    let max = if r.max < 0 { text_length(h) as i32 } else { r.max };
    (r.min, max)
}

pub fn select(h: HWND, min: i32, max: i32) {
    let r = CharRange { min, max };
    unsafe { send(h, EM_EXSETSEL, 0, &r as *const _ as isize) };
}

pub fn replace_selection(h: HWND, text: &str) {
    unsafe { send(h, EM_REPLACESEL, 1, wide(text).as_ptr() as isize) };
}

/// The control's Text Object Model document.
fn text_document(h: HWND) -> Option<Com> {
    const IID_TEXT_DOCUMENT: GUID = guid(0x8CC497C0, 0xA1DF, 0x11CE, 0x809800AA0047BE5D);
    let mut raw: *mut core::ffi::c_void = ptr::null_mut();
    unsafe { send(h, EM_GETOLEINTERFACE, 0, &mut raw as *mut _ as isize) };
    if raw.is_null() {
        return None;
    }
    Com(raw).query(&IID_TEXT_DOCUMENT)
}

/// 1-based logical line and column of a character offset. The control keeps a
/// paragraph index, so this does not need to copy or scan the document.
pub fn position(h: HWND, at: i32) -> (u32, u32) {
    const PARAGRAPH: i32 = 4; // tomParagraph
    let Some(doc) = text_document(h) else { return (1, 1) };
    let mut raw = ptr::null_mut();
    unsafe {
        if com!(doc, 24, (i32, i32, *mut *mut core::ffi::c_void), at, at, &mut raw) < 0 || raw.is_null() {
            return (1, 1);
        }
        let range = Com(raw);
        let mut line = 1;
        com!(range, 26, (i32, *mut i32), PARAGRAPH, &mut line);
        let mut moved = 0;
        com!(range, 25, (i32, *mut i32), PARAGRAPH, &mut moved);
        let mut start = at;
        com!(range, 14, (*mut i32), &mut start);
        (line.max(1) as u32, (at - start).max(0) as u32 + 1)
    }
}

/// Character offset where 1-based line `n` starts, if there is such a line.
pub fn line_start(text: &[u16], n: usize) -> Option<usize> {
    if n <= 1 {
        return (n == 1).then_some(0);
    }
    text.iter().enumerate().filter(|(_, &c)| c == 13).nth(n - 2).map(|(i, _)| i + 1)
}

/// While the guard lives, formatting changes are not recorded in the undo stack.
pub struct UndoGuard(Option<Com>);

pub fn suspend_undo(h: HWND) -> UndoGuard {
    let doc = text_document(h);
    if let Some(d) = &doc {
        unsafe { com!(d, 22, (i32, *mut i32), -9999995, ptr::null_mut()) };
    }
    UndoGuard(doc)
}

impl Drop for UndoGuard {
    fn drop(&mut self) {
        if let Some(d) = &self.0 {
            unsafe { com!(d, 22, (i32, *mut i32), -9999994, ptr::null_mut()) };
        }
    }
}
