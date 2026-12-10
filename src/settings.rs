//! The settings page. It is drawn directly on the main window.

use crate::gfx::*;
use crate::sys::*;
use crate::{app, menu, s};
use alloc::{string::String, vec::Vec};

pub struct Page {
    pub open: bool,
    pub scroll: i32,
    pub content: i32,
    pub hits: Vec<(RECT, u16)>,
    pub hover: u16,
    expanded: u32,
}

impl Page {
    pub const fn new() -> Page {
        Page { open: false, scroll: 0, content: 0, hits: Vec::new(), hover: 0, expanded: 0 }
    }
    pub fn expand_font(&mut self) {
        self.expanded |= 2;
        crate::repaint();
    }
}

const BACK: u16 = 1;
const EXPAND_THEME: u16 = 2;
const EXPAND_FONT: u16 = 3;
const EXPAND_START: u16 = 4;
const WORD_WRAP: u16 = 5;
const FORMATTING: u16 = 6;
const OPEN_FILES: u16 = 7;
const RECENT: u16 = 8;
const SPELL: u16 = 9;
const FAMILY: u16 = 10;
const STYLE: u16 = 11;
const SIZE: u16 = 12;
const THEME: u16 = 20;
const START: u16 = 30;
const SOURCE: u16 = 40;

const STYLES: [(&str, u32, bool); 4] =
    [("Regular", 400, false), ("Italic", 400, true), ("Bold", 700, false), ("Bold Italic", 700, true)];

struct Painter<'a> {
    c: &'a mut Canvas,
    x: i32,
    w: i32,
    y: i32,
}

impl Painter<'_> {
    fn section(&mut self, name: &str) {
        let a = app();
        let f = a.fonts.get(Face::Ui, s(14));
        self.c.text(name, rect(self.x - s(1), self.y + s(8), self.w, s(20)), f, a.theme.text, LEFT);
        self.y += s(36);
    }

    /// A settings card; returns its rectangle. `id` makes the whole card clickable.
    fn card(&mut self, glyph: u16, title: &str, desc: &str, id: u16, h: i32) -> RECT {
        let a = app();
        let t = a.theme;
        let r = rect(self.x, self.y, self.w, s(h));
        self.c.round(r, s(6), t.card);
        if a.settings.hover == id && id != 0 {
            self.c.round(r, s(6), t.hover);
        }
        let icons = a.fonts.get(Face::Icons, s(16));
        let f = a.fonts.get(Face::Ui, s(14));
        let small = a.fonts.get(Face::Ui, s(12));
        self.c.text(&menu::glyph_str(glyph), rect(r.left + s(16), r.top, s(20), s(h)), icons, t.text, LEFT);
        let tx = r.left + s(48);
        if desc.is_empty() {
            self.c.text(title, rect(tx, r.top, self.w - s(190), s(h)), f, t.text, LEFT);
        } else {
            self.c.text(title, rect(tx, r.top + s(15), self.w - s(190), s(20)), f, t.text, LEFT);
            self.c.text(desc, rect(tx, r.top + s(34), self.w - s(190), s(17)), small, t.dim, LEFT);
        }
        if id != 0 {
            app().settings.hits.push((r, id));
        }
        self.y += s(h) + s(3);
        r
    }

    fn chevron(&mut self, r: RECT, up: bool) {
        let a = app();
        let f = a.fonts.get(Face::Icons, s(12));
        self.c.text(&menu::glyph_str(if up { 0xE70E } else { 0xE70D }), rect(r.right - s(40), r.top, s(24), r.bottom - r.top), f, a.theme.text, CENTER);
    }

    fn toggle(&mut self, r: RECT, on: bool) {
        let a = app();
        let t = a.theme;
        let mid = (r.top + r.bottom) / 2;
        let sw = rect(r.right - s(84), mid - s(10), s(40), s(20));
        if on {
            self.c.round(sw, s(10), t.accent);
            self.c.round(rect(sw.right - s(17), mid - s(7), s(14), s(14)), s(7), t.on_accent);
        } else {
            self.c.outline(sw, s(10), t.dim);
            self.c.round(rect(sw.left + s(4), mid - s(6), s(12), s(12)), s(6), t.dim);
        }
        let f = a.fonts.get(Face::Ui, s(14));
        self.c.text(if on { "On" } else { "Off" }, rect(r.right - s(34), r.top, s(30), r.bottom - r.top), f, t.text, LEFT);
    }

    fn combo(&mut self, right: i32, mid: i32, w: i32, label: &str, id: u16) {
        let a = app();
        let t = a.theme;
        let r = rect(right - w, mid - s(16), w, s(32));
        self.c.round(r, s(4), t.control);
        if a.settings.hover == id {
            self.c.round(r, s(4), t.hover);
        }
        let f = a.fonts.get(Face::Ui, s(14));
        let icons = a.fonts.get(Face::Icons, s(10));
        self.c.text(label, rect(r.left + s(12), r.top, w - s(42), s(32)), f, t.text, LEFT);
        self.c.text(&menu::glyph_str(0xE70D), rect(r.right - s(28), r.top, s(16), s(32)), icons, t.dim, CENTER);
        a.settings.hits.push((r, id));
    }

    /// The area under an expanded card, with `rows` rows of `row_h`.
    fn drawer(&mut self, height: i32) -> RECT {
        let r = rect(self.x, self.y - s(2), self.w, s(height));
        self.c.round(r, s(6), app().theme.card);
        self.y += s(height) + s(1);
        r
    }

    fn radios(&mut self, options: &[&str], selected: usize, base: u16) {
        let a = app();
        let t = a.theme;
        let d = self.drawer(16 + 40 * options.len() as i32);
        let f = a.fonts.get(Face::Ui, s(14));
        for (i, label) in options.iter().enumerate() {
            let y = d.top + s(8) + i as i32 * s(40);
            let dot = rect(d.left + s(48), y + s(10), s(20), s(20));
            if i == selected {
                self.c.round(dot, s(10), t.accent);
                self.c.round(rect(dot.left + s(5), dot.top + s(5), s(10), s(10)), s(5), t.on_accent);
            } else {
                self.c.outline(dot, s(10), t.dim);
            }
            self.c.text(label, rect(dot.right + s(10), y, self.w - s(120), s(40)), f, t.text, LEFT);
            a.settings.hits.push((rect(dot.left, y, s(260), s(40)), base + i as u16));
        }
    }
}

pub fn paint(c: &mut Canvas, area: RECT) {
    let a = app();
    let t = a.theme;
    a.settings.hits.clear();
    c.fill(area, t.page);
    let width = area.right;
    let about = width >= s(900);
    let col_w = if about { (width - s(380)).min(s(1000)) } else { width - s(106) };
    let top = s(46);
    let scroll = a.settings.scroll;
    c.set_clip(Some(RECT { left: 0, top, right: width, bottom: area.bottom }));

    let title = a.fonts.get(Face::Semibold, s(40));
    c.text("Settings", rect(s(54), s(70) - scroll, s(300), s(56)), title, t.text, LEFT);

    let (theme_open, font_open, start_open) =
        (a.settings.expanded & 1 != 0, a.settings.expanded & 2 != 0, a.settings.expanded & 4 != 0);
    let mut p = Painter { c, x: s(53), w: col_w, y: s(134) - scroll };

    p.section("Appearance");
    let r = p.card(0xE790, "App theme", "Select which app theme to display", EXPAND_THEME, 66);
    p.chevron(r, theme_open);
    if theme_open {
        p.radios(&["Light", "Dark", "Use system setting"], a.cfg.theme as usize, THEME);
    }

    p.section("Text Formatting");
    let r = p.card(0xE8D2, "Font", "", EXPAND_FONT, 64);
    p.chevron(r, font_open);
    if font_open {
        let d = p.drawer(200);
        let f = a.fonts.get(Face::Ui, s(14));
        let style = STYLES
            .iter()
            .find(|v| v.1 == a.cfg.font_weight && v.2 == a.cfg.italic)
            .map_or("Regular", |v| v.0);
        let size = alloc::format!("{}", a.cfg.font_size);
        for (i, (label, value, id)) in
            [("Family", a.cfg.font.as_str(), FAMILY), ("Style", style, STYLE), ("Size", size.as_str(), SIZE)].into_iter().enumerate()
        {
            let mid = d.top + s(28) + i as i32 * s(42);
            p.c.text(label, rect(d.left + s(48), mid - s(16), s(100), s(32)), f, t.text, LEFT);
            p.combo(d.right - s(16), mid, s(200).min(col_w - s(160)), value, id);
        }
        let sample = crate::gfx::make_font(&a.cfg.font, -(s(a.cfg.font_size as i32) * 4 / 3), a.cfg.font_weight as i32, a.cfg.italic, ANTIALIASED_QUALITY);
        p.c.text("The sound of ocean waves calms my soul.", rect(d.left + s(48), d.top + s(146), col_w - s(64), s(48)), sample, t.text, LEFT);
        unsafe { DeleteObject(sample) };
    }
    let r = p.card(0xE751, "Word wrap", "Fit text within window by default", WORD_WRAP, 66);
    p.toggle(r, a.cfg.word_wrap);
    let r = p.card(0xE8D3, "Formatting", "", FORMATTING, 64);
    p.toggle(r, a.cfg.formatting);

    p.section("Opening Notepad");
    let r = p.card(0xE8A7, "Opening files", "Choose where your files are opened", 0, 66);
    let label = if a.cfg.new_window { "Open in a new window" } else { "Open in a new tab" };
    p.combo(r.right - s(12), (r.top + r.bottom) / 2, s(200).min(col_w - s(160)), label, OPEN_FILES);
    let r = p.card(0xE7C4, "When Notepad starts", "", EXPAND_START, 64);
    p.chevron(r, start_open);
    if start_open {
        p.radios(
            &["Continue previous session", "Start new session and discard unsaved changes"],
            if a.cfg.restore_session { 0 } else { 1 },
            START,
        );
    }
    let r = p.card(0xE823, "Recent Files", "", RECENT, 64);
    p.toggle(r, a.cfg.keep_recent);

    p.section("Spelling");
    let r = p.card(0xF87B, "Spell check", "", SPELL, 64);
    p.toggle(r, a.cfg.spell_check);

    let bottom = p.y + s(24);
    a.settings.content = bottom + scroll;

    if about {
        let x = s(53) + col_w + s(58);
        let bold = a.fonts.get(Face::Semibold, s(14));
        let f = a.fonts.get(Face::Ui, s(14));
        let mut y = s(142) - scroll;
        c.text("About this app", rect(x, y, s(280), s(20)), bold, t.text, LEFT);
        y += s(28);
        for line in [concat!("Notepad Lite ", env!("CARGO_PKG_VERSION")), "A small native clone of Windows Notepad.", "Not affiliated with Microsoft."] {
            c.text(line, rect(x, y, width - x - s(8), s(18)), f, t.text, LEFT);
            y += s(18);
        }
        y += s(20);
        let b = rect(x, y, s(120), s(32));
        c.round(b, s(4), t.control);
        if a.settings.hover == SOURCE {
            c.round(b, s(4), t.hover);
        }
        c.text("Help", b, f, t.text, CENTER);
        a.settings.hits.push((b, SOURCE));
    }

    // Header stays put while the page scrolls.
    c.set_clip(None);
    let back = rect(s(6), s(6), s(40), s(32));
    if a.settings.hover == BACK {
        c.round(back, s(4), t.hover);
    }
    let icons = a.fonts.get(Face::Icons, s(14));
    let small = a.fonts.get(Face::Ui, s(12));
    c.text(&menu::glyph_str(0xE72B), back, icons, t.text, CENTER);
    c.icon(s(56), s(14), s(16), a.icon);
    c.text("Notepad", rect(s(86), s(6), s(120), s(32)), small, t.text, LEFT);
    a.settings.hits.push((back, BACK));
}

/// Screen position just below a hit rectangle, for dropdowns.
fn below(id: u16) -> (i32, i32, i32) {
    let a = app();
    let r = a.settings.hits.iter().find(|h| h.1 == id).map_or(rect(0, 0, 0, 0), |h| h.0);
    let mut p = POINT { x: r.left, y: r.bottom + s(2) };
    unsafe { ClientToScreen(a.hwnd, &mut p) };
    (p.x, p.y, r.right - r.left)
}

fn dropdown(id: u16, options: Vec<String>, current: &str) -> Option<usize> {
    let items = options
        .iter()
        .enumerate()
        .map(|(i, o)| menu::item(i as u16 + 1, o, "").flag(menu::CHECKED, o == current))
        .collect();
    let (x, y, w) = below(id);
    let n = menu::show(items, x, y, y - s(36), w, &[]);
    (n > 0).then(|| n as usize - 1)
}

unsafe extern "system" fn add_family(lf: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, list: LPARAM) -> i32 {
    let name = from_wide(&(*lf).lfFaceName);
    if !name.starts_with('@') {
        let list = &mut *(list as *mut Vec<String>);
        list.push(name);
    }
    1
}

fn families() -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    unsafe {
        let dc = GetDC(app().hwnd);
        let mut lf: LOGFONTW = core::mem::zeroed();
        lf.lfCharSet = DEFAULT_CHARSET;
        EnumFontFamiliesExW(dc, &lf, Some(add_family), &mut list as *mut _ as LPARAM, 0);
        ReleaseDC(app().hwnd, dc);
    }
    list.sort_unstable();
    list.dedup();
    list
}

pub fn click(x: i32, y: i32) {
    let a = app();
    let Some(id) = a.settings.hits.iter().rev().find(|h| contains(&h.0, x, y)).map(|h| h.1) else { return };
    match id {
        BACK => {
            crate::show_settings(false);
            return;
        }
        EXPAND_THEME => a.settings.expanded ^= 1,
        EXPAND_FONT => a.settings.expanded ^= 2,
        EXPAND_START => a.settings.expanded ^= 4,
        WORD_WRAP => a.cfg.word_wrap = !a.cfg.word_wrap,
        FORMATTING => {
            a.cfg.formatting = !a.cfg.formatting;
            if !a.cfg.formatting {
                for tab in &mut a.tabs {
                    tab.formatted = false;
                }
            }
        }
        RECENT => {
            a.cfg.keep_recent = !a.cfg.keep_recent;
            if !a.cfg.keep_recent {
                a.cfg.recent.clear();
            }
        }
        SPELL => {
            a.cfg.spell_check = !a.cfg.spell_check;
            // Spell checking is fixed at creation, so rebuild the editors.
            for tab in &mut a.tabs {
                if !tab.edit.is_null() {
                    tab.pending = tab.text();
                    tab.caret = crate::doc::selection(tab.edit).0;
                    unsafe { DestroyWindow(tab.edit) };
                    tab.edit = core::ptr::null_mut();
                }
            }
        }
        OPEN_FILES => {
            let opts = alloc::vec!["Open in a new tab".into(), "Open in a new window".into()];
            let cur = if a.cfg.new_window { "Open in a new window" } else { "Open in a new tab" };
            if let Some(n) = dropdown(OPEN_FILES, opts, cur) {
                a.cfg.new_window = n == 1;
            }
        }
        FAMILY => {
            let list = families();
            let current = a.cfg.font.clone();
            if let Some(n) = dropdown(FAMILY, list.clone(), &current) {
                a.cfg.font = list[n].clone();
            }
        }
        STYLE => {
            let opts = STYLES.iter().map(|v| v.0.into()).collect();
            if let Some(n) = dropdown(STYLE, opts, "") {
                a.cfg.font_weight = STYLES[n].1;
                a.cfg.italic = STYLES[n].2;
            }
        }
        SIZE => {
            let sizes = [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72];
            let opts = sizes.iter().map(|v| alloc::format!("{v}")).collect();
            let current = alloc::format!("{}", a.cfg.font_size);
            if let Some(n) = dropdown(SIZE, opts, &current) {
                a.cfg.font_size = sizes[n];
            }
        }
        SOURCE => crate::shell::open_url("https://www.bing.com/search?q=get+help+with+notepad+in+windows"),
        _ if (THEME..THEME + 3).contains(&id) => {
            a.cfg.theme = (id - THEME) as u32;
            crate::apply_theme();
        }
        _ if (START..START + 2).contains(&id) => a.cfg.restore_session = id == START,
        _ => {}
    }
    a.cfg.save();
    crate::repaint();
}
