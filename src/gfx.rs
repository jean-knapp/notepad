//! A tiny software canvas: premultiplied BGRA so chrome can sit on top of Mica.
//! Bitmaps live only for the duration of a paint, which keeps memory low.

use crate::sys::*;
use alloc::vec::Vec;
use core::{ffi::c_void, ptr};

/// Colours are 0xAARRGGBB.
#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub layer: u32,
    pub title: u32,
    pub editor: u32,
    pub text: u32,
    pub dim: u32,
    pub disabled: u32,
    pub hover: u32,
    pub pressed: u32,
    pub divider: u32,
    pub flyout: u32,
    pub flyout_hover: u32,
    pub flyout_line: u32,
    pub page: u32,
    pub card: u32,
    pub control: u32,
    pub input: u32,
    pub input_line: u32,
    pub accent: u32,
    pub on_accent: u32,
}

impl Theme {
    pub fn new(dark: bool, mica: bool) -> Theme {
        // The user's accent palette: 8 RGBA entries from lightest to darkest.
        let mut pal = [0u8; 32];
        let has = reg_binary(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent", "AccentPalette", &mut pal);
        let pick = |i: usize, d: u32| {
            if has {
                0xFF00_0000 | (pal[i * 4] as u32) << 16 | (pal[i * 4 + 1] as u32) << 8 | pal[i * 4 + 2] as u32
            } else {
                d
            }
        };
        let accent = if dark { pick(1, 0xFF60CDFF) } else { pick(4, 0xFF005FB8) };
        let lum = (((accent >> 16) & 255) * 3 + ((accent >> 8) & 255) * 6 + (accent & 255)) / 10;
        let on_accent = if lum > 70 { 0xFF000000 } else { 0xFFFFFFFF };
        if dark {
            Theme {
                dark,
                layer: if mica { 0x733A3A3A } else { 0xFF1F1F1F },
                title: if mica { 0 } else { 0xFF141414 },
                editor: 0xFF272727,
                text: 0xFFFFFFFF,
                dim: 0xFFC8C8C8,
                disabled: 0xFF787878,
                hover: 0x0FFFFFFF,
                pressed: 0x0AFFFFFF,
                divider: 0x17FFFFFF,
                flyout: 0xFF2C2C2C,
                flyout_hover: 0xFF383838,
                flyout_line: 0xFF3D3D3D,
                page: if mica { 0x733A3A3A } else { 0xFF202020 },
                card: 0x0DFFFFFF,
                control: 0x0FFFFFFF,
                input: 0xFF212121,
                input_line: 0xFF5A5A5A,
                accent,
                on_accent,
            }
        } else {
            Theme {
                dark,
                layer: if mica { 0x99FFFFFF } else { 0xFFF9F9F9 },
                title: if mica { 0 } else { 0xFFEEEEEE },
                editor: 0xFFFFFFFF,
                text: 0xFF1A1A1A,
                dim: 0xFF5D5D5D,
                disabled: 0xFFA0A0A0,
                hover: 0x0F000000,
                pressed: 0x0A000000,
                divider: 0x14000000,
                flyout: 0xFFF9F9F9,
                flyout_hover: 0xFFEDEDED,
                flyout_line: 0xFFE5E5E5,
                page: if mica { 0x80FFFFFF } else { 0xFFF3F3F3 },
                card: 0xB3FFFFFF,
                control: 0xB3FFFFFF,
                input: 0xFFFFFFFF,
                input_line: 0xFF868686,
                accent,
                on_accent,
            }
        }
    }
}

/// GDI COLORREF from 0xAARRGGBB.
pub fn colorref(c: u32) -> u32 {
    (c & 0xFF00) | ((c >> 16) & 0xFF) | ((c & 0xFF) << 16)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Ui,
    Semibold,
    Icons,
}

/// Fonts are cached; the set of (face, size) pairs the UI uses is small.
pub struct Fonts {
    cache: Vec<(Face, i32, HFONT)>,
}

impl Fonts {
    pub const fn new() -> Fonts {
        Fonts { cache: Vec::new() }
    }
    pub fn get(&mut self, face: Face, px: i32) -> HFONT {
        if let Some(f) = self.cache.iter().find(|f| f.0 == face && f.1 == px) {
            return f.2;
        }
        let name = match face {
            Face::Icons => "Segoe Fluent Icons",
            Face::Ui if px >= 18 => "Segoe UI Variable Display",
            Face::Semibold if px >= 18 => "Segoe UI Variable Display Semib",
            Face::Ui => "Segoe UI Variable Text",
            Face::Semibold => "Segoe UI Variable Text Semibold",
        };
        let f = make_font(name, -px, if face == Face::Semibold { 600 } else { 400 }, false, ANTIALIASED_QUALITY);
        self.cache.push((face, px, f));
        f
    }
}

pub fn make_font(name: &str, height: i32, weight: i32, italic: bool, quality: u8) -> HFONT {
    unsafe {
        let mut lf: LOGFONTW = core::mem::zeroed();
        lf.lfHeight = height;
        lf.lfWeight = weight;
        lf.lfItalic = italic as u8;
        lf.lfCharSet = DEFAULT_CHARSET;
        lf.lfQuality = quality;
        for (i, c) in name.encode_utf16().take(31).enumerate() {
            lf.lfFaceName[i] = c;
        }
        CreateFontIndirectW(&lf)
    }
}

pub const LEFT: u32 = 0;
pub const CENTER: u32 = 1;
pub const RIGHT: u32 = 2;

struct Dib {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Dib {
    fn new(w: i32, h: i32) -> Dib {
        unsafe {
            let w = w.max(1);
            let h = h.max(1);
            let mut bi: BITMAPINFO = core::mem::zeroed();
            bi.bmiHeader.biSize = core::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            let dc = CreateCompatibleDC(ptr::null_mut());
            let mut bits: *mut c_void = ptr::null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            let old = SelectObject(dc, bmp);
            Dib { dc, bmp, old, bits: bits as *mut u32, w, h }
        }
    }
    fn pixels(&mut self) -> &mut [u32] {
        if self.bits.is_null() {
            return &mut [];
        }
        unsafe { core::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

pub struct Canvas {
    dib: Dib,
    /// Offset subtracted from all coordinates, so callers draw in window space.
    pub ox: i32,
    pub oy: i32,
    clip: RECT,
}

fn blend(dst: u32, color: u32, cover: u32) -> u32 {
    let a = ((color >> 24) * cover + 127) / 255;
    if a == 0 {
        return dst;
    }
    let inv = 255 - a;
    let ch = |shift: u32, src: u32| {
        let d = (dst >> shift) & 255;
        (((src * a + d * inv + 127) / 255).min(255)) << shift
    };
    ch(24, 255) | ch(16, (color >> 16) & 255) | ch(8, (color >> 8) & 255) | ch(0, color & 255)
}

impl Canvas {
    pub fn new(area: RECT) -> Canvas {
        let dib = Dib::new(area.right - area.left, area.bottom - area.top);
        Canvas { dib, ox: area.left, oy: area.top, clip: area }
    }

    pub fn set_clip(&mut self, r: Option<RECT>) {
        let full = rect(self.ox, self.oy, self.dib.w, self.dib.h);
        self.clip = match r {
            Some(r) => RECT {
                left: r.left.max(full.left),
                top: r.top.max(full.top),
                right: r.right.min(full.right),
                bottom: r.bottom.min(full.bottom),
            },
            None => full,
        };
    }

    fn plot(&mut self, x: i32, y: i32, color: u32, cover: u32) {
        if contains(&self.clip, x, y) {
            let i = ((y - self.oy) * self.dib.w + (x - self.ox)) as usize;
            if let Some(p) = self.dib.pixels().get_mut(i) {
                *p = blend(*p, color, cover);
            }
        }
    }

    pub fn fill(&mut self, r: RECT, color: u32) {
        let c = self.clip;
        for y in r.top.max(c.top)..r.bottom.min(c.bottom) {
            for x in r.left.max(c.left)..r.right.min(c.right) {
                self.plot(x, y, color, 255);
            }
        }
    }

    /// Anti-aliased rounded rectangle. `corners` is a mask: 1 TL, 2 TR, 4 BR, 8 BL.
    pub fn round_corners(&mut self, r: RECT, radius: i32, corners: u32, color: u32) {
        let radius = radius.min((r.right - r.left) / 2).min((r.bottom - r.top) / 2).max(0);
        let c = self.clip;
        for y in r.top.max(c.top)..r.bottom.min(c.bottom) {
            for x in r.left.max(c.left)..r.right.min(c.right) {
                let cover = coverage(&r, radius, corners, x, y);
                if cover > 0 {
                    self.plot(x, y, color, cover);
                }
            }
        }
    }

    pub fn round(&mut self, r: RECT, radius: i32, color: u32) {
        self.round_corners(r, radius, 15, color);
    }

    /// A one pixel rounded outline.
    pub fn outline(&mut self, r: RECT, radius: i32, color: u32) {
        let inner = RECT { left: r.left + 1, top: r.top + 1, right: r.right - 1, bottom: r.bottom - 1 };
        let c = self.clip;
        for y in r.top.max(c.top)..r.bottom.min(c.bottom) {
            for x in r.left.max(c.left)..r.right.min(c.right) {
                let o = coverage(&r, radius, 15, x, y);
                let i = if contains(&inner, x, y) { coverage(&inner, radius - 1, 15, x, y) } else { 0 };
                if o > i {
                    self.plot(x, y, color, o - i);
                }
            }
        }
    }

    /// Draws one line of text, vertically centred in `r`, with an ellipsis when clipped.
    pub fn text(&mut self, s: &str, r: RECT, font: HFONT, color: u32, align: u32) {
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if w <= 0 || h <= 0 || s.is_empty() {
            return;
        }
        // Render white-on-black and use the brightness as coverage.
        let mut mask = Dib::new(w, h);
        let ws: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let old = SelectObject(mask.dc, font);
            SetBkMode(mask.dc, TRANSPARENT as i32);
            SetTextColor(mask.dc, 0x00FF_FFFF);
            let mut tr = rect(0, 0, w, h);
            let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS
                | match align {
                    CENTER => DT_CENTER,
                    RIGHT => DT_RIGHT,
                    _ => DT_LEFT,
                };
            DrawTextW(mask.dc, ws.as_ptr(), ws.len() as i32, &mut tr, flags);
            GdiFlush();
            SelectObject(mask.dc, old);
        }
        let mw = mask.w;
        for (i, &p) in mask.pixels().iter().enumerate() {
            let cover = (p >> 8) & 255;
            if cover != 0 {
                self.plot(r.left + i as i32 % mw, r.top + i as i32 / mw, color, cover);
            }
        }
    }

    pub fn measure(&self, s: &str, font: HFONT) -> i32 {
        let ws: Vec<u16> = s.encode_utf16().collect();
        let mut size = SIZE { cx: 0, cy: 0 };
        unsafe {
            let old = SelectObject(self.dib.dc, font);
            GetTextExtentPoint32W(self.dib.dc, ws.as_ptr(), ws.len() as i32, &mut size);
            SelectObject(self.dib.dc, old);
        }
        size.cx
    }

    pub fn icon(&mut self, x: i32, y: i32, size: i32, icon: HICON) {
        // Icons carry their own alpha, which DrawIconEx preserves on a 32-bit DIB.
        unsafe {
            DrawIconEx(self.dib.dc, x - self.ox, y - self.oy, icon, size, size, 0, ptr::null_mut(), DI_NORMAL);
            GdiFlush();
        }
    }

    /// Replaces the contents with what is currently on screen at `src`, opaque.
    pub fn grab(&mut self, hdc: HDC, x: i32, y: i32) {
        unsafe {
            BitBlt(self.dib.dc, 0, 0, self.dib.w, self.dib.h, hdc, x, y, SRCCOPY);
            GdiFlush();
        }
        for p in self.dib.pixels() {
            *p |= 0xFF00_0000;
        }
    }

    pub fn present(&self, hdc: HDC) {
        unsafe { BitBlt(hdc, self.ox, self.oy, self.dib.w, self.dib.h, self.dib.dc, 0, 0, SRCCOPY) };
    }
}

/// How much of pixel (x, y) lies inside the rounded rectangle, 0..=255.
fn coverage(r: &RECT, radius: i32, corners: u32, x: i32, y: i32) -> u32 {
    if radius <= 0 {
        return 255;
    }
    let left = x < r.left + radius;
    let right = x >= r.right - radius;
    let top = y < r.top + radius;
    let bottom = y >= r.bottom - radius;
    let bit = match (left, right, top, bottom) {
        (true, _, true, _) => 1,
        (_, true, true, _) => 2,
        (_, true, _, true) => 4,
        (true, _, _, true) => 8,
        _ => return 255,
    };
    if corners & bit == 0 {
        return 255;
    }
    // Work in eighths of a pixel with a 4x4 sample grid.
    let cx = 8 * if left { r.left + radius } else { r.right - radius };
    let cy = 8 * if top { r.top + radius } else { r.bottom - radius };
    let rr = (8 * radius) * (8 * radius);
    let mut hits = 0;
    for sy in 0..4 {
        for sx in 0..4 {
            let dx = 8 * x + 1 + 2 * sx - cx;
            let dy = 8 * y + 1 + 2 * sy - cy;
            if dx * dx + dy * dy <= rr {
                hits += 1;
            }
        }
    }
    hits * 255 / 16
}
