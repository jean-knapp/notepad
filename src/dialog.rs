//! In-window modal dialogs in the WinUI ContentDialog style.

use crate::gfx::*;
use crate::sys::*;
use crate::{app, s};
use alloc::{string::String, vec::Vec};
use core::ptr;
use windows_sys::Win32::Storage::Xps::PrintWindow;

struct State {
    title: String,
    body: String,
    label: Option<String>,
    buttons: Vec<String>,
    focus: usize,
    hover: i32,
    result: Option<i32>,
    edit: HWND,
    brush: HBRUSH,
    rects: Vec<RECT>,
    snapshot: HBITMAP,
}

static mut STATE: *mut State = ptr::null_mut();

fn state() -> Option<&'static mut State> {
    unsafe { STATE.as_mut() }
}

fn wrap(c: &Canvas, text: &str, font: HFONT, width: i32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let mut next = line.clone();
            if !next.is_empty() {
                next.push(' ');
            }
            next.push_str(word);
            if c.measure(&next, font) > width && !line.is_empty() {
                lines.push(core::mem::replace(&mut line, word.into()));
            } else {
                line = next;
            }
        }
        lines.push(line);
    }
    lines
}

fn paint(h: HWND) {
    let Some(st) = state() else { return };
    let a = app();
    let t = a.theme;
    let area = client_rect(h);
    let mut c = Canvas::new(area);
    unsafe {
        if !st.snapshot.is_null() {
            let screen = GetDC(h);
            let mem = CreateCompatibleDC(screen);
            let old = SelectObject(mem, st.snapshot);
            c.fill(area, t.editor);
            c.grab(mem, 0, 0);
            SelectObject(mem, old);
            DeleteDC(mem);
            ReleaseDC(h, screen);
        } else {
            c.fill(area, t.editor);
        }
    }
    c.fill(area, if t.dark { 0x66000000 } else { 0x40000000 });

    let title_font = a.fonts.get(Face::Semibold, s(20));
    let font = a.fonts.get(Face::Ui, s(14));
    let n = st.buttons.len() as i32;
    let w = s(if n > 2 { 456 } else { 360 }).min(area.right - s(16));
    let inner = w - s(48);
    let title = wrap(&c, &st.title, title_font, inner);
    let body = if st.body.is_empty() { Vec::new() } else { wrap(&c, &st.body, font, inner) };
    let mut top_h = s(24) + title.len() as i32 * s(28) + s(10) + body.len() as i32 * s(20);
    if st.label.is_some() {
        top_h += s(64);
    }
    top_h += s(18);
    let height = top_h + s(80);
    let x = (area.right - w) / 2;
    let y = ((area.bottom - height) / 2).max(0);
    let card = rect(x, y, w, height);
    c.round(rect(x - s(1), y - s(1), w + s(2), height + s(2)), s(9), if t.dark { 0xFF3A3A3A } else { 0xFFCCCCCC });
    c.round(card, s(8), if t.dark { 0xFF202020 } else { 0xFFF3F3F3 });
    c.round_corners(rect(x, y, w, top_h), s(8), 3, t.flyout);

    let mut cy = y + s(22);
    for line in &title {
        c.text(line, rect(x + s(24), cy, inner, s(28)), title_font, t.text, LEFT);
        cy += s(28);
    }
    cy += s(10);
    for line in &body {
        c.text(line, rect(x + s(24), cy, inner, s(20)), font, t.text, LEFT);
        cy += s(20);
    }
    if let Some(label) = &st.label {
        c.text(label, rect(x + s(24), cy, inner, s(20)), font, t.text, LEFT);
        cy += s(26);
        let boxr = rect(x + s(24), cy, inner, s(32));
        c.round(boxr, s(4), t.input);
        c.fill(rect(boxr.left + s(2), boxr.bottom - s(2), inner - s(4), s(2)), t.accent);
        unsafe { SetWindowPos(st.edit, ptr::null_mut(), boxr.left + s(10), boxr.top + s(7), inner - s(20), s(19), SWP_NOZORDER) };
    }
    st.rects.clear();
    let gap = s(8);
    let bw = (inner - gap * (n - 1).max(1)) / n.max(2);
    let start = x + s(24);
    for (i, label) in st.buttons.iter().enumerate() {
        let r = rect(start + i as i32 * (bw + gap), y + top_h + s(24), bw, s(32));
        let primary = i == 0;
        let hot = st.hover == i as i32;
        c.round(r, s(4), if primary { t.accent } else { t.control });
        if hot {
            c.round(r, s(4), t.hover);
        }
        if st.focus == i && st.label.is_none() {
            c.outline(rect(r.left - s(2), r.top - s(2), bw + s(4), s(36)), s(6), t.text);
        }
        c.text(label, r, font, if primary { t.on_accent } else { t.text }, CENTER);
        st.rects.push(r);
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
            if let Some(st) = state() {
                let over = st.rects.iter().position(|r| contains(r, x, y)).map_or(-1, |i| i as i32);
                if m == WM_LBUTTONUP && over >= 0 {
                    st.result = Some(over);
                } else if over != st.hover {
                    st.hover = over;
                    InvalidateRect(h, ptr::null(), 0);
                }
            }
            0
        }
        WM_CTLCOLOREDIT => {
            let t = app().theme;
            SetTextColor(w as HDC, colorref(t.text));
            SetBkColor(w as HDC, colorref(t.input));
            state().map_or(0, |s| s.brush as isize)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// Shows a dialog and returns (button index or -1, text of the input box).
pub fn show(title: &str, body: &str, input: Option<(&str, &str)>, buttons: &[&str]) -> (i32, String) {
    let a = app();
    if !state().is_none() {
        return (-1, String::new());
    }
    unsafe {
        let area = client_rect(a.hwnd);
        // Capture what is on screen now so it can be shown dimmed behind the card.
        let screen = GetDC(a.hwnd);
        let mem = CreateCompatibleDC(screen);
        let snapshot = CreateCompatibleBitmap(screen, area.right.max(1), area.bottom.max(1));
        let old = SelectObject(mem, snapshot);
        PrintWindow(a.hwnd, mem, 3);
        SelectObject(mem, old);
        DeleteDC(mem);
        ReleaseDC(a.hwnd, screen);

        let mut st = State {
            title: title.into(),
            body: body.into(),
            label: input.map(|i| i.0.into()),
            buttons: buttons.iter().map(|&b| b.into()).collect(),
            focus: 0,
            hover: -1,
            result: None,
            edit: ptr::null_mut(),
            brush: CreateSolidBrush(colorref(a.theme.input)),
            rects: Vec::new(),
            snapshot,
        };
        STATE = &mut st;
        let h = CreateWindowExW(
            0, wide("NotepadLiteDialog").as_ptr(), ptr::null(), WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0, 0, area.right, area.bottom, a.hwnd, ptr::null_mut(), instance(), ptr::null(),
        );
        if let Some((_, initial)) = input {
            st.edit = CreateWindowExW(
                0, wide("EDIT").as_ptr(), wide(initial).as_ptr(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                0, 0, 10, 10, h, ptr::null_mut(), instance(), ptr::null(),
            );
            send(st.edit, WM_SETFONT, a.fonts.get(Face::Ui, s(14)) as usize, 1);
            send(st.edit, EM_SETSEL, 0, -1);
        }
        SetWindowPos(h, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        paint(h);
        SetFocus(if st.edit.is_null() { h } else { st.edit });

        let mut msg: MSG = core::mem::zeroed();
        while st.result.is_none() {
            if GetMessageW(&mut msg, ptr::null_mut(), 0, 0) <= 0 {
                PostQuitMessage(msg.wParam as i32);
                break;
            }
            if msg.message == WM_KEYDOWN {
                match msg.wParam as u16 {
                    VK_ESCAPE => {
                        st.result = Some(-1);
                        continue;
                    }
                    VK_RETURN => {
                        st.result = Some(st.focus as i32);
                        continue;
                    }
                    VK_TAB | VK_LEFT | VK_RIGHT if st.edit.is_null() => {
                        let n = st.buttons.len();
                        let back = msg.wParam as u16 == VK_LEFT || (msg.wParam as u16 == VK_TAB && key_down(VK_SHIFT));
                        st.focus = (st.focus + if back { n - 1 } else { 1 }) % n;
                        InvalidateRect(h, ptr::null(), 0);
                        continue;
                    }
                    _ => {}
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            // Follow the main window if it is resized while the dialog is open.
            let now = client_rect(a.hwnd);
            let mine = client_rect(h);
            if now.right != mine.right || now.bottom != mine.bottom {
                SetWindowPos(h, HWND_TOP, 0, 0, now.right, now.bottom, 0);
                InvalidateRect(h, ptr::null(), 0);
            }
        }
        let mut text = String::new();
        if !st.edit.is_null() {
            let mut buf = [0u16; 2048];
            let n = GetWindowTextW(st.edit, buf.as_mut_ptr(), 2048);
            text = from_wide(&buf[..n.max(0) as usize]);
        }
        let result = st.result.unwrap_or(-1);
        DestroyWindow(h);
        STATE = ptr::null_mut();
        DeleteObject(st.brush);
        DeleteObject(st.snapshot);
        crate::focus_editor();
        InvalidateRect(a.hwnd, ptr::null(), 0);
        (result, text)
    }
}

pub fn active() -> bool {
    state().is_some()
}

pub fn prompt(title: &str, label: &str, initial: &str, ok: &str) -> Option<String> {
    let (b, text) = show(title, "", Some((label, initial)), &[ok, "Cancel"]);
    (b == 0).then_some(text)
}

pub fn message(title: &str, body: &str) {
    show(title, body, None, &["OK"]);
}

pub fn confirm(title: &str, body: &str, yes: &str, no: &str) -> bool {
    show(title, body, None, &[yes, no]).0 == 0
}
