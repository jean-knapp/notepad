//! Markdown support. The control always holds the Markdown source; the
//! "Formatted" view styles it and hides the markers, so saving is lossless.

use crate::doc::{self, get_text, select, selection};
use crate::sys::*;
use crate::{app, menu};
use alloc::{string::String, vec::Vec};

fn apply(h: HWND, from: usize, to: usize, mask: u32, effects: u32, height: i32) {
    if to <= from {
        return;
    }
    select(h, from as i32, to as i32);
    let mut cf = app().base_format();
    cf.mask = mask;
    cf.effects = effects;
    cf.height = height;
    unsafe { send(h, EM_SETCHARFORMAT, SCF_SELECTION, &cf as *const _ as isize) };
}

fn hide(h: HWND, from: usize, to: usize) {
    apply(h, from, to, CFM_HIDDEN, 0x100, 0);
}

fn is(c: u16, ch: u8) -> bool {
    c == ch as u16
}

fn find(t: &[u16], from: usize, pat: &[u8]) -> Option<usize> {
    (from..t.len().saturating_sub(pat.len() - 1)).find(|&i| pat.iter().enumerate().all(|(k, &p)| is(t[i + k], p)))
}

/// Styles bold, italic, strikethrough, code and links inside one line.
fn inline(h: HWND, line: &[u16], base: usize) {
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        let two = |c: u8| rest.len() > 1 && is(rest[0], c) && is(rest[1], c);
        let marker: Option<(&[u8], u32)> = if two(b'*') {
            Some((b"**", CFM_BOLD))
        } else if two(b'_') {
            Some((b"__", CFM_BOLD))
        } else if two(b'~') {
            Some((b"~~", CFM_STRIKEOUT))
        } else if is(rest[0], b'*') {
            Some((b"*", CFM_ITALIC))
        } else if is(rest[0], b'`') {
            Some((b"`", CFM_FACE))
        } else {
            None
        };
        if let Some((m, effect)) = marker {
            let start = i + m.len();
            if let Some(end) = find(line, start + 1, m) {
                if !is(line[start], b' ') {
                    if effect == CFM_FACE {
                        let mut cf = app().base_format();
                        cf.mask = CFM_FACE;
                        cf.face = [0; 32];
                        for (k, c) in "Consolas".encode_utf16().enumerate() {
                            cf.face[k] = c;
                        }
                        select(h, (base + start) as i32, (base + end) as i32);
                        unsafe { send(h, EM_SETCHARFORMAT, SCF_SELECTION, &cf as *const _ as isize) };
                    } else {
                        apply(h, base + start, base + end, effect, effect, 0);
                        inline(h, &line[start..end], base + start);
                    }
                    hide(h, base + i, base + start);
                    hide(h, base + end, base + end + m.len());
                    i = end + m.len();
                    continue;
                }
            }
            i += m.len();
            continue;
        }
        if is(rest[0], b'[') {
            if let Some(mid) = find(line, i + 1, b"](") {
                if let Some(end) = find(line, mid + 2, b")") {
                    apply(h, base + i + 1, base + mid, CFM_UNDERLINE | CFM_COLOR, CFM_UNDERLINE, 0);
                    let mut cf = app().base_format();
                    cf.mask = CFM_COLOR;
                    cf.effects = 0;
                    cf.color = if app().theme.dark { 0x00FF_C266 } else { 0x00B8_5F00 };
                    select(h, (base + i + 1) as i32, (base + mid) as i32);
                    unsafe { send(h, EM_SETCHARFORMAT, SCF_SELECTION, &cf as *const _ as isize) };
                    hide(h, base + i, base + i + 1);
                    hide(h, base + mid, base + end + 1);
                    i = end + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
}

/// Number of leading '#' if the line is a heading.
fn heading_level(line: &[u16]) -> usize {
    let n = line.iter().take_while(|&&c| is(c, b'#')).count();
    if (1..=6).contains(&n) && line.get(n) == Some(&32) {
        n
    } else {
        0
    }
}

pub fn style(h: HWND) {
    let text = get_text(h);
    let (a0, a1) = selection(h);
    unsafe {
        let mask = send(h, EM_GETEVENTMASK, 0, 0);
        send(h, EM_SETEVENTMASK, 0, 0);
        send(h, WM_SETREDRAW, 0, 0);
        let mut scroll = POINT { x: 0, y: 0 };
        send(h, 0x04DD /* EM_GETSCROLLPOS */, 0, &mut scroll as *mut _ as isize);
        let guard = doc::suspend_undo(h);
        let base_cf = app().base_format();
        send(h, EM_SETCHARFORMAT, SCF_ALL, &base_cf as *const _ as isize);
        let body = base_cf.height;
        let mut at = 0;
        let mut fenced = false;
        for line in text.split(|&c| c == 13) {
            let end = at + line.len();
            if line.len() >= 3 && line[..3].iter().all(|&c| is(c, b'`')) {
                fenced = !fenced;
                hide(h, at, end);
            } else if !fenced {
                let level = heading_level(line);
                if level > 0 {
                    let scale = [200, 170, 145, 125, 110, 100][level - 1];
                    apply(h, at, end, CFM_SIZE | CFM_BOLD, CFM_BOLD, body * scale / 100);
                    hide(h, at, at + level + 1);
                    inline(h, &line[level + 1..], at + level + 1);
                } else {
                    inline(h, line, at);
                }
            }
            at = end + 1;
        }
        drop(guard);
        select(h, a0, a1);
        send(h, 0x04DE /* EM_SETSCROLLPOS */, 0, &scroll as *const _ as isize);
        send(h, WM_SETREDRAW, 1, 0);
        send(h, EM_SETEVENTMASK, 0, mask);
        InvalidateRect(h, core::ptr::null(), 1);
    }
}

/// Expands the selection to whole lines and returns them.
fn selected_lines(h: HWND) -> (usize, usize, Vec<u16>) {
    let text = get_text(h);
    let (a, b) = selection(h);
    let (a, b) = ((a.max(0) as usize).min(text.len()), (b.max(0) as usize).min(text.len()));
    let start = text[..a].iter().rposition(|&c| c == 13).map_or(0, |i| i + 1);
    let end = text[b..].iter().position(|&c| c == 13).map_or(text.len(), |i| b + i);
    (start, end, text[start..end].to_vec())
}

fn edit_lines(h: HWND, f: impl Fn(usize, &str) -> String) {
    let (start, end, block) = selected_lines(h);
    let block = String::from_utf16_lossy(&block);
    let mut out = String::new();
    for (n, line) in block.split('\r').enumerate() {
        if n > 0 {
            out.push('\r');
        }
        out.push_str(&f(n, line));
    }
    select(h, start as i32, end as i32);
    doc::replace_selection(h, &out);
}

fn strip_prefix(line: &str) -> &str {
    let t = line.trim_start_matches(' ');
    if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        return r;
    }
    let digits = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 {
        if let Some(r) = t[digits..].strip_prefix(". ") {
            return r;
        }
    }
    line
}

/// Toggles an inline marker such as `**` around the selection.
fn wrap(h: HWND, marker: &str) {
    let m = marker.len() as i32;
    let (a, b) = selection(h);
    let around: Vec<u16> = doc::get_range(h, a - m, a).into_iter().chain(doc::get_range(h, b, b + m)).collect();
    let selected = String::from_utf16_lossy(&doc::get_range(h, a, b));
    let doubled: String = [marker, marker].concat();
    if a >= m && String::from_utf16_lossy(&around) == doubled {
        select(h, a - m, b + m);
        doc::replace_selection(h, &selected);
        select(h, a - m, b - m);
    } else {
        doc::replace_selection(h, &[marker, &selected, marker].concat());
        select(h, a + m, b + m);
    }
}

pub const BOLD: u16 = 300;
pub const ITALIC: u16 = 301;
pub const STRIKE: u16 = 302;
pub const BULLET: u16 = 303;
pub const NUMBERED: u16 = 304;
pub const INDENT: u16 = 305;
pub const OUTDENT: u16 = 306;
pub const CLEAR: u16 = 307;
pub const LINK: u16 = 308;
/// HEADING + 0 is body text, HEADING + 1..=6 are heading levels.
pub const HEADING: u16 = 310;

pub fn command(h: HWND, id: u16) {
    match id {
        BOLD => wrap(h, "**"),
        ITALIC => wrap(h, "*"),
        STRIKE => wrap(h, "~~"),
        BULLET => edit_lines(h, |_, l| ["- ", strip_prefix(l)].concat()),
        NUMBERED => edit_lines(h, |n, l| alloc::format!("{}. {}", n + 1, strip_prefix(l))),
        INDENT => edit_lines(h, |_, l| ["  ", l].concat()),
        OUTDENT => edit_lines(h, |_, l| l.strip_prefix("  ").unwrap_or(l).into()),
        CLEAR => {
            let (a, b) = selection(h);
            if a == b {
                let (start, end, _) = selected_lines(h);
                select(h, start as i32, end as i32);
            }
            let (a, b) = selection(h);
            let t = String::from_utf16_lossy(&doc::get_range(h, a, b));
            let mut out = String::new();
            for (n, line) in t.split('\r').enumerate() {
                if n > 0 {
                    out.push('\r');
                }
                let line = strip_prefix(line.trim_start_matches('#').trim_start_matches(' '));
                out.push_str(&line.replace("**", "").replace("~~", "").replace('*', "").replace('`', ""));
            }
            doc::replace_selection(h, &out);
        }
        LINK => {
            let (a, b) = selection(h);
            let selected = String::from_utf16_lossy(&doc::get_range(h, a, b));
            if let Some(url) = crate::dialog::prompt("Link", "Address", "", "Insert") {
                let label = if selected.is_empty() { url.clone() } else { selected };
                doc::replace_selection(h, &["[", &label, "](", &url, ")"].concat());
            }
        }
        _ if (HEADING..=HEADING + 6).contains(&id) => {
            let level = (id - HEADING) as usize;
            edit_lines(h, |_, l| {
                let bare = l.trim_start_matches('#').trim_start_matches(' ');
                if level == 0 {
                    bare.into()
                } else {
                    ["######".get(..level).unwrap_or("#"), " ", bare].concat()
                }
            });
        }
        _ if id >= menu::GRID_BASE => {
            let rows = (id - menu::GRID_BASE) / 10 + 1;
            let cols = (id - menu::GRID_BASE) % 10 + 1;
            insert_table(h, rows, cols);
        }
        _ => {}
    }
}

pub fn insert_table(h: HWND, rows: u16, cols: u16) {
    let row = |cell: &str| {
        let mut s = String::from("|");
        for _ in 0..cols {
            s.push_str(cell);
            s.push('|');
        }
        s.push('\r');
        s
    };
    let mut out = row("     ");
    out.push_str(&row(" --- "));
    for _ in 0..rows {
        out.push_str(&row("     "));
    }
    doc::replace_selection(h, &out);
}
