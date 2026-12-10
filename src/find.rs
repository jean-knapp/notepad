//! The floating find and replace bar.

use crate::gfx::*;
use crate::sys::*;
use crate::{app, dialog, doc, menu, s};
use alloc::{string::String, vec::Vec};
use core::ptr;

pub struct Find {
    pub hwnd: HWND,
    pub input: HWND,
    pub replace: HWND,
    pub open: bool,
    pub expanded: bool,
    hover: i32,
    brush: HBRUSH,
}

impl Find {
    pub const fn new() -> Find {
        Find {
            hwnd: ptr::null_mut(),
            input: ptr::null_mut(),
            replace: ptr::null_mut(),
            open: false,
            expanded: false,
            hover: -1,
            brush: ptr::null_mut(),
        }
    }
}

const EXPAND: usize = 0;
const DOWN: usize = 1;
const UP: usize = 2;
const OPTIONS: usize = 3;
const CLOSE: usize = 4;
const REPLACE: usize = 5;
const REPLACE_ALL: usize = 6;

/// Button rectangles for the current width.
fn buttons(w: i32) -> [RECT; 7] {
    [
        rect(s(8), s(9), s(32), s(32)),
        rect(w - s(160), s(9), s(32), s(32)),
        rect(w - s(120), s(9), s(32), s(32)),
        rect(w - s(80), s(9), s(32), s(32)),
        rect(w - s(40), s(9), s(32), s(32)),
        rect(w - s(198), s(49), s(90), s(32)),
        rect(w - s(98), s(49), s(90), s(32)),
    ]
}

fn boxes(w: i32) -> (RECT, RECT) {
    (rect(s(49), s(9), w - s(217), s(32)), rect(s(49), s(49), w - s(258), s(32)))
}

pub fn layout() {
    let a = app();
    if !a.find.open {
        return;
    }
    let client = client_rect(a.hwnd);
    let w = s(706).min(client.right - s(24)).max(s(380));
    let h = s(if a.find.expanded { 90 } else { 50 });
    let (find_box, replace_box) = boxes(w);
    unsafe {
        SetWindowPos(a.find.hwnd, HWND_TOP, (client.right - w) / 2, crate::editor_top() + s(12), w, h, SWP_SHOWWINDOW);
        let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, s(14), s(14));
        SetWindowRgn(a.find.hwnd, region, 1);
        SetWindowPos(a.find.input, ptr::null_mut(), find_box.left + s(10), find_box.top + s(7), find_box.right - find_box.left - s(44), s(19), SWP_NOZORDER);
        SetWindowPos(a.find.replace, ptr::null_mut(), replace_box.left + s(10), replace_box.top + s(7), replace_box.right - replace_box.left - s(20), s(19), SWP_NOZORDER);
        ShowWindow(a.find.replace, if a.find.expanded { SW_SHOW } else { SW_HIDE });
        InvalidateRect(a.find.hwnd, ptr::null(), 1);
    }
}

fn create() {
    let a = app();
    unsafe {
        a.find.hwnd = CreateWindowExW(
            0, wide("NotepadLiteFind").as_ptr(), ptr::null(), WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0, 0, 10, 10, a.hwnd, ptr::null_mut(), instance(), ptr::null(),
        );
        let edit = |cue: &str| {
            let e = CreateWindowExW(
                0, wide("EDIT").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                0, 0, 10, 10, app().find.hwnd, ptr::null_mut(), instance(), ptr::null(),
            );
            send(e, WM_SETFONT, app().fonts.get(Face::Ui, s(14)) as usize, 1);
            // EM_SETCUEBANNER, visible even while focused.
            send(e, 0x1501, 1, wide(cue).as_ptr() as isize);
            e
        };
        a.find.input = edit("Find");
        a.find.replace = edit("Replace");
    }
    retheme();
}

pub fn retheme() {
    let a = app();
    unsafe {
        if !a.find.brush.is_null() {
            DeleteObject(a.find.brush);
        }
        a.find.brush = CreateSolidBrush(colorref(a.theme.input));
        if a.find.open {
            InvalidateRect(a.find.hwnd, ptr::null(), 1);
        }
    }
}

pub fn open(replace: bool) {
    let a = app();
    if a.settings.open {
        return;
    }
    if a.find.hwnd.is_null() {
        create();
    }
    a.find.open = true;
    a.find.expanded = replace;
    // Seed the box with a single-line selection.
    let h = a.edit();
    let (from, to) = doc::selection(h);
    if to > from && to - from < 256 {
        let sel = doc::get_range(h, from, to);
        if !sel.contains(&13) {
            unsafe { SetWindowTextW(a.find.input, wide(&String::from_utf16_lossy(&sel)).as_ptr()) };
        }
    }
    layout();
    unsafe {
        SetFocus(a.find.input);
        send(a.find.input, EM_SETSEL, 0, -1);
    }
}

pub fn close() {
    let a = app();
    if a.find.open {
        a.find.open = false;
        unsafe { ShowWindow(a.find.hwnd, SW_HIDE) };
        crate::focus_editor();
    }
}

fn window_text(h: HWND) -> Vec<u16> {
    if h.is_null() {
        return Vec::new();
    }
    let n = unsafe { GetWindowTextLengthW(h) };
    let mut buf = alloc::vec![0u16; n.max(0) as usize + 1];
    unsafe { GetWindowTextW(h, buf.as_mut_ptr(), n + 1) };
    buf.truncate(n.max(0) as usize);
    buf
}

fn fold(v: &mut [u16]) {
    if !app().cfg.match_case && !v.is_empty() {
        unsafe { CharLowerBuffW(v.as_mut_ptr(), v.len() as u32) };
    }
}

fn search(hay: &[u16], needle: &[u16], from: usize, forward: bool) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    let last = hay.len() - needle.len();
    let matches = |&i: &usize| hay[i] == needle[0] && &hay[i..i + needle.len()] == needle;
    if forward {
        (from..=last).find(matches)
    } else {
        if from == 0 {
            return None;
        }
        (0..=last.min(from - 1)).rev().find(matches)
    }
}

pub fn next(forward: bool) {
    let a = app();
    let mut needle = window_text(a.find.input);
    if needle.is_empty() {
        open(false);
        return;
    }
    let h = a.edit();
    let mut hay = doc::get_text(h);
    fold(&mut hay);
    let shown = String::from_utf16_lossy(&needle);
    fold(&mut needle);
    let (from, to) = doc::selection(h);
    let start = if forward { to } else { from }.max(0) as usize;
    let mut found = search(&hay, &needle, start, forward);
    if found.is_none() && a.cfg.wrap_around {
        found = search(&hay, &needle, if forward { 0 } else { hay.len() }, forward);
    }
    match found {
        Some(i) => {
            doc::select(h, i as i32, (i + needle.len()) as i32);
            unsafe { send(h, EM_SCROLLCARET, 0, 0) };
        }
        None => dialog::message("Notepad", &["Cannot find \"", &shown, "\""].concat()),
    }
}

fn replace_one() {
    let a = app();
    let h = a.edit();
    let mut needle = window_text(a.find.input);
    let (from, to) = doc::selection(h);
    let mut sel = doc::get_range(h, from, to);
    fold(&mut needle);
    fold(&mut sel);
    if !needle.is_empty() && sel == needle {
        doc::replace_selection(h, &String::from_utf16_lossy(&window_text(a.find.replace)));
    }
    next(true);
}

fn replace_all() {
    let a = app();
    let h = a.edit();
    let mut needle = window_text(a.find.input);
    if needle.is_empty() {
        return;
    }
    let with = window_text(a.find.replace);
    let text = doc::get_text(h);
    let mut hay = text.clone();
    fold(&mut hay);
    fold(&mut needle);
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while let Some(i) = search(&hay, &needle, at, true) {
        out.extend_from_slice(&text[at..i]);
        out.extend_from_slice(&with);
        at = i + needle.len();
    }
    if at == 0 {
        dialog::message("Notepad", &["Cannot find \"", &String::from_utf16_lossy(&window_text(a.find.input)), "\""].concat());
        return;
    }
    out.extend_from_slice(&text[at..]);
    out.push(0);
    // One replacement of the whole document, so a single Undo reverts it.
    doc::select(h, 0, -1);
    unsafe { send(h, EM_REPLACESEL, 1, out.as_ptr() as isize) };
    doc::select(h, 0, 0);
}

fn options() {
    let a = app();
    let r = buttons(client_rect(a.find.hwnd).right)[OPTIONS];
    let mut p = POINT { x: r.left, y: r.bottom + s(4) };
    unsafe { ClientToScreen(a.find.hwnd, &mut p) };
    let items = alloc::vec![
        menu::item(1, "Match case", "").flag(menu::CHECKED, a.cfg.match_case),
        menu::item(2, "Wrap around", "").flag(menu::CHECKED, a.cfg.wrap_around),
    ];
    match menu::show(items, p.x - s(120), p.y, p.y - s(40), s(160), &[]) {
        1 => a.cfg.match_case = !a.cfg.match_case,
        2 => a.cfg.wrap_around = !a.cfg.wrap_around,
        _ => {}
    }
}

/// Keys pressed while one of the boxes has focus. Returns true if consumed.
pub fn key(target: HWND, vk: u16) -> bool {
    let a = app();
    if !a.find.open || (target != a.find.input && target != a.find.replace) {
        return false;
    }
    match vk {
        VK_RETURN if target == a.find.replace => replace_one(),
        VK_RETURN => next(!key_down(VK_SHIFT)),
        VK_ESCAPE => close(),
        VK_TAB if a.find.expanded => unsafe {
            SetFocus(if target == a.find.input { a.find.replace } else { a.find.input });
        },
        _ => return false,
    }
    true
}

fn paint(h: HWND) {
    let a = app();
    let t = a.theme;
    let area = client_rect(h);
    let w = area.right;
    let mut c = Canvas::new(area);
    c.fill(area, t.editor);
    c.round(area, s(8), t.flyout);
    c.outline(area, s(8), t.flyout_line);
    let (find_box, replace_box) = boxes(w);
    let font = a.fonts.get(Face::Ui, s(14));
    let icons = a.fonts.get(Face::Icons, s(16));
    let small_icons = a.fonts.get(Face::Icons, s(12));
    let field = |c: &mut Canvas, r: RECT| {
        c.round(r, s(4), t.input);
        c.fill(rect(r.left + s(2), r.bottom - s(1), r.right - r.left - s(4), s(1)), t.input_line);
    };
    field(&mut c, find_box);
    c.text(&menu::glyph_str(0xE721), rect(find_box.right - s(28), find_box.top, s(20), s(32)), small_icons, t.dim, CENTER);
    if a.find.expanded {
        field(&mut c, replace_box);
    }
    let b = buttons(w);
    let glyphs = [if a.find.expanded { 0xE70E } else { 0xE70D }, 0xE74B, 0xE74A, 0xE9E9, 0xE8BB];
    for (i, &g) in glyphs.iter().enumerate() {
        if a.find.hover == i as i32 {
            c.round(b[i], s(4), t.hover);
        }
        let f = if i == EXPAND || i == CLOSE { small_icons } else { icons };
        c.text(&menu::glyph_str(g), b[i], f, t.text, CENTER);
    }
    if a.find.expanded {
        for (i, label) in [(REPLACE, "Replace"), (REPLACE_ALL, "Replace all")] {
            c.round(b[i], s(4), t.control);
            if a.find.hover == i as i32 {
                c.round(b[i], s(4), t.hover);
            }
            c.text(label, b[i], font, t.text, CENTER);
        }
    }
    unsafe {
        let hdc = GetDC(h);
        c.present(hdc);
        ReleaseDC(h, hdc);
    }
}

pub unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let x = (l & 0xFFFF) as i16 as i32;
    let y = ((l >> 16) & 0xFFFF) as i16 as i32;
    let a = app();
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = core::mem::zeroed();
            BeginPaint(h, &mut ps);
            paint(h);
            EndPaint(h, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE | WM_LBUTTONUP => {
            let count = if a.find.expanded { 7 } else { 5 };
            let over = buttons(client_rect(h).right)[..count].iter().position(|r| contains(r, x, y));
            if m == WM_LBUTTONUP {
                match over {
                    Some(EXPAND) => {
                        a.find.expanded = !a.find.expanded;
                        layout();
                    }
                    Some(DOWN) => next(true),
                    Some(UP) => next(false),
                    Some(OPTIONS) => options(),
                    Some(CLOSE) => close(),
                    Some(REPLACE) => replace_one(),
                    Some(REPLACE_ALL) => replace_all(),
                    _ => {}
                }
            } else {
                let over = over.map_or(-1, |i| i as i32);
                if over != a.find.hover {
                    a.find.hover = over;
                    InvalidateRect(h, ptr::null(), 0);
                }
                let mut tm = TRACKMOUSEEVENT { cbSize: core::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                TrackMouseEvent(&mut tm);
            }
            0
        }
        WM_MOUSELEAVE => {
            a.find.hover = -1;
            InvalidateRect(h, ptr::null(), 0);
            0
        }
        WM_CTLCOLOREDIT => {
            SetTextColor(w as HDC, colorref(a.theme.text));
            SetBkColor(w as HDC, colorref(a.theme.input));
            a.find.brush as isize
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
