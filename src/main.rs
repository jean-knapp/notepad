//! Notepad Lite: a small native clone of Windows Notepad on raw Win32.

#![no_std]
#![no_main]
#![allow(static_mut_refs, clippy::missing_safety_doc)]

extern crate alloc;

#[macro_use]
mod sys;
mod update;
mod chrome;
mod config;
mod dialog;
mod doc;
mod find;
mod gfx;
mod markdown;
mod menu;
mod rt;
mod settings;
mod shell;

use alloc::{boxed::Box, string::String, vec::Vec};
use chrome::Hit;
use config::Config;
use core::ptr;
use doc::{Tab, ENCODINGS};
use gfx::{colorref, Canvas, Fonts, Theme};
use menu::{item, sep, Item};
use sys::*;
use windows_sys::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
use windows_sys::Win32::System::Threading::{CreateMutexW, ExitProcess, GetStartupInfoW, STARTUPINFOW};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::*;

pub struct App {
    pub hwnd: HWND,
    pub dpi: i32,
    pub theme: Theme,
    pub fonts: Fonts,
    pub cfg: Config,
    pub tabs: Vec<Tab>,
    pub current: usize,
    pub zoom: u32,
    pub find: find::Find,
    pub settings: settings::Page,
    pub hover: Hit,
    pub pressed: Hit,
    pub open_menu: Option<usize>,
    pub active: bool,
    pub icon: HICON,
    /// Only the first window saves and restores the session.
    pub primary: bool,
    session_dirty: bool,
    checking_files: bool,
}

static mut APP: *mut App = ptr::null_mut();

pub fn app() -> &'static mut App {
    // Set once before any window exists; the program is single threaded.
    unsafe { &mut *APP }
}

/// Scales a 96-DPI measurement.
pub fn s(v: i32) -> i32 {
    v * app().dpi / 96
}

impl App {
    pub fn edit(&mut self) -> HWND {
        let i = self.current;
        self.tabs[i].realize();
        self.tabs[i].edit
    }

    pub fn base_format(&self) -> CharFormat {
        let mut cf: CharFormat = unsafe { core::mem::zeroed() };
        cf.size = core::mem::size_of::<CharFormat>() as u32;
        cf.mask = CFM_FACE | CFM_SIZE | CFM_COLOR | CFM_CHARSET | CFM_BOLD | CFM_ITALIC | CFM_UNDERLINE | CFM_STRIKEOUT | CFM_HIDDEN;
        cf.effects = (self.cfg.font_weight >= 600) as u32 | (self.cfg.italic as u32) << 1;
        cf.height = self.cfg.font_size as i32 * 20;
        cf.color = colorref(self.theme.text);
        cf.charset = DEFAULT_CHARSET;
        for (i, c) in self.cfg.font.encode_utf16().take(31).enumerate() {
            cf.face[i] = c;
        }
        cf
    }
}

// Command identifiers. 300.. belong to markdown.rs.
const NEW_TAB: u16 = 100;
const NEW_WINDOW: u16 = 101;
const NEW_MARKDOWN: u16 = 102;
const OPEN: u16 = 103;
const SAVE: u16 = 104;
const SAVE_AS: u16 = 105;
const SAVE_ALL: u16 = 106;
const PAGE_SETUP: u16 = 107;
const PRINT: u16 = 108;
const CLOSE_TAB: u16 = 109;
const CLOSE_WINDOW: u16 = 110;
const EXIT: u16 = 111;
const UNDO: u16 = 120;
const REDO: u16 = 121;
const CUT: u16 = 122;
const COPY: u16 = 123;
const PASTE: u16 = 124;
const DELETE: u16 = 125;
const SEARCH_BING: u16 = 126;
const DEFINE_BING: u16 = 127;
const FIND: u16 = 128;
const FIND_NEXT: u16 = 129;
const FIND_PREV: u16 = 130;
const REPLACE: u16 = 131;
const GO_TO: u16 = 132;
const SELECT_ALL: u16 = 133;
const TIME_DATE: u16 = 134;
const FONT: u16 = 135;
const ZOOM_IN: u16 = 140;
const ZOOM_OUT: u16 = 141;
const ZOOM_RESET: u16 = 142;
const STATUS_BAR: u16 = 143;
const WORD_WRAP: u16 = 144;
const VIEW_FORMATTED: u16 = 145;
const VIEW_SYNTAX: u16 = 146;
const CLOSE_OTHERS: u16 = 150;
const CLOSE_RIGHT: u16 = 151;
const RTL: u16 = 152;
const SPELL_TOGGLE: u16 = 153;
const CLEAR_RECENT: u16 = 160;
const RECENT: u16 = 1000;
const SUGGESTION: u16 = 1100;
const UNICODE: u16 = 1200;

const TIMER_SESSION: usize = 1;
const TIMER_STYLE: usize = 2;

// ---- Layout and painting ------------------------------------------------------

pub fn editor_top() -> i32 {
    s(chrome::TITLE_H + chrome::MENU_H)
}

fn status_height() -> i32 {
    if app().cfg.status_bar {
        s(chrome::STATUS_H)
    } else {
        0
    }
}

pub fn focus_editor() {
    let a = app();
    if !a.settings.open && a.current < a.tabs.len() {
        unsafe { SetFocus(a.edit()) };
    }
}

pub fn repaint() {
    unsafe { InvalidateRect(app().hwnd, ptr::null(), 0) };
}

fn repaint_status() {
    let a = app();
    if a.cfg.status_bar && !a.settings.open {
        let mut r = client_rect(a.hwnd);
        r.top = r.bottom - status_height();
        unsafe { InvalidateRect(a.hwnd, &r, 0) };
    }
}

fn repaint_top() {
    let a = app();
    if !a.settings.open {
        let mut r = client_rect(a.hwnd);
        r.bottom = editor_top();
        unsafe { InvalidateRect(a.hwnd, &r, 0) };
    }
}

/// Positions the visible editor and tells DWM which areas show Mica.
fn layout() {
    let a = app();
    if a.tabs.is_empty() {
        return;
    }
    let area = client_rect(a.hwnd);
    let current = a.current;
    for (i, t) in a.tabs.iter().enumerate() {
        if !t.edit.is_null() && (i != current || a.settings.open) {
            unsafe { ShowWindow(t.edit, SW_HIDE) };
        }
    }
    let margins = if a.settings.open {
        MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 }
    } else {
        MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: editor_top(), cyBottomHeight: status_height() }
    };
    unsafe { DwmExtendFrameIntoClientArea(a.hwnd, &margins) };
    if !a.settings.open {
        let h = a.edit();
        let height = (area.bottom - editor_top() - status_height()).max(0);
        unsafe { SetWindowPos(h, HWND_BOTTOM, 0, editor_top(), area.right, height, SWP_SHOWWINDOW) };
        find::layout();
    }
    repaint();
}

fn paint() {
    let a = app();
    unsafe {
        let mut ps: PAINTSTRUCT = core::mem::zeroed();
        let hdc = BeginPaint(a.hwnd, &mut ps);
        let area = client_rect(a.hwnd);
        let dirty = ps.rcPaint;
        if a.settings.open {
            let mut c = Canvas::new(area);
            settings::paint(&mut c, area);
            let mut top = Canvas::new(rect(area.right - s(138), 0, s(138), s(32)));
            // Reuse the settings pixels under the caption buttons.
            top.fill(rect(area.right - s(138), 0, s(138), s(32)), a.theme.page);
            c.present(hdc);
            chrome::paint_caption(&mut top, area.right);
            top.present(hdc);
        } else if !a.tabs.is_empty() {
            if dirty.top < editor_top() {
                let mut c = Canvas::new(rect(0, 0, area.right, editor_top()));
                chrome::paint_top(&mut c, area.right);
                c.present(hdc);
            }
            if a.cfg.status_bar && dirty.bottom > area.bottom - status_height() {
                let mut c = Canvas::new(rect(0, area.bottom - status_height(), area.right, status_height()));
                chrome::paint_status(&mut c, area);
                c.present(hdc);
            }
        }
        EndPaint(a.hwnd, &ps);
    }
}

pub fn apply_theme() {
    let a = app();
    let dark = match a.cfg.theme {
        0 => false,
        1 => true,
        _ => reg_dword(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme") == Some(0),
    };
    unsafe {
        let value = dark as i32;
        DwmSetWindowAttribute(a.hwnd, 20, &value as *const _ as _, 4);
        let backdrop = 2i32; // Mica
        let mica = DwmSetWindowAttribute(a.hwnd, 38, &backdrop as *const _ as _, 4) >= 0;
        a.theme = Theme::new(dark, mica);
        if mica {
            // Without this DWM paints its own caption fill over the top of the backdrop.
            let none = 0xFFFF_FFFEu32; // DWMWA_COLOR_NONE
            DwmSetWindowAttribute(a.hwnd, 35, &none as *const _ as _, 4);
        }
        // uxtheme ordinal 135 (SetPreferredAppMode) darkens scroll bars and system menus.
        if let Some(f) = proc_address("uxtheme.dll", 135 as *const u8) {
            let f: unsafe extern "system" fn(i32) -> i32 = core::mem::transmute(f);
            f(if dark { 2 } else { 3 });
        }
    }
    for t in &mut a.tabs {
        t.apply_view();
    }
    find::retheme();
    repaint();
}

pub fn show_settings(open: bool) {
    let a = app();
    if open {
        find::close();
    }
    a.settings.open = open;
    a.settings.scroll = 0;
    a.hover = Hit::None;
    if open {
        unsafe { SetFocus(a.hwnd) };
    } else {
        for t in &mut a.tabs {
            if !a.cfg.formatting {
                t.formatted = false;
            }
            t.apply_view();
        }
    }
    layout();
    update_title();
    if !open {
        focus_editor();
    }
}

fn update_title() {
    let a = app();
    let t = &a.tabs[a.current];
    let title = [if t.modified { "*" } else { "" }, &t.title(), " - Notepad"].concat();
    unsafe { SetWindowTextW(a.hwnd, wide(&title).as_ptr()) };
}

// ---- Tabs and files ------------------------------------------------------------

fn session_changed() {
    let a = app();
    if a.primary && a.cfg.restore_session && !a.session_dirty {
        a.session_dirty = true;
        unsafe { SetTimer(a.hwnd, TIMER_SESSION, 3000, None) };
    }
}

fn activate(i: usize) {
    let a = app();
    a.current = i.min(a.tabs.len() - 1);
    layout();
    update_title();
    focus_editor();
    check_external_change();
    session_changed();
}

fn add_tab(t: Tab) {
    let a = app();
    a.tabs.push(t);
    activate(a.tabs.len() - 1);
}

fn new_tab(markdown: bool) {
    let mut t = Tab::new();
    t.markdown = markdown;
    t.formatted = markdown && app().cfg.formatting;
    add_tab(t);
}

fn error_for(path: &str, what: &str) {
    dialog::message("Notepad", &[what, "\n", path].concat());
}

/// Opens a file in a tab; offers to create it if it does not exist.
fn open_path(path: &str) {
    let a = app();
    if let Some(i) = a.tabs.iter().position(|t| t.path.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(path))) {
        activate(i);
        return;
    }
    let mut t = Tab::new();
    match read_file(path) {
        Some(bytes) => {
            let (mut text, enc, eol) = doc::decode(&bytes);
            // Files starting with ".LOG" get a timestamp appended on every open.
            let log = text.starts_with(&[46, 76, 79, 71]) && text.get(4).is_none_or(|&c| c == 13);
            if log {
                text.push(13);
                text.extend(now().encode_utf16());
                text.push(13);
                t.modified = true;
                t.caret = text.len() as i32;
            }
            t.pending = text;
            t.encoding = enc;
            t.eol = eol;
        }
        None if file_time(path) == 0 => {
            if !dialog::confirm("Notepad", &["Cannot find the ", path, " file.\nDo you want to create a new file?"].concat(), "Yes", "No") {
                return;
            }
            if !write_file(path, &[]) {
                error_for(path, "You do not have permission to open this file.");
                return;
            }
        }
        None => {
            error_for(path, "Cannot open the file. It may be too large, locked, or you may not have permission.");
            return;
        }
    }
    t.path = Some(path.into());
    t.markdown = doc::is_markdown_path(path);
    t.formatted = t.markdown && a.cfg.formatting;
    t.mtime = file_time(path);
    a.cfg.add_recent(path);
    a.cfg.save();
    // A pristine empty tab is replaced rather than kept around.
    if a.tabs.len() == 1 && a.tabs[0].is_blank() {
        a.tabs.clear();
    }
    add_tab(t);
}

fn save(i: usize, ask_name: bool) -> bool {
    let a = app();
    let (path, encoding) = match (&a.tabs[i].path, ask_name) {
        (Some(p), false) => (p.clone(), a.tabs[i].encoding),
        _ => {
            let t = &a.tabs[i];
            let name = match &t.path {
                Some(p) => doc::file_name(p).into(),
                None => {
                    let mut n = t.title();
                    n.retain(|c| !"\\/:*?\"<>|".contains(c));
                    n + if t.markdown { ".md" } else { ".txt" }
                }
            };
            let Some(choice) = shell::save_dialog(&name, t.encoding, t.markdown) else { return false };
            choice
        }
    };
    let t = &a.tabs[i];
    let (bytes, lossy) = doc::encode(&t.text(), encoding, t.eol);
    if lossy
        && !dialog::confirm(
            "Notepad",
            "This file contains characters in Unicode format which will be lost if you save this file as an ANSI encoded text file.",
            "Continue",
            "Cancel",
        )
    {
        return false;
    }
    if !write_file(&path, &bytes) {
        error_for(&path, "Could not save the file. Check that you have permission to write to it.");
        return false;
    }
    let t = &mut a.tabs[i];
    t.mtime = file_time(&path);
    t.encoding = encoding;
    t.modified = false;
    let markdown = doc::is_markdown_path(&path);
    if markdown != t.markdown {
        t.markdown = markdown;
        t.formatted = markdown && a.cfg.formatting;
        t.apply_view();
    }
    t.path = Some(path.clone());
    a.cfg.add_recent(&path);
    a.cfg.save();
    update_title();
    repaint();
    session_changed();
    true
}

/// Asks what to do with unsaved changes. False means "cancel".
fn confirm_discard(i: usize) -> bool {
    if !app().tabs[i].modified {
        return true;
    }
    activate(i);
    let t = &app().tabs[i];
    let name = t.path.clone().unwrap_or_else(|| t.title());
    match dialog::show("Notepad", &["Do you want to save changes to ", &name, "?"].concat(), None, &["Save", "Don't save", "Cancel"]).0 {
        0 => save(i, false),
        1 => true,
        _ => false,
    }
}

fn close_tab(i: usize) -> bool {
    let a = app();
    if i >= a.tabs.len() || !confirm_discard(i) {
        return false;
    }
    if a.tabs.len() == 1 {
        a.tabs[0] = Tab::new();
        a.current = 0;
        quit();
        return true;
    }
    let closed = a.tabs.remove(i);
    let next = if a.current > i { a.current - 1 } else { a.current };
    a.current = next.min(a.tabs.len() - 1);
    // Destroying the editor moves focus and re-enters us, so the index must
    // already be valid when `closed` is dropped.
    drop(closed);
    activate(a.current);
    true
}

fn save_placement() {
    let a = app();
    unsafe {
        let mut p: WINDOWPLACEMENT = core::mem::zeroed();
        p.length = core::mem::size_of::<WINDOWPLACEMENT>() as u32;
        GetWindowPlacement(a.hwnd, &mut p);
        let r = p.rcNormalPosition;
        a.cfg.window = [r.left, r.top, r.right - r.left, r.bottom - r.top];
        a.cfg.maximized = IsZoomed(a.hwnd) != 0;
    }
}

/// Closes the window, keeping or confirming unsaved work as configured.
fn quit() {
    let a = app();
    if a.primary && a.cfg.restore_session {
        if !config::save_session(&mut a.tabs, a.current) {
            dialog::message("Notepad", "Your session could not be saved. Save your files before closing.");
            return;
        }
    } else {
        for i in 0..a.tabs.len() {
            if !confirm_discard(i) {
                return;
            }
        }
        if a.primary {
            config::clear_session();
        }
    }
    save_placement();
    a.cfg.save();
    unsafe { DestroyWindow(a.hwnd) };
}

/// Reloads a file that another program changed, asking first if we have edits.
fn check_external_change() {
    let a = app();
    if a.checking_files || a.tabs.is_empty() || dialog::active() {
        return;
    }
    let i = a.current;
    let Some(path) = a.tabs[i].path.clone() else { return };
    let time = file_time(&path);
    if time == 0 || time == a.tabs[i].mtime {
        return;
    }
    a.checking_files = true;
    a.tabs[i].mtime = time;
    let keep = a.tabs[i].modified
        && dialog::confirm(
            "Keep unsaved changes?",
            &[doc::file_name(&path), " has unsaved changes in Notepad. There also are changes to this file from another app."].concat(),
            "Keep changes",
            "Reopen file",
        );
    if !keep {
        if let Some(bytes) = read_file(&path) {
            let (text, enc, eol) = doc::decode(&bytes);
            let t = &mut a.tabs[i];
            t.encoding = enc;
            t.eol = eol;
            t.modified = false;
            if t.edit.is_null() {
                t.pending = text;
            } else {
                let at = doc::selection(t.edit);
                doc::set_text(t.edit, &text);
                t.apply_view();
                doc::select(t.edit, at.0, at.1);
            }
            update_title();
            repaint();
        }
    }
    a.checking_files = false;
}

/// The short time and date, as inserted by F5.
fn now() -> String {
    use windows_sys::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx};
    let mut time = [0u16; 64];
    let mut date = [0u16; 64];
    unsafe {
        // TIME_NOSECONDS, DATE_SHORTDATE
        GetTimeFormatEx(ptr::null(), 2, ptr::null(), ptr::null(), time.as_mut_ptr(), 64);
        GetDateFormatEx(ptr::null(), 1, ptr::null(), ptr::null(), date.as_mut_ptr(), 64, ptr::null());
    }
    [&from_wide(&time), " ", &from_wide(&date)].concat()
}

// ---- Menus ----------------------------------------------------------------------

fn file_menu() -> Vec<Item> {
    let a = app();
    let mut recent: Vec<Item> =
        a.cfg.recent.iter().enumerate().map(|(i, p)| item(RECENT + i as u16, doc::file_name(p), "")).collect();
    if recent.is_empty() {
        recent.push(item(0, "No recent files", "").flag(menu::DISABLED, true));
    } else {
        recent.push(sep());
        recent.push(item(CLEAR_RECENT, "Clear list", ""));
    }
    let mut v = alloc::vec![
        item(NEW_TAB, "New tab", "Ctrl+N"),
        item(NEW_WINDOW, "New window", "Ctrl+Shift+N"),
        item(NEW_MARKDOWN, "New Markdown tab", ""),
        item(OPEN, "Open", "Ctrl+O"),
    ];
    if a.cfg.keep_recent {
        v.push(item(0, "Recent", "").with_sub(recent));
    }
    v.extend([
        item(SAVE, "Save", "Ctrl+S"),
        item(SAVE_AS, "Save as", "Ctrl+Shift+S"),
        item(SAVE_ALL, "Save all", "Ctrl+Alt+S"),
        sep(),
        item(PAGE_SETUP, "Page setup", ""),
        item(PRINT, "Print", "Ctrl+P"),
        sep(),
        item(CLOSE_TAB, "Close tab", "Ctrl+W"),
        item(CLOSE_WINDOW, "Close window", "Ctrl+Shift+W"),
        item(EXIT, "Exit", ""),
    ]);
    v
}

fn edit_state() -> (bool, bool, bool) {
    let h = app().edit();
    let (a, b) = doc::selection(h);
    unsafe {
        let can_undo = send(h, EM_CANUNDO, 0, 0) != 0;
        // CF_UNICODETEXT
        let can_paste = windows_sys::Win32::System::DataExchange::IsClipboardFormatAvailable(13) != 0;
        (can_undo, a != b, can_paste)
    }
}

fn edit_menu() -> Vec<Item> {
    let (undo, selected, paste) = edit_state();
    let off = menu::DISABLED;
    alloc::vec![
        item(UNDO, "Undo", "Ctrl+Z").flag(off, !undo),
        sep(),
        item(CUT, "Cut", "Ctrl+X").flag(off, !selected),
        item(COPY, "Copy", "Ctrl+C").flag(off, !selected),
        item(PASTE, "Paste", "Ctrl+V").flag(off, !paste),
        item(DELETE, "Delete", "Del").flag(off, !selected),
        sep(),
        item(markdown::CLEAR, "Clear formatting", "").flag(off, !app().cfg.formatting),
        item(SEARCH_BING, "Search with Bing", "Ctrl+E").flag(off, !selected),
        sep(),
        item(DEFINE_BING, "Define with Bing", "").flag(off, !selected),
        sep(),
        item(FIND, "Find", "Ctrl+F"),
        item(FIND_NEXT, "Find next", "F3"),
        item(FIND_PREV, "Find previous", "Shift+F3"),
        item(REPLACE, "Replace", "Ctrl+H"),
        item(GO_TO, "Go to", "Ctrl+G"),
        sep(),
        item(SELECT_ALL, "Select all", "Ctrl+A"),
        item(TIME_DATE, "Time/Date", "F5"),
        sep(),
        item(FONT, "Font", ""),
    ]
}

fn zoom_menu() -> Vec<Item> {
    alloc::vec![
        item(ZOOM_IN, "Zoom in", "Ctrl+Plus"),
        item(ZOOM_OUT, "Zoom out", "Ctrl+Minus"),
        item(ZOOM_RESET, "Restore default zoom", "Ctrl+0"),
    ]
}

fn view_menu() -> Vec<Item> {
    let a = app();
    let t = &a.tabs[a.current];
    let modes = alloc::vec![
        item(VIEW_FORMATTED, "Formatted", "").flag(menu::CHECKED, t.formatted),
        item(VIEW_SYNTAX, "Syntax", "").flag(menu::CHECKED, !t.formatted),
    ];
    alloc::vec![
        item(0, "Zoom", "").with_sub(zoom_menu()),
        item(STATUS_BAR, "Status bar", "").flag(menu::CHECKED, a.cfg.status_bar),
        item(WORD_WRAP, "Word wrap", "").flag(menu::CHECKED, a.cfg.word_wrap),
        item(0, "Markdown", "").with_sub(modes).flag(menu::DISABLED, !t.markdown || !a.cfg.formatting),
    ]
}

/// Shows a menu under a client-space rectangle and runs the chosen command.
fn drop_menu(r: RECT, items: Vec<Item>, min_w: i32) {
    let a = app();
    let mut p = POINT { x: r.left, y: r.bottom };
    unsafe { ClientToScreen(a.hwnd, &mut p) };
    let id = menu::show(items, p.x, p.y, p.y - (r.bottom - r.top), min_w, &[]);
    command(id);
}

/// Runs the menu bar, moving between menus as the pointer or arrow keys do.
fn menu_bar(mut which: usize) {
    let a = app();
    if a.settings.open {
        return;
    }
    loop {
        a.open_menu = Some(which);
        repaint_top();
        unsafe { UpdateWindow(a.hwnd) };
        let rects = chrome::menu_rects();
        let screen: Vec<RECT> = rects
            .iter()
            .map(|r| {
                let mut p = POINT { x: r.left, y: r.top };
                unsafe { ClientToScreen(a.hwnd, &mut p) };
                rect(p.x, p.y, r.right - r.left, r.bottom - r.top)
            })
            .collect();
        let items = match which {
            0 => file_menu(),
            1 => edit_menu(),
            _ => view_menu(),
        };
        let at = screen[which];
        let id = menu::show(items, at.left, at.bottom + s(2), at.top, s(230), &screen);
        a.open_menu = None;
        a.hover = Hit::None;
        repaint_top();
        if id & menu::SWITCH != 0 {
            which = (id & 0xFF) as usize;
            continue;
        }
        command(id);
        break;
    }
}

fn tool(i: usize) {
    let a = app();
    let r = chrome::tool_rects(client_rect(a.hwnd).right)[i];
    match i {
        0 => {
            let names = ["Body", "Title", "Subtitle", "Heading", "Subheading", "Section", "Subsection"];
            let sizes = [14, 28, 24, 20, 18, 16, 14];
            let items = [1, 2, 3, 4, 5, 6, 0]
                .iter()
                .map(|&n: &usize| Item { size: sizes[n], ..item(markdown::HEADING + n as u16, names[n], "") })
                .collect();
            drop_menu(r, items, s(176));
        }
        1 => drop_menu(
            r,
            alloc::vec![
                item(markdown::BULLET, "Bulleted list", ""),
                item(markdown::NUMBERED, "Numbered list", ""),
                item(markdown::INDENT, "Increase indent", ""),
                item(markdown::OUTDENT, "Decrease indent", ""),
            ],
            s(178),
        ),
        6 => drop_menu(
            r,
            alloc::vec![Item { flags: menu::GRID, ..item(0, "Insert table", "") }, sep(), item(menu::GRID_BASE + 11, "Insert table", "")],
            s(198),
        ),
        _ => command([0, 0, markdown::BOLD, markdown::ITALIC, markdown::STRIKE, markdown::LINK, 0, markdown::CLEAR][i]),
    }
}

/// The word around a character position, if any.
fn word_at(h: HWND, at: i32) -> Option<(i32, i32, String)> {
    let from = (at - 40).max(0);
    let text = doc::get_range(h, from, at + 40);
    let is_word = |c: u16| char::from_u32(c as u32).is_some_and(|c| c.is_alphabetic() || c == '\'');
    let mid = (at - from) as usize;
    if mid >= text.len() || !is_word(text[mid]) {
        return None;
    }
    let start = text[..mid].iter().rposition(|&c| !is_word(c)).map_or(0, |i| i + 1);
    let end = text[mid..].iter().position(|&c| !is_word(c)).map_or(text.len(), |i| mid + i);
    Some((from + start as i32, from + end as i32, String::from_utf16_lossy(&text[start..end])))
}

const CONTROL_CHARS: [(&str, u16); 12] = [
    ("Left-to-right mark", 0x200E),
    ("Right-to-left mark", 0x200F),
    ("Zero-width joiner", 0x200D),
    ("Zero-width non-joiner", 0x200C),
    ("Start of left-to-right embedding", 0x202A),
    ("Start of right-to-left embedding", 0x202B),
    ("Start of left-to-right-override", 0x202D),
    ("Start of right-to-left-override", 0x202E),
    ("Pop directional formatting", 0x202C),
    ("Record seperator (Block separator)", 0x001E),
    ("Unit separator (Segment separator)", 0x001F),
    ("Activate symmetric swapping", 0x206B),
];

fn context_menu(h: HWND, x: i32, y: i32) {
    let a = app();
    let (mut x, mut y) = (x, y);
    let mut word = None;
    unsafe {
        if x == -1 && y == -1 {
            // Keyboard invocation: open at the caret.
            let mut p = POINT { x: 0, y: 0 };
            GetCaretPos(&mut p);
            ClientToScreen(h, &mut p);
            x = p.x;
            y = p.y + s(20);
        } else {
            let mut p = POINT { x, y };
            ScreenToClient(h, &mut p);
            let at = send(h, 0x00D7 /* EM_CHARFROMPOS */, 0, &p as *const _ as isize) as i32;
            let (from, to) = doc::selection(h);
            if from == to {
                doc::select(h, at, at);
                if a.cfg.spell_check {
                    word = word_at(h, at);
                }
            }
        }
    }
    let (undo, selected, paste) = edit_state();
    let off = menu::DISABLED;
    let button = |id, name, g, enabled: bool| item(id, name, "").glyph(g).flag(off, !enabled);
    let mut items = Vec::new();
    let mut suggestions = Vec::new();
    if let Some((_, _, w)) = &word {
        if let Some(list) = shell::spelling(w) {
            suggestions = list;
            for (i, v) in suggestions.iter().enumerate() {
                items.push(item(SUGGESTION + i as u16, v, ""));
            }
            if suggestions.is_empty() {
                items.push(item(0, "No suggestions", "").flag(off, true));
            }
            items.push(sep());
        }
    }
    items.push(Item {
        flags: menu::ICON_ROW,
        sub: alloc::vec![
            button(CUT, "Cut", 0xE8C6, selected),
            button(COPY, "Copy", 0xE8C8, selected),
            button(PASTE, "Paste", 0xE77F, paste),
            button(SELECT_ALL, "Select all", 0xE8B3, true),
            button(DELETE, "Delete", 0xE74D, selected),
        ],
        ..Default::default()
    });
    items.push(sep());
    items.push(item(UNDO, "Undo", "").glyph(0xE7A7).flag(off, !undo));
    if a.cfg.formatting {
        items.push(item(menu::GRID_BASE + 11, "Insert table", "").glyph(0xE80A));
    }
    items.push(sep());
    if selected {
        items.push(item(SEARCH_BING, "Search with Bing", "").glyph(0xE721));
    }
    items.push(item(DEFINE_BING, "Define with Bing", "").glyph(0xE82D).flag(off, !selected));
    items.push(sep());
    let spell = if a.cfg.spell_check { "Turn off spell check" } else { "Turn on spell check" };
    items.push(item(0, "Spelling", "").glyph(0xF87B).with_sub(alloc::vec![item(SPELL_TOGGLE, spell, "")]));
    items.push(sep());
    let inserts = CONTROL_CHARS.iter().enumerate().map(|(i, c)| item(UNICODE + i as u16, c.0, "")).collect();
    items.push(item(0, "Display and Unicode", "").glyph(0xE8C1).with_sub(alloc::vec![
        item(RTL, "Right-to-left reading order", ""),
        item(0, "Insert Unicode control characters", "").with_sub(inserts),
    ]));
    let id = menu::show(items, x, y, y, s(256), &[]);
    match (word, id) {
        (Some((from, to, _)), id) if (SUGGESTION..SUGGESTION + 5).contains(&id) => {
            doc::select(h, from, to);
            if let Some(v) = suggestions.get((id - SUGGESTION) as usize) {
                doc::replace_selection(h, v);
            }
        }
        _ => command(id),
    }
}

fn tab_menu(i: usize, x: i32, y: i32) {
    let n = app().tabs.len();
    let items = alloc::vec![
        item(NEW_TAB, "New tab", "Ctrl+N"),
        sep(),
        item(CLOSE_TAB, "Close tab", "Ctrl+W"),
        item(CLOSE_OTHERS, "Close other tabs", "").flag(menu::DISABLED, n < 2),
        item(CLOSE_RIGHT, "Close tabs to the right", "").flag(menu::DISABLED, i + 1 >= n),
    ];
    match menu::show(items, x, y, y, s(210), &[]) {
        CLOSE_TAB => {
            close_tab(i);
        }
        CLOSE_OTHERS => {
            let mut k = app().tabs.len();
            let mut keep = i;
            while k > 0 {
                k -= 1;
                if k != keep {
                    if !close_tab(k) {
                        break;
                    }
                    if k < keep {
                        keep -= 1;
                    }
                }
            }
        }
        CLOSE_RIGHT => {
            while app().tabs.len() > i + 1 {
                if !close_tab(app().tabs.len() - 1) {
                    break;
                }
            }
        }
        other => command(other),
    }
}

// ---- Commands --------------------------------------------------------------------

fn set_zoom(z: u32) {
    let a = app();
    a.zoom = z.clamp(10, 500);
    let h = a.edit();
    unsafe { send(h, EM_SETZOOM, a.zoom as usize, 100) };
    repaint_status();
}

fn switch_tab_view(formatted: bool) {
    let a = app();
    let i = a.current;
    if a.tabs[i].markdown && a.cfg.formatting {
        a.tabs[i].formatted = formatted;
        a.tabs[i].apply_view();
        repaint_status();
        session_changed();
    }
}

fn paste() {
    let h = app().edit();
    // Always paste as plain text (CF_UNICODETEXT).
    unsafe { send(h, EM_PASTESPECIAL, 13, 0) };
}

fn spawn_window(path: Option<&str>) {
    let mut exe = [0u16; 520];
    unsafe {
        windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW(ptr::null_mut(), exe.as_mut_ptr(), 520);
        let mut args = String::from("--new-window");
        if let Some(p) = path {
            args.push_str(" \"");
            args.push_str(p);
            args.push('"');
        }
        ShellExecuteW(ptr::null_mut(), ptr::null(), exe.as_ptr(), wide(&args).as_ptr(), ptr::null(), SW_SHOWNORMAL);
    }
}

fn open_from_user(path: &str) {
    if app().cfg.new_window && !(app().tabs.len() == 1 && app().tabs[0].is_blank()) {
        spawn_window(Some(path));
    } else {
        open_path(path);
    }
}

pub fn command(id: u16) {
    if id == 0 {
        return;
    }
    let a = app();
    // File commands work from the settings page too; editing ones need the editor.
    if a.settings.open {
        if !matches!(id, NEW_TAB | NEW_WINDOW | NEW_MARKDOWN | OPEN | CLOSE_WINDOW | EXIT) {
            return;
        }
        show_settings(false);
    }
    let i = a.current;
    let h = a.edit();
    unsafe {
        match id {
            NEW_TAB => new_tab(false),
            NEW_WINDOW => spawn_window(None),
            NEW_MARKDOWN => new_tab(true),
            OPEN => {
                for p in shell::open_dialog() {
                    open_from_user(&p);
                }
            }
            SAVE => {
                save(i, false);
            }
            SAVE_AS => {
                save(i, true);
            }
            SAVE_ALL => {
                for k in 0..a.tabs.len() {
                    if a.tabs[k].modified && !save(k, false) {
                        break;
                    }
                }
                activate(i);
            }
            PAGE_SETUP => shell::page_setup(),
            PRINT => {
                let t = &a.tabs[i];
                shell::print(&t.text(), &t.title(), false);
            }
            CLOSE_TAB => {
                close_tab(i);
            }
            CLOSE_WINDOW | EXIT => quit(),
            UNDO => {
                send(h, EM_UNDO, 0, 0);
            }
            REDO => {
                send(h, EM_REDO, 0, 0);
            }
            CUT => {
                send(h, WM_CUT, 0, 0);
            }
            COPY => {
                send(h, WM_COPY, 0, 0);
            }
            PASTE => paste(),
            DELETE => {
                send(h, WM_CLEAR, 0, 0);
            }
            SELECT_ALL => doc::select(h, 0, -1),
            SEARCH_BING | DEFINE_BING => {
                let (from, to) = doc::selection(h);
                if to > from {
                    let text = String::from_utf16_lossy(&doc::get_range(h, from, to.min(from + 500)));
                    shell::bing_search(&text, id == DEFINE_BING);
                }
            }
            FIND => find::open(false),
            REPLACE => find::open(true),
            FIND_NEXT => find::next(true),
            FIND_PREV => find::next(false),
            GO_TO => {
                let line = alloc::format!("{}", doc::position(h, doc::selection(h).0).0);
                if let Some(v) = dialog::prompt("Go to line", "Line number", &line, "Go to") {
                    let n: usize = v.trim().parse().unwrap_or(0);
                    if let Some(at) = doc::line_start(&doc::get_text(h), n) {
                        doc::select(h, at as i32, at as i32);
                        send(h, EM_SCROLLCARET, 0, 0);
                    } else {
                        dialog::message("Notepad - Go to line", "The line number is beyond the total number of lines");
                    }
                }
            }
            TIME_DATE => doc::replace_selection(h, &now()),
            FONT => {
                show_settings(true);
                a.settings.expand_font();
            }
            ZOOM_IN => set_zoom(a.zoom + 10),
            ZOOM_OUT => set_zoom(a.zoom.saturating_sub(10)),
            ZOOM_RESET => set_zoom(100),
            STATUS_BAR => {
                a.cfg.status_bar = !a.cfg.status_bar;
                a.cfg.save();
                layout();
            }
            WORD_WRAP => {
                a.cfg.word_wrap = !a.cfg.word_wrap;
                a.cfg.save();
                for t in &mut a.tabs {
                    t.apply_view();
                }
            }
            VIEW_FORMATTED => switch_tab_view(true),
            VIEW_SYNTAX => switch_tab_view(false),
            SPELL_TOGGLE => {
                a.cfg.spell_check = !a.cfg.spell_check;
                a.cfg.save();
                for t in &mut a.tabs {
                    if !t.edit.is_null() {
                        t.pending = t.text();
                        t.caret = doc::selection(t.edit).0;
                        DestroyWindow(t.edit);
                        t.edit = ptr::null_mut();
                    }
                }
                layout();
                focus_editor();
            }
            RTL => {
                let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
                SetWindowLongW(h, GWL_EXSTYLE, (style ^ (WS_EX_RTLREADING | WS_EX_RIGHT | WS_EX_LEFTSCROLLBAR)) as i32);
                SetWindowPos(h, ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
                InvalidateRect(h, ptr::null(), 1);
            }
            CLEAR_RECENT => {
                a.cfg.recent.clear();
                a.cfg.save();
            }
            _ if (RECENT..RECENT + 10).contains(&id) => {
                if let Some(p) = a.cfg.recent.get((id - RECENT) as usize).cloned() {
                    open_from_user(&p);
                }
            }
            _ if (UNICODE..UNICODE + CONTROL_CHARS.len() as u16).contains(&id) => {
                let c = CONTROL_CHARS[(id - UNICODE) as usize].1;
                doc::replace_selection(h, &String::from_utf16_lossy(&[c]));
            }
            _ if (markdown::BOLD..markdown::HEADING + 7).contains(&id) || id >= menu::GRID_BASE && id < menu::GRID_BASE + 50 => {
                if a.cfg.formatting {
                    // Using a formatting tool turns the document into Markdown.
                    if !a.tabs[i].markdown {
                        a.tabs[i].markdown = true;
                        a.tabs[i].formatted = true;
                    }
                    markdown::command(h, id);
                    a.tabs[i].apply_view();
                    focus_editor();
                    repaint_status();
                }
            }
            _ => {}
        }
    }
}

/// Keyboard shortcuts. Returns true when the key was consumed.
fn shortcut(msg: &MSG) -> bool {
    let a = app();
    let vk = msg.wParam as u16;
    let ctrl = key_down(VK_CONTROL);
    let shift = key_down(VK_SHIFT);
    let alt = key_down(VK_MENU);
    if msg.message == WM_SYSKEYDOWN {
        let which = match vk as u8 {
            b'F' => 0,
            b'E' => 1,
            b'V' => 2,
            _ if vk == VK_F10 && !shift => 0,
            _ => return false,
        };
        menu_bar(which);
        return true;
    }
    if msg.message != WM_KEYDOWN {
        return false;
    }
    if find::key(msg.hwnd, vk) {
        return true;
    }
    let in_editor = !a.settings.open && msg.hwnd == a.edit();
    if ctrl && alt {
        // Other Ctrl+Alt combinations are AltGr characters on many keyboards.
        if vk == b'S' as u16 {
            command(SAVE_ALL);
            return true;
        }
        return false;
    }
    let id = if ctrl {
        match vk {
            VK_TAB => {
                let n = a.tabs.len();
                activate((a.current + if shift { n - 1 } else { 1 }) % n);
                return true;
            }
            0x31..=0x39 => {
                let n = if vk == 0x39 { a.tabs.len() - 1 } else { (vk - 0x31) as usize };
                if n < a.tabs.len() {
                    activate(n);
                }
                return true;
            }
            VK_OEM_PLUS | VK_ADD => ZOOM_IN,
            VK_OEM_MINUS | VK_SUBTRACT => ZOOM_OUT,
            0x30 | VK_NUMPAD0 => ZOOM_RESET,
            VK_SPACE if in_editor => markdown::CLEAR,
            VK_INSERT => return false,
            _ => match (vk as u8, shift) {
                (b'N', false) | (b'T', false) => NEW_TAB,
                (b'N', true) => NEW_WINDOW,
                (b'O', false) => OPEN,
                (b'S', false) => SAVE,
                (b'S', true) => SAVE_AS,
                (b'P', false) => PRINT,
                (b'W', false) => CLOSE_TAB,
                (b'W', true) => CLOSE_WINDOW,
                (b'F', false) => FIND,
                (b'H', false) => REPLACE,
                (b'G', false) => GO_TO,
                (b'E', false) => SEARCH_BING,
                (b'V', _) if in_editor => PASTE,
                (b'Z', false) if in_editor => UNDO,
                (b'Y', false) if in_editor => REDO,
                (b'Z', true) if in_editor => REDO,
                (b'B', false) if in_editor => markdown::BOLD,
                (b'I', false) if in_editor => markdown::ITALIC,
                (b'X', true) if in_editor => markdown::STRIKE,
                (b'K', false) if in_editor => markdown::LINK,
                // Swallow RichEdit's built-in rich text shortcuts.
                (b'L' | b'R' | b'J' | b'U' | b'D', _) if in_editor => return true,
                (b'1'..=b'9', _) => return true,
                _ => return false,
            },
        }
    } else {
        match vk {
            VK_F3 => {
                if shift {
                    FIND_PREV
                } else {
                    FIND_NEXT
                }
            }
            VK_F5 => TIME_DATE,
            VK_INSERT if shift && in_editor => PASTE,
            VK_ESCAPE if a.settings.open => {
                show_settings(false);
                return true;
            }
            VK_ESCAPE if a.find.open => {
                find::close();
                return true;
            }
            _ => return false,
        }
    };
    command(id);
    true
}

/// Subclass of the editor controls.
pub unsafe extern "system" fn edit_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    match m {
        WM_CONTEXTMENU => {
            context_menu(h, (l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32);
            0
        }
        // RichEdit does not send WM_CONTEXTMENU by itself.
        WM_RBUTTONUP => {
            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            context_menu(h, p.x, p.y);
            0
        }
        WM_PASTE => {
            send(h, EM_PASTESPECIAL, 13, 0);
            0
        }
        WM_DROPFILES => {
            drop_files(w as HDROP);
            0
        }
        WM_MOUSEWHEEL if w & 0x0008 != 0 => {
            let up = (w >> 16) as i16 > 0;
            command(if up { ZOOM_IN } else { ZOOM_OUT });
            0
        }
        WM_SIZE => {
            let r = DefSubclassProc(h, m, w, l);
            doc::set_margins(h);
            r
        }
        WM_NCDESTROY => {
            RemoveWindowSubclass(h, Some(edit_proc), 1);
            DefSubclassProc(h, m, w, l)
        }
        _ => DefSubclassProc(h, m, w, l),
    }
}

unsafe fn drop_files(drop: HDROP) {
    let n = DragQueryFileW(drop, u32::MAX, ptr::null_mut(), 0);
    let mut paths = Vec::new();
    for i in 0..n {
        let mut buf = [0u16; 1024];
        let len = DragQueryFileW(drop, i, buf.as_mut_ptr(), 1024);
        paths.push(from_wide(&buf[..len as usize]));
    }
    DragFinish(drop);
    if app().settings.open {
        show_settings(false);
    }
    for p in paths {
        open_path(&p);
    }
}

/// The text of the editor `h` changed or its caret moved.
fn editor_event(h: HWND, changed: bool) {
    let a = app();
    let Some(i) = a.tabs.iter().position(|t| t.edit == h) else { return };
    if changed {
        let t = &mut a.tabs[i];
        let first = !t.modified;
        t.modified = true;
        if t.formatted {
            unsafe { SetTimer(a.hwnd, TIMER_STYLE, 250, None) };
        }
        if first || t.path.is_none() {
            update_title();
            repaint_top();
        }
        session_changed();
    }
    if i == a.current {
        repaint_status();
    }
}

fn click(hit: Hit) {
    let a = app();
    let area = client_rect(a.hwnd);
    unsafe {
        match hit {
            Hit::TabClose(i) => {
                close_tab(i);
            }
            Hit::NewTab => new_tab(false),
            Hit::Minimize => {
                ShowWindow(a.hwnd, SW_MINIMIZE);
            }
            Hit::Maximize => {
                ShowWindow(a.hwnd, if IsZoomed(a.hwnd) != 0 { SW_RESTORE } else { SW_MAXIMIZE });
            }
            Hit::Close => quit(),
            Hit::Settings => show_settings(true),
            Hit::Tool(i) => tool(i),
            Hit::Zoom => drop_menu(rect(area.right - s(380), area.bottom - s(32), s(68), s(32)), zoom_menu(), s(220)),
            Hit::Mode => switch_tab_view(!a.tabs[a.current].formatted),
            _ => {}
        }
    }
}

fn set_hover(h: Hit) {
    let a = app();
    if a.hover != h {
        a.hover = h;
        repaint_top();
        repaint_status();
    }
}

unsafe fn handle_copy_data(l: LPARAM) {
    let data = &*(l as *const COPYDATASTRUCT);
    if data.dwData != 1 || data.lpData.is_null() {
        return;
    }
    let units = core::slice::from_raw_parts(data.lpData as *const u16, data.cbData as usize / 2);
    let paths: Vec<String> = units.split(|&c| c == 0).filter(|p| !p.is_empty()).map(String::from_utf16_lossy).collect();
    if app().settings.open {
        show_settings(false);
    }
    for p in paths {
        open_path(&p);
    }
}

/// Shows the window's system menu. The window lacks WS_SYSMENU, so the style is
/// lent back for as long as the menu is up.
unsafe fn system_menu(x: i32, y: i32) {
    let h = app().hwnd;
    SetWindowLongW(h, GWL_STYLE, GetWindowLongW(h, GWL_STYLE) | WS_SYSMENU as i32);
    let menu = GetSystemMenu(h, 0);
    let zoomed = IsZoomed(h) != 0;
    for (id, enabled) in [(SC_RESTORE, zoomed), (SC_MOVE, !zoomed), (SC_SIZE, !zoomed), (SC_MAXIMIZE, !zoomed)] {
        EnableMenuItem(menu, id, if enabled { MF_ENABLED } else { MF_GRAYED });
    }
    let id = TrackPopupMenu(menu, TPM_RETURNCMD, x, y, 0, h, ptr::null());
    SetWindowLongW(h, GWL_STYLE, GetWindowLongW(h, GWL_STYLE) & !(WS_SYSMENU as i32));
    if id != 0 {
        PostMessageW(h, WM_SYSCOMMAND, id as usize, 0);
    }
}

unsafe extern "system" fn main_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if APP.is_null() || app().hwnd != h {
        return DefWindowProcW(h, m, w, l);
    }
    let a = app();
    let x = (l & 0xFFFF) as i16 as i32;
    let y = ((l >> 16) & 0xFFFF) as i16 as i32;
    match m {
        // Remove the system title bar but keep the resize borders.
        WM_NCCALCSIZE if w != 0 => {
            let r = &mut *(l as *mut RECT);
            let top = r.top;
            DefWindowProcW(h, m, w, l);
            r.top = top;
            if IsZoomed(h) != 0 {
                let dpi = GetDpiForWindow(h);
                r.top += GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            }
            0
        }
        WM_NCHITTEST => {
            let r = DefWindowProcW(h, m, w, l);
            if r != HTCLIENT as isize {
                return r;
            }
            let mut p = POINT { x, y };
            ScreenToClient(h, &mut p);
            if IsZoomed(h) == 0 && p.y < s(6) {
                return HTTOP as isize;
            }
            if a.settings.open {
                let width = client_rect(h).right;
                if p.y < s(44) && p.x > s(50) {
                    return match chrome::hit(p.x, p.y) {
                        Hit::Maximize => HTMAXBUTTON as isize,
                        Hit::Minimize | Hit::Close => HTCLIENT as isize,
                        _ if p.x < width => HTCAPTION as isize,
                        _ => HTCLIENT as isize,
                    };
                }
                return HTCLIENT as isize;
            }
            match chrome::hit(p.x, p.y) {
                // Reporting HTMAXBUTTON enables the Windows 11 snap layouts flyout.
                Hit::Maximize => HTMAXBUTTON as isize,
                Hit::None if p.y < s(chrome::TITLE_H) => HTCAPTION as isize,
                _ => HTCLIENT as isize,
            }
        }
        WM_NCMOUSEMOVE => {
            set_hover(if w == HTMAXBUTTON as usize { Hit::Maximize } else { Hit::None });
            if w == HTMAXBUTTON as usize {
                if a.settings.open {
                    repaint();
                }
                let mut tm = TRACKMOUSEEVENT { cbSize: core::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: h, dwHoverTime: 0 };
                TrackMouseEvent(&mut tm);
            }
            DefWindowProcW(h, m, w, l)
        }
        WM_NCMOUSELEAVE => {
            if a.hover == Hit::Maximize {
                set_hover(Hit::None);
            }
            DefWindowProcW(h, m, w, l)
        }
        WM_NCLBUTTONDOWN if w == HTMAXBUTTON as usize => 0,
        WM_NCLBUTTONUP if w == HTMAXBUTTON as usize => {
            click(Hit::Maximize);
            0
        }
        WM_PAINT => {
            paint();
            0
        }
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            if w as u32 == SIZE_MINIMIZED {
                // Hand memory back to the system while we are not visible.
                windows_sys::Win32::System::Threading::SetProcessWorkingSetSize(
                    windows_sys::Win32::System::Threading::GetCurrentProcess(),
                    usize::MAX,
                    usize::MAX,
                );
            } else {
                layout();
            }
            0
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(l as *mut MINMAXINFO);
            info.ptMinTrackSize = POINT { x: s(500), y: s(240) };
            0
        }
        WM_MOUSEMOVE => {
            let mut tm = TRACKMOUSEEVENT { cbSize: core::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut tm);
            if a.settings.open {
                let over = a.settings.hits.iter().rev().find(|v| contains(&v.0, x, y)).map_or(0, |v| v.1);
                let caption = match chrome::hit(x, y) {
                    c @ (Hit::Minimize | Hit::Close) => c,
                    _ => Hit::None,
                };
                if over != a.settings.hover || caption != a.hover {
                    a.settings.hover = over;
                    a.hover = caption;
                    repaint();
                }
                return 0;
            }
            // Dragging a tab reorders it.
            if let (Hit::Tab(from), true) = (a.pressed, w & 1 != 0) {
                if let Hit::Tab(to) | Hit::TabClose(to) = chrome::hit(x, y) {
                    if to != from {
                        let t = a.tabs.remove(from);
                        a.tabs.insert(to, t);
                        a.current = to;
                        a.pressed = Hit::Tab(to);
                        repaint_top();
                        session_changed();
                    }
                }
            }
            set_hover(chrome::hit(x, y));
            0
        }
        WM_MOUSELEAVE => {
            a.settings.hover = 0;
            if a.hover != Hit::Maximize {
                set_hover(Hit::None);
            }
            if a.settings.open {
                repaint();
            }
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            if a.settings.open {
                a.pressed = chrome::hit(x, y);
                return 0;
            }
            a.pressed = chrome::hit(x, y);
            SetCapture(h);
            match a.pressed {
                Hit::Tab(i) => activate(i),
                Hit::Menu(i) => {
                    ReleaseCapture();
                    a.pressed = Hit::None;
                    menu_bar(i);
                }
                _ => {}
            }
            0
        }
        WM_LBUTTONUP => {
            if GetCapture() == h {
                ReleaseCapture();
            }
            let pressed = core::mem::replace(&mut a.pressed, Hit::None);
            let now = chrome::hit(x, y);
            if a.settings.open {
                match now {
                    Hit::Minimize | Hit::Close if now == pressed => click(now),
                    _ => settings::click(x, y),
                }
            } else if now == pressed {
                click(now);
            }
            0
        }
        WM_MBUTTONUP => {
            if let Hit::Tab(i) | Hit::TabClose(i) = chrome::hit(x, y) {
                if !a.settings.open {
                    close_tab(i);
                }
            }
            0
        }
        WM_RBUTTONUP => {
            if !a.settings.open {
                if let Hit::Tab(i) | Hit::TabClose(i) = chrome::hit(x, y) {
                    activate(i);
                    let mut p = POINT { x, y };
                    ClientToScreen(h, &mut p);
                    tab_menu(i, p.x, p.y);
                }
            }
            0
        }
        WM_NCRBUTTONUP if w == HTCAPTION as usize => {
            system_menu(x, y);
            0
        }
        // Alt+Space.
        WM_SYSCOMMAND if w & 0xFFF0 == SC_KEYMENU as usize && l == ' ' as isize => {
            let mut r: RECT = core::mem::zeroed();
            GetWindowRect(h, &mut r);
            system_menu(r.left + s(8), r.top + s(chrome::TITLE_H));
            0
        }
        WM_MOUSEWHEEL if a.settings.open => {
            let delta = (w >> 16) as i16 as i32;
            let max = (a.settings.content - client_rect(h).bottom).max(0);
            a.settings.scroll = (a.settings.scroll - delta * s(60) / 120).clamp(0, max);
            repaint();
            0
        }
        WM_COMMAND => {
            if (w >> 16) as u32 & 0xFFFF == EN_CHANGE {
                editor_event(l as HWND, true);
            }
            0
        }
        WM_NOTIFY => {
            let header = &*(l as *const windows_sys::Win32::UI::Controls::NMHDR);
            if header.code == EN_SELCHANGE {
                editor_event(header.hwndFrom, false);
            }
            0
        }
        WM_TIMER => {
            KillTimer(h, w);
            if w == TIMER_SESSION && a.session_dirty {
                a.session_dirty = false;
                config::save_session(&mut a.tabs, a.current);
            } else if w == TIMER_STYLE {
                let i = a.current;
                if a.tabs[i].formatted && !a.tabs[i].edit.is_null() {
                    markdown::style(a.tabs[i].edit);
                }
            }
            0
        }
        WM_DROPFILES => {
            drop_files(w as HDROP);
            0
        }
        WM_COPYDATA => {
            handle_copy_data(l);
            1
        }
        WM_ACTIVATE => {
            a.active = w & 0xFFFF != 0;
            repaint_top();
            if a.active && !dialog::active() {
                if !a.find.open || GetFocus() != a.find.input {
                    focus_editor();
                }
                PostMessageW(h, WM_APP, 0, 0);
            }
            0
        }
        WM_APP => {
            check_external_change();
            0
        }
        #[cfg(feature = "testhooks")]
        0x8001 => {
            command(w as u16);
            0
        }
        #[cfg(feature = "testhooks")]
        0x8002 => {
            menu_bar(w);
            0
        }
        #[cfg(feature = "testhooks")]
        0x8003 => {
            show_settings(w != 0);
            0
        }
        #[cfg(feature = "testhooks")]
        0x8004 => {
            context_menu(a.edit(), -1, -1);
            0
        }
        WM_SETFOCUS => {
            focus_editor();
            0
        }
        WM_SETTINGCHANGE => {
            if l != 0 && from_pwstr(l as *const u16) == "ImmersiveColorSet" {
                apply_theme();
            }
            0
        }
        WM_DPICHANGED => {
            a.dpi = (w & 0xFFFF) as i32;
            a.fonts = Fonts::new();
            let r = &*(l as *const RECT);
            SetWindowPos(h, ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            0
        }
        WM_CLOSE => {
            if !dialog::active() {
                quit();
            }
            0
        }
        WM_ENDSESSION if w != 0 => {
            if a.primary {
                config::save_session(&mut a.tabs, a.current);
            }
            save_placement();
            a.cfg.save();
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

unsafe fn register(name: &str, proc: WNDPROC, style: u32, icon: HICON) {
    let class = wide(name);
    let mut wc: WNDCLASSEXW = core::mem::zeroed();
    wc.cbSize = core::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.style = style;
    wc.lpfnWndProc = proc;
    wc.hInstance = instance();
    wc.hCursor = LoadCursorW(ptr::null_mut(), IDC_ARROW);
    wc.hIcon = icon;
    wc.lpszClassName = class.as_ptr();
    RegisterClassExW(&wc);
}

/// Command line arguments without the program name.
unsafe fn arguments() -> Vec<String> {
    let mut n = 0;
    let argv = CommandLineToArgvW(windows_sys::Win32::System::Environment::GetCommandLineW(), &mut n);
    if argv.is_null() {
        return Vec::new();
    }
    (1..n as usize).map(|i| from_pwstr(*argv.add(i))).collect()
}

fn absolute(path: &str) -> String {
    let mut buf = [0u16; 1024];
    let n = unsafe { windows_sys::Win32::Storage::FileSystem::GetFullPathNameW(wide(path).as_ptr(), 1024, buf.as_mut_ptr(), ptr::null_mut()) };
    if n == 0 || n >= 1024 {
        path.into()
    } else {
        from_wide(&buf[..n as usize])
    }
}

unsafe fn run() -> i32 {
    let mut new_window = false;
    let mut print = false;
    let mut files = Vec::new();
    let args = arguments();
    // Install hooks and the update check do their job and quit without a window.
    if update::startup(&args) {
        return 0;
    }
    for arg in args {
        match arg.as_str() {
            "--new-window" => new_window = true,
            "/p" | "/P" | "/pt" | "/PT" => print = true,
            // When printing to a named printer only the first argument is a file.
            _ if print && !files.is_empty() => {}
            _ => files.push(absolute(&arg)),
        }
    }
    let cfg = Config::load();

    // One mutex per profile: its owner is the window that receives files.
    let profile: String = config::dir().chars().map(|c| if c == '\\' { '/' } else { c }).collect();
    CreateMutexW(ptr::null(), 0, wide(&["NotepadLite:", &profile].concat()).as_ptr());
    let primary = windows_sys::Win32::Foundation::GetLastError() != 183; // ERROR_ALREADY_EXISTS
    let class = if primary { ["NotepadLite:", &profile].concat() } else { String::from("NotepadLiteSecondary") };
    if !primary && !new_window && !print && !files.is_empty() && !cfg.new_window {
        let other = FindWindowW(wide(&["NotepadLite:", &profile].concat()).as_ptr(), ptr::null());
        if !other.is_null() {
            let payload: Vec<u16> = files.iter().flat_map(|f| f.encode_utf16().chain(Some(0))).collect();
            let data = COPYDATASTRUCT { dwData: 1, cbData: payload.len() as u32 * 2, lpData: payload.as_ptr() as *mut _ };
            if IsIconic(other) != 0 {
                ShowWindow(other, SW_RESTORE);
            }
            SetForegroundWindow(other);
            send(other, WM_COPYDATA, 0, &data as *const _ as isize);
            return 0;
        }
    }

    if !print {
        update::launched(primary);
    }
    LoadLibraryW(wide("Msftedit.dll").as_ptr());
    let icon = LoadIconW(instance(), 1 as *const u16);
    register(&class, Some(main_proc), CS_DBLCLKS, icon);
    register("NotepadLiteMenu", Some(menu::proc), CS_DROPSHADOW, ptr::null_mut());
    register("NotepadLiteFind", Some(find::proc), 0, ptr::null_mut());
    register("NotepadLiteDialog", Some(dialog::proc), 0, ptr::null_mut());

    let saved = cfg.window;
    let maximized = cfg.maximized;
    let app_state = Box::new(App {
        hwnd: ptr::null_mut(),
        dpi: GetDpiForSystem() as i32,
        theme: Theme::new(true, true),
        fonts: Fonts::new(),
        cfg,
        tabs: Vec::new(),
        current: 0,
        zoom: 100,
        find: find::Find::new(),
        settings: settings::Page::new(),
        hover: Hit::None,
        pressed: Hit::None,
        open_menu: None,
        active: true,
        icon,
        primary: primary && !print,
        session_dirty: false,
        checking_files: false,
    });
    APP = Box::into_raw(app_state);
    let a = app();

    let h = CreateWindowExW(
        0,
        wide(&class).as_ptr(),
        wide("Notepad").as_ptr(),
        // No WS_SYSMENU: with it DWM draws its own caption buttons underneath ours.
        (WS_OVERLAPPEDWINDOW & !WS_SYSMENU) | WS_CLIPCHILDREN,
        CW_USEDEFAULT, CW_USEDEFAULT, s(1100), s(750),
        ptr::null_mut(),
        ptr::null_mut(),
        instance(),
        ptr::null(),
    );
    a.hwnd = h;
    a.dpi = GetDpiForWindow(h) as i32;
    DragAcceptFiles(h, 1);
    apply_theme();
    if saved[2] > 100 && saved[3] > 100 {
        let r = rect(saved[0], saved[1], saved[2], saved[3]);
        // Only restore a position that is still on a monitor.
        if !MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_null() {
            // A second window is offset so it does not hide the first.
            let nudge = if primary { 0 } else { s(30) };
            SetWindowPos(h, ptr::null_mut(), saved[0] + nudge, saved[1] + nudge, saved[2], saved[3], SWP_NOZORDER);
        }
    }
    SetWindowPos(h, ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);

    if print {
        if let Some(path) = files.first() {
            if let Some(bytes) = read_file(path) {
                shell::print(&doc::decode(&bytes).0, doc::file_name(path), true);
            }
        }
        return 0;
    }

    if a.primary && a.cfg.restore_session {
        let (tabs, current) = config::load_session();
        a.tabs = tabs;
        a.current = current.min(a.tabs.len().saturating_sub(1));
    }
    if a.tabs.is_empty() {
        a.tabs.push(Tab::new());
    }
    let mut startup: STARTUPINFOW = core::mem::zeroed();
    GetStartupInfoW(&mut startup);
    let show = if maximized {
        SW_MAXIMIZE
    } else if startup.dwFlags & 1 != 0 {
        startup.wShowWindow as i32
    } else {
        SW_SHOWNORMAL
    };
    activate(a.current);
    ShowWindow(h, show);
    UpdateWindow(h);
    focus_editor();
    for f in files {
        open_path(&f);
    }

    let mut msg: MSG = core::mem::zeroed();
    while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
        if (msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN)
            && GetAncestor(msg.hwnd, GA_ROOT) == a.hwnd
            && shortcut(&msg)
        {
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    update::closing(&["NotepadLite:", &profile].concat());
    msg.wParam as i32
}

#[no_mangle]
pub extern "system" fn entry() -> ! {
    unsafe {
        let code = run();
        ExitProcess(code as u32)
    }
}

// Encodings are listed here so the save dialog and session format stay in step.
const _: () = assert!(ENCODINGS.len() == 5);
