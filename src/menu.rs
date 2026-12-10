//! Flyout menus drawn to match the WinUI ones, run as a modal loop.

use crate::gfx::*;
use crate::sys::*;
use crate::{app, s};
use alloc::{string::String, vec::Vec};
use core::ptr;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::System::SystemInformation::GetTickCount;

pub const CHECKED: u8 = 1;
pub const DISABLED: u8 = 2;
pub const SEPARATOR: u8 = 4;
/// `sub` holds buttons laid out side by side with an icon above a caption.
pub const ICON_ROW: u8 = 8;
/// A 5x5 picker; returns `GRID_BASE + row * 10 + col`.
pub const GRID: u8 = 16;
pub const GRID_BASE: u16 = 2000;
/// Returned (plus the index) when the pointer moves to a sibling menu bar button.
pub const SWITCH: u16 = 0x8000;
/// Length of the opening animation.
const OPEN_MS: u32 = 200;

#[derive(Clone, Default)]
pub struct Item {
    pub id: u16,
    pub text: String,
    pub accel: &'static str,
    pub icon: u16,
    pub flags: u8,
    /// Text size for the heading picker, 0 for the default.
    pub size: u8,
    pub sub: Vec<Item>,
}

pub fn item(id: u16, text: &str, accel: &'static str) -> Item {
    Item { id, text: text.into(), accel, ..Default::default() }
}

pub fn sep() -> Item {
    Item { flags: SEPARATOR, ..Default::default() }
}

impl Item {
    pub fn flag(mut self, f: u8, on: bool) -> Item {
        if on {
            self.flags |= f;
        }
        self
    }
    pub fn glyph(mut self, g: u16) -> Item {
        self.icon = g;
        self
    }
    pub fn with_sub(mut self, sub: Vec<Item>) -> Item {
        self.sub = sub;
        self
    }
}

fn height(i: &Item) -> i32 {
    if i.flags & SEPARATOR != 0 {
        s(5)
    } else if i.flags & ICON_ROW != 0 {
        s(56)
    } else if i.flags & GRID != 0 {
        s(200)
    } else if i.size > 0 {
        s(i.size as i32 + 20)
    } else {
        s(33)
    }
}

struct Level {
    hwnd: HWND,
    items: Vec<Item>,
    r: RECT,
    hot: i32,
    /// Column or grid cell under the pointer.
    cell: i32,
    scroll: i32,
    content: i32,
    checks: bool,
    icons: bool,
    /// Opened above its anchor, so it unrolls upwards.
    up: bool,
    /// Tick count when the opening animation began.
    born: u32,
    /// Height not yet revealed by the animation.
    hidden: i32,
}

impl Level {
    /// One step of the opening animation: like the WinUI flyouts, the menu starts
    /// half revealed, then slides out of its anchor and fades in, slowing down.
    fn animate(&mut self) {
        let (w, h) = (self.r.right - self.r.left, self.r.bottom - self.r.top);
        let t = unsafe { GetTickCount() }.wrapping_sub(self.born).min(OPEN_MS);
        let left = (OPEN_MS - t) as i64;
        self.hidden = ((h / 2) as i64 * left * left * left / (OPEN_MS as i64).pow(3)) as i32;
        let y = if self.up { self.r.top + self.hidden } else { self.r.top };
        // Draw before resizing, so the grown window is never shown empty.
        let frame = self.draw();
        unsafe {
            SetWindowPos(self.hwnd, ptr::null_mut(), self.r.left, y, w, h - self.hidden, SWP_NOZORDER | SWP_NOACTIVATE);
            // Fully opaque after the first half.
            SetLayeredWindowAttributes(self.hwnd, 0, (t * 510 / OPEN_MS).min(255) as u8, LWA_ALPHA);
            if t == OPEN_MS {
                KillTimer(self.hwnd, 1);
                let style = GetWindowLongW(self.hwnd, GWL_EXSTYLE);
                SetWindowLongW(self.hwnd, GWL_EXSTYLE, style & !(WS_EX_LAYERED as i32));
            }
        }
        self.present(&frame);
    }

    fn top_of(&self, n: usize) -> i32 {
        s(3) + self.items[..n].iter().map(height).sum::<i32>() - self.scroll
    }

    /// (item, cell) under screen point.
    fn hit(&self, x: i32, y: i32) -> (i32, i32) {
        let (lx, ly) = (x - self.r.left, y - self.r.top);
        for (n, it) in self.items.iter().enumerate() {
            let t = self.top_of(n);
            if ly >= t && ly < t + height(it) {
                if it.flags & ICON_ROW != 0 {
                    let w = (self.r.right - self.r.left - s(8)) / it.sub.len().max(1) as i32;
                    return (n as i32, ((lx - s(4)) / w.max(1)).clamp(0, it.sub.len() as i32 - 1));
                }
                if it.flags & GRID != 0 {
                    let col = (lx - s(10)) / s(36);
                    let row = (ly - t - s(26)) / s(34);
                    let ok = lx >= s(10) && ly >= t + s(26) && col < 5 && row < 5;
                    return (n as i32, if ok { row * 10 + col } else { -1 });
                }
                return (n as i32, -1);
            }
        }
        (-1, -1)
    }

    fn selectable(&self, n: i32) -> bool {
        n >= 0 && (n as usize) < self.items.len() && self.items[n as usize].flags & (SEPARATOR | DISABLED) == 0
    }

    fn paint(&self) {
        self.present(&self.draw());
    }

    fn present(&self, c: &Canvas) {
        unsafe {
            let hdc = GetDC(self.hwnd);
            // While unrolling downwards the content slides in from above.
            SetViewportOrgEx(hdc, 0, if self.up { 0 } else { -self.hidden }, ptr::null_mut());
            c.present(hdc);
            ReleaseDC(self.hwnd, hdc);
        }
    }

    fn draw(&self) -> Canvas {
        let a = app();
        let t = a.theme;
        let w = self.r.right - self.r.left;
        let h = self.r.bottom - self.r.top;
        let mut c = Canvas::new(rect(0, 0, w, h));
        c.fill(rect(0, 0, w, h), t.flyout);
        let text_font = a.fonts.get(Face::Ui, s(14));
        let small = a.fonts.get(Face::Ui, s(12));
        let icons = a.fonts.get(Face::Icons, s(16));
        let tiny_icons = a.fonts.get(Face::Icons, s(12));
        for (n, it) in self.items.iter().enumerate() {
            let y = self.top_of(n);
            let ih = height(it);
            if y + ih < 0 || y > h {
                continue;
            }
            let row = rect(s(4), y + s(1), w - s(8), ih - s(2));
            let hot = self.hot == n as i32;
            let color = if it.flags & DISABLED != 0 { t.disabled } else { t.text };
            if it.flags & SEPARATOR != 0 {
                c.fill(rect(0, y + s(2), w, s(1)), t.flyout_line);
            } else if it.flags & ICON_ROW != 0 {
                let cw = (w - s(8)) / it.sub.len().max(1) as i32;
                for (k, b) in it.sub.iter().enumerate() {
                    let cell = rect(s(4) + k as i32 * cw, y + s(2), cw, ih - s(4));
                    let col = if b.flags & DISABLED != 0 { t.disabled } else { t.text };
                    if hot && self.cell == k as i32 && b.flags & DISABLED == 0 {
                        c.round(cell, s(4), t.flyout_hover);
                    }
                    c.text(&glyph_str(b.icon), rect(cell.left, y + s(8), cw, s(22)), icons, col, CENTER);
                    c.text(&b.text, rect(cell.left, y + s(32), cw, s(18)), small, col, CENTER);
                }
            } else if it.flags & GRID != 0 {
                c.text(&it.text, rect(s(11), y, w, s(24)), small, t.text, LEFT);
                for gy in 0..5 {
                    for gx in 0..5 {
                        let cell = rect(s(11) + gx * s(36), y + s(26) + gy * s(34), s(30), s(30));
                        if hot && self.cell >= 0 && gx <= self.cell % 10 && gy <= self.cell / 10 {
                            c.round(cell, s(4), t.accent);
                        }
                        c.outline(cell, s(4), t.input_line);
                    }
                }
            } else {
                if hot && it.flags & DISABLED == 0 {
                    c.round(row, s(4), t.flyout_hover);
                }
                let mut x = s(15);
                if self.checks {
                    if it.flags & CHECKED != 0 {
                        c.text(&glyph_str(0xE73E), rect(s(14), y, s(20), ih), tiny_icons, color, LEFT);
                    }
                    x += s(28);
                } else if self.icons {
                    if it.icon != 0 {
                        c.text(&glyph_str(it.icon), rect(s(14), y, s(22), ih), icons, color, LEFT);
                    }
                    x += s(32);
                }
                let font = if it.size > 0 { a.fonts.get(Face::Ui, s(it.size as i32)) } else { text_font };
                c.text(&it.text, rect(x, y, w - x - s(10), ih), font, color, LEFT);
                if !it.sub.is_empty() {
                    c.text(&glyph_str(0xE76C), rect(w - s(30), y, s(16), ih), tiny_icons, color, RIGHT);
                } else if !it.accel.is_empty() {
                    c.text(it.accel, rect(0, y + s(1), w - s(15), ih), small, t.dim, RIGHT);
                }
            }
        }
        c
    }
}

pub fn glyph_str(g: u16) -> String {
    char::from_u32(g as u32).into_iter().collect()
}

/// Opens a flyout at screen position (x, y). `flip_y` is used when it does not fit below.
fn open(items: Vec<Item>, x: i32, y: i32, flip_y: i32, min_w: i32, flip_x: i32) -> Level {
    let a = app();
    let checks = items.iter().any(|i| i.flags & CHECKED != 0);
    let icons = items.iter().any(|i| i.icon != 0 && i.flags & ICON_ROW == 0);
    let measure = Canvas::new(rect(0, 0, 1, 1));
    let font = a.fonts.get(Face::Ui, s(14));
    let small = a.fonts.get(Face::Ui, s(12));
    let mut w = min_w.max(s(96));
    for i in &items {
        let f = if i.size > 0 { a.fonts.get(Face::Ui, s(i.size as i32)) } else { font };
        let mut iw = measure.measure(&i.text, f) + s(34);
        if checks || icons {
            iw += s(32);
        }
        if !i.accel.is_empty() {
            iw += measure.measure(i.accel, small) + s(48);
        }
        if !i.sub.is_empty() && i.flags & ICON_ROW == 0 {
            iw += s(44);
        }
        if i.flags & ICON_ROW != 0 {
            iw = s(56) * i.sub.len() as i32 + s(8);
        }
        if i.flags & GRID != 0 {
            iw = s(198);
        }
        w = w.max(iw);
    }
    let content = items.iter().map(height).sum::<i32>() + s(6);
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = core::mem::zeroed();
        mi.cbSize = core::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let work = mi.rcWork;
        let h = content.min(work.bottom - work.top - s(16)).min(s(640));
        let mut px = x;
        if px + w > work.right {
            px = if flip_x != 0 { flip_x - w } else { work.right - w };
        }
        let mut py = y;
        let up = py + h > work.bottom;
        if up {
            py = if flip_y - h >= work.top { flip_y - h } else { work.bottom - h };
        }
        // Off when "Animation effects" is turned off in Windows settings.
        let mut animations = 0i32;
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut animations as *mut _ as _, 0);
        let layered = if animations != 0 { WS_EX_LAYERED } else { 0 };
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | layered,
            wide("NotepadLiteMenu").as_ptr(),
            ptr::null(),
            WS_POPUP,
            px, py, w, h,
            a.hwnd,
            ptr::null_mut(),
            instance(),
            ptr::null(),
        );
        let round = 2i32;
        DwmSetWindowAttribute(hwnd, 33, &round as *const _ as _, 4);
        let border = colorref(a.theme.flyout_line);
        DwmSetWindowAttribute(hwnd, 34, &border as *const _ as _, 4);
        let born = GetTickCount();
        let r = rect(px, py, w, h);
        let mut level = Level { hwnd, items, r, hot: -1, cell: -1, scroll: 0, content, checks, icons, up, born, hidden: 0 };
        if animations != 0 {
            // Size and fade the first frame before the window becomes visible.
            level.animate();
            SetTimer(hwnd, 1, 10, None);
        }
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        level.paint();
        level
    }
}

fn open_sub(stack: &mut Vec<Level>) {
    let Some(parent) = stack.last() else { return };
    if !parent.selectable(parent.hot) {
        return;
    }
    let it = &parent.items[parent.hot as usize];
    if it.sub.is_empty() || it.flags & ICON_ROW != 0 {
        return;
    }
    let y = parent.r.top + parent.top_of(parent.hot as usize) - s(3);
    let level = open(it.sub.clone(), parent.r.right - s(4), y, y + s(39), 0, parent.r.left + s(4));
    stack.push(level);
}

/// The command for the highlighted entry, if it is one that closes the menu.
fn chosen(l: &Level) -> Option<u16> {
    if !l.selectable(l.hot) {
        return None;
    }
    let it = &l.items[l.hot as usize];
    if it.flags & ICON_ROW != 0 {
        let b = it.sub.get(l.cell.max(0) as usize)?;
        return (b.flags & DISABLED == 0).then_some(b.id);
    }
    if it.flags & GRID != 0 {
        return (l.cell >= 0).then_some(GRID_BASE + l.cell as u16);
    }
    it.sub.is_empty().then_some(it.id)
}

/// Shows a menu and waits. `siblings` are the screen rects of menu bar buttons.
pub fn show(items: Vec<Item>, x: i32, y: i32, flip_y: i32, min_w: i32, siblings: &[RECT]) -> u16 {
    let mut stack = alloc::vec![open(items, x, y, flip_y, min_w, 0)];
    let root = stack[0].hwnd;
    let mut result = 0u16;
    let mut pressed = false;
    unsafe {
        SetCapture(root);
        let mut msg: MSG = core::mem::zeroed();
        'run: loop {
            let lost = GetForegroundWindow() != app().hwnd && !cfg!(feature = "testhooks");
            if GetCapture() != root || lost {
                break;
            }
            if GetMessageW(&mut msg, ptr::null_mut(), 0, 0) <= 0 {
                PostQuitMessage(msg.wParam as i32);
                break;
            }
            let mut pt = POINT { x: 0, y: 0 };
            match msg.message {
                WM_MOUSEMOVE => {
                    GetCursorPos(&mut pt);
                    let over = stack.iter().rposition(|l| contains(&l.r, pt.x, pt.y));
                    if let Some(k) = over {
                        let (n, cell) = stack[k].hit(pt.x, pt.y);
                        if n != stack[k].hot || cell != stack[k].cell {
                            let changed_item = n != stack[k].hot;
                            stack[k].hot = n;
                            stack[k].cell = cell;
                            if changed_item {
                                while stack.len() > k + 1 {
                                    DestroyWindow(stack.pop().unwrap().hwnd);
                                }
                                open_sub(&mut stack);
                            }
                            stack[k].paint();
                        }
                    } else if let Some(n) = siblings.iter().position(|r| contains(r, pt.x, pt.y)) {
                        // The sibling under the first menu's own button is ignored.
                        let own = siblings[n].left <= stack[0].r.left + s(8) && siblings[n].right > stack[0].r.left;
                        if !own {
                            result = SWITCH + n as u16;
                            break;
                        }
                    }
                }
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_NCLBUTTONDOWN => {
                    GetCursorPos(&mut pt);
                    if !stack.iter().any(|l| contains(&l.r, pt.x, pt.y)) {
                        break;
                    }
                    pressed = true;
                }
                WM_LBUTTONUP | WM_RBUTTONUP => {
                    GetCursorPos(&mut pt);
                    if let Some(l) = stack.iter().rev().find(|l| contains(&l.r, pt.x, pt.y)) {
                        let (n, cell) = l.hit(pt.x, pt.y);
                        if pressed && n == l.hot && cell == l.cell {
                            if let Some(id) = chosen(l) {
                                result = id;
                                break;
                            }
                        }
                    }
                }
                WM_MOUSEWHEEL => {
                    let delta = (msg.wParam >> 16) as i16 as i32;
                    if let Some(l) = stack.last_mut() {
                        let max = (l.content - (l.r.bottom - l.r.top)).max(0);
                        l.scroll = (l.scroll - delta * s(66) / 120).clamp(0, max);
                        l.paint();
                    }
                }
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let vk = msg.wParam as u16;
                    let depth = stack.len();
                    let l = stack.last_mut().unwrap();
                    match vk {
                        VK_ESCAPE => {
                            if depth == 1 {
                                break;
                            }
                            DestroyWindow(stack.pop().unwrap().hwnd);
                        }
                        VK_UP | VK_DOWN => {
                            let len = l.items.len() as i32;
                            let step = if vk == VK_UP { -1 } else { 1 };
                            let mut n = if l.hot < 0 && step < 0 { 0 } else { l.hot };
                            for _ in 0..len {
                                n = (n + step).rem_euclid(len);
                                if l.selectable(n) {
                                    break;
                                }
                            }
                            l.hot = n;
                            l.cell = if l.items[n as usize].flags & (GRID | ICON_ROW) != 0 { 0 } else { -1 };
                            let top = l.top_of(n as usize);
                            let view = l.r.bottom - l.r.top;
                            if top < 0 {
                                l.scroll += top - s(3);
                            } else if top + height(&l.items[n as usize]) > view {
                                l.scroll += top + height(&l.items[n as usize]) - view + s(3);
                            }
                            l.paint();
                        }
                        VK_RIGHT | VK_LEFT => {
                            let flags = if l.selectable(l.hot) { l.items[l.hot as usize].flags } else { 0 };
                            if flags & (ICON_ROW | GRID) != 0 {
                                let max = if flags & GRID != 0 { 44 } else { l.items[l.hot as usize].sub.len() as i32 - 1 };
                                l.cell = (l.cell + if vk == VK_RIGHT { 1 } else { -1 }).clamp(0, max);
                                l.paint();
                            } else if vk == VK_RIGHT && l.selectable(l.hot) && !l.items[l.hot as usize].sub.is_empty() {
                                open_sub(&mut stack);
                            } else if vk == VK_LEFT && depth > 1 {
                                DestroyWindow(stack.pop().unwrap().hwnd);
                            } else if !siblings.is_empty() {
                                let own = siblings
                                    .iter()
                                    .position(|r| r.left <= stack[0].r.left + s(8) && r.right > stack[0].r.left)
                                    .unwrap_or(0);
                                let n = (own + if vk == VK_RIGHT { 1 } else { siblings.len() - 1 }) % siblings.len();
                                result = SWITCH + n as u16;
                                break;
                            }
                        }
                        VK_RETURN => {
                            if let Some(id) = chosen(l) {
                                result = id;
                                break 'run;
                            }
                            open_sub(&mut stack);
                        }
                        VK_MENU | VK_F10 => break,
                        _ => {}
                    }
                }
                WM_CHAR | WM_KEYUP | WM_SYSKEYUP => {}
                WM_TIMER if stack.iter().any(|l| l.hwnd == msg.hwnd) => {
                    stack.iter_mut().filter(|l| l.hwnd == msg.hwnd).for_each(Level::animate);
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        ReleaseCapture();
        while let Some(l) = stack.pop() {
            DestroyWindow(l.hwnd);
        }
    }
    result
}

pub unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        // Menus repaint themselves from the modal loop; just validate.
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = core::mem::zeroed();
            BeginPaint(h, &mut ps);
            EndPaint(h, &ps);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        _ => DefWindowProcW(h, m, w, l),
    }
}
