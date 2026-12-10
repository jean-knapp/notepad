//! Title bar with tabs, menu bar, formatting toolbar and status bar.

use crate::gfx::*;
use crate::sys::*;
use crate::{app, doc, menu, s};
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq)]
pub enum Hit {
    None,
    Tab(usize),
    TabClose(usize),
    NewTab,
    Minimize,
    Maximize,
    Close,
    Menu(usize),
    Tool(usize),
    Settings,
    Zoom,
    Mode,
}

pub const TITLE_H: i32 = 42;
pub const MENU_H: i32 = 32;
pub const STATUS_H: i32 = 32;

/// Toolbar entries: (glyph or 0 for text, width, has dropdown arrow).
pub const TOOLS: [(u16, i32, bool); 8] = [
    (0, 56, true),       // headings
    (0xE8FD, 56, true),  // lists
    (0xE8DD, 32, false), // bold
    (0xE8DB, 32, false), // italic
    (0xEDE0, 32, false), // strikethrough
    (0xE71B, 32, false), // link
    (0xE80A, 56, true),  // table
    (0xED62, 32, false), // clear formatting
];

pub fn tab_rects(width: i32) -> (Vec<RECT>, RECT) {
    let n = app().tabs.len().max(1) as i32;
    let left = s(42);
    let room = width - left - s(138) - s(80);
    let tw = (room / n).clamp(s(36), s(240));
    let tabs = (0..app().tabs.len() as i32).map(|i| rect(left + i * tw, s(10), tw - s(1), s(32))).collect();
    let plus = rect(left + n * tw + s(5), s(15), s(32), s(24));
    (tabs, plus)
}

fn close_rect(tab: &RECT) -> RECT {
    rect(tab.right - s(36), tab.top + s(4), s(30), s(24))
}

fn caption_rects(width: i32) -> [RECT; 3] {
    [rect(width - s(138), 0, s(46), s(32)), rect(width - s(92), 0, s(46), s(32)), rect(width - s(46), 0, s(46), s(32))]
}

pub fn menu_rects() -> [RECT; 3] {
    let y = s(TITLE_H);
    [rect(s(4), y, s(41), s(MENU_H)), rect(s(53), y, s(44), s(MENU_H)), rect(s(105), y, s(50), s(MENU_H))]
}

pub fn tool_rects(width: i32) -> Vec<RECT> {
    if !app().cfg.formatting {
        return Vec::new();
    }
    let total: i32 = TOOLS.iter().map(|t| s(t.1)).sum();
    // Centred, but never overlapping the menus.
    let mut x = ((width - total) / 2).max(s(165));
    TOOLS
        .iter()
        .map(|t| {
            let r = rect(x, s(TITLE_H), s(t.1), s(MENU_H));
            x += s(t.1);
            r
        })
        .collect()
}

fn gear_rect(width: i32) -> RECT {
    rect(width - s(38), s(TITLE_H), s(30), s(MENU_H))
}

/// Status bar cells that react to clicks: (document mode, zoom).
fn status_hits(area: RECT) -> (RECT, RECT) {
    let y = area.bottom - s(STATUS_H);
    (rect(s(304), y, s(140), s(STATUS_H)), rect(area.right - s(380), y, s(68), s(STATUS_H)))
}

pub fn hit(x: i32, y: i32) -> Hit {
    let a = app();
    let area = client_rect(a.hwnd);
    let w = area.right;
    let caps = caption_rects(w);
    for (i, h) in [Hit::Minimize, Hit::Maximize, Hit::Close].into_iter().enumerate() {
        if contains(&caps[i], x, y) {
            return h;
        }
    }
    if y < s(TITLE_H) {
        let (tabs, plus) = tab_rects(w);
        if contains(&plus, x, y) {
            return Hit::NewTab;
        }
        for (i, r) in tabs.iter().enumerate() {
            if contains(r, x, y) {
                let roomy = r.right - r.left > s(70) || i == a.current;
                return if roomy && contains(&close_rect(r), x, y) { Hit::TabClose(i) } else { Hit::Tab(i) };
            }
        }
        return Hit::None;
    }
    if y < s(TITLE_H + MENU_H) {
        if let Some(i) = menu_rects().iter().position(|r| contains(r, x, y)) {
            return Hit::Menu(i);
        }
        if contains(&gear_rect(w), x, y) {
            return Hit::Settings;
        }
        if let Some(i) = tool_rects(w).iter().position(|r| contains(r, x, y)) {
            return Hit::Tool(i);
        }
        return Hit::None;
    }
    if a.cfg.status_bar {
        let (mode, zoom) = status_hits(area);
        if contains(&zoom, x, y) {
            return Hit::Zoom;
        }
        if contains(&mode, x, y) && a.tabs[a.current].markdown {
            return Hit::Mode;
        }
    }
    Hit::None
}

pub fn paint_caption(c: &mut Canvas, width: i32) {
    let a = app();
    let t = a.theme;
    let f = a.fonts.get(Face::Icons, s(10));
    let zoomed = unsafe { IsZoomed(a.hwnd) } != 0;
    let glyphs = [0xE921, if zoomed { 0xE923 } else { 0xE922 }, 0xE8BB];
    let ids = [Hit::Minimize, Hit::Maximize, Hit::Close];
    for (i, r) in caption_rects(width).into_iter().enumerate() {
        let mut color = if a.active { t.text } else { t.disabled };
        if a.hover == ids[i] {
            if i == 2 {
                c.fill(r, 0xFFC42B1C);
                color = 0xFFFFFFFF;
            } else {
                c.fill(r, t.hover);
            }
        }
        c.text(&menu::glyph_str(glyphs[i]), r, f, color, CENTER);
    }
}

/// Paints the title and menu bars.
pub fn paint_top(c: &mut Canvas, width: i32) {
    let a = app();
    let t = a.theme;
    c.fill(rect(0, 0, width, s(TITLE_H)), t.title);
    c.fill(rect(0, s(TITLE_H), width, s(MENU_H)), t.layer);
    c.icon(s(16), s(17), s(16), a.icon);

    let small = a.fonts.get(Face::Ui, s(12));
    let bold = a.fonts.get(Face::Semibold, s(12));
    let tiny = a.fonts.get(Face::Icons, s(10));
    let icons = a.fonts.get(Face::Icons, s(16));
    let (tabs, plus) = tab_rects(width);
    for (i, r) in tabs.iter().enumerate() {
        let active = i == a.current;
        let hot = a.hover == Hit::Tab(i) || a.hover == Hit::TabClose(i);
        if active {
            c.round_corners(*r, s(8), 3, t.layer);
        } else if hot {
            c.round(rect(r.left + s(2), r.top + s(2), r.right - r.left - s(4), s(26)), s(5), t.hover);
        }
        let wide_enough = r.right - r.left > s(70);
        let show_close = active || (hot && wide_enough);
        let modified = a.tabs[i].modified;
        let end = if show_close || modified { r.right - s(40) } else { r.right - s(8) };
        let title = a.tabs[i].title();
        let color = if active { t.text } else { t.dim };
        c.text(&title, RECT { left: r.left + s(9), top: r.top, right: end, bottom: r.bottom - s(2) }, if active { bold } else { small }, color, LEFT);
        let cr = close_rect(r);
        if a.hover == Hit::TabClose(i) {
            c.round(cr, s(4), t.hover);
        }
        // Unsaved tabs show a dot until the pointer is over them.
        if modified && !hot {
            c.round(rect((cr.left + cr.right) / 2 - s(4), (cr.top + cr.bottom) / 2 - s(4), s(8), s(8)), s(4), t.text);
        } else if show_close {
            c.text(&menu::glyph_str(0xE8BB), cr, tiny, color, CENTER);
        }
    }
    if a.hover == Hit::NewTab {
        c.round(plus, s(4), t.hover);
    }
    let plus_font = a.fonts.get(Face::Icons, s(12));
    c.text(&menu::glyph_str(0xE710), plus, plus_font, t.text, CENTER);
    paint_caption(c, width);

    let ui = a.fonts.get(Face::Ui, s(14));
    for (i, (r, name)) in menu_rects().into_iter().zip(["File", "Edit", "View"]).enumerate() {
        if a.hover == Hit::Menu(i) || a.open_menu == Some(i) {
            c.round(rect(r.left, r.top + s(1), r.right - r.left, s(30)), s(4), t.hover);
        }
        c.text(name, r, ui, t.text, CENTER);
    }
    let chevron = a.fonts.get(Face::Icons, s(8));
    for (i, r) in tool_rects(width).into_iter().enumerate() {
        if r.right > width - s(44) {
            break;
        }
        if a.hover == Hit::Tool(i) {
            c.round(rect(r.left, r.top + s(1), r.right - r.left, s(30)), s(4), t.hover);
        }
        let (g, _, drop) = TOOLS[i];
        let face = if drop { rect(r.left + s(6), r.top, s(28), s(MENU_H)) } else { r };
        if g == 0 {
            c.text("H1", face, ui, t.text, CENTER);
        } else {
            c.text(&menu::glyph_str(g), face, icons, t.text, CENTER);
        }
        if drop {
            c.text(&menu::glyph_str(0xE70D), rect(r.right - s(22), r.top, s(14), s(MENU_H)), chevron, t.dim, CENTER);
        }
    }
    let gear = gear_rect(width);
    if a.hover == Hit::Settings {
        c.round(gear, s(4), t.hover);
    }
    c.text(&menu::glyph_str(0xE713), gear, icons, t.text, CENTER);
}

pub fn paint_status(c: &mut Canvas, area: RECT) {
    let a = app();
    let t = a.theme;
    let y = area.bottom - s(STATUS_H);
    c.fill(rect(0, y, area.right, s(STATUS_H)), t.layer);
    let f = a.fonts.get(Face::Ui, s(12));
    let h = a.edit();
    let (from, to) = doc::selection(h);
    let total = doc::text_length(h);
    let (line, col) = doc::position(h, to);
    let tab = &a.tabs[a.current];
    let position = alloc::format!("Ln {line}, Col {col}");
    let plural = if total == 1 { "" } else { "s" };
    let count = if to > from {
        alloc::format!("{} of {} character{}", grouped((to - from) as usize), grouped(total), plural)
    } else {
        alloc::format!("{} character{}", grouped(total), plural)
    };
    let mode = if !tab.markdown {
        "Plain text"
    } else if tab.formatted {
        "Formatted"
    } else {
        "Markdown syntax"
    };
    let (mode_r, zoom_r) = status_hits(area);
    match a.hover {
        Hit::Zoom => c.round(rect(zoom_r.left + s(4), y + s(3), s(60), s(26)), s(4), t.hover),
        Hit::Mode => c.round(rect(mode_r.left + s(4), y + s(3), s(120), s(26)), s(4), t.hover),
        _ => {}
    }
    let text = |c: &mut Canvas, v: &str, x: i32, w: i32| c.text(v, rect(x, y, w, s(STATUS_H) - s(1)), f, t.dim, LEFT);
    let divider = |c: &mut Canvas, x: i32| c.fill(rect(x, y + s(8), s(1), s(16)), t.divider);
    let right = area.right;
    text(c, &position, s(16), s(80));
    // The right-hand cells win when the window is narrow.
    if right > s(600) {
        divider(c, s(96));
        text(c, &count, s(105), s(190));
        divider(c, s(304));
    }
    if right > s(760) {
        text(c, mode, s(313), s(130));
    }
    divider(c, right - s(380));
    text(c, &alloc::format!("{}%", a.zoom), right - s(362), s(50));
    divider(c, right - s(312));
    text(c, tab.eol.name(), right - s(300), s(150));
    divider(c, right - s(144));
    text(c, tab.encoding.name(), right - s(126), s(120));
}

/// 1234567 -> "1,234,567"
fn grouped(n: usize) -> alloc::string::String {
    let digits = alloc::format!("{n}");
    let mut out = alloc::string::String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
