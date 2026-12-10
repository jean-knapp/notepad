//! Settings, recent files and session restore, stored under %LOCALAPPDATA%.

use crate::doc::{Encoding, Eol, Tab, ENCODINGS};
use crate::sys::*;
use alloc::{string::String, vec::Vec};

pub struct Config {
    /// 0 light, 1 dark, 2 follow system.
    pub theme: u32,
    pub font: String,
    pub font_size: u32,
    pub font_weight: u32,
    pub italic: bool,
    pub word_wrap: bool,
    pub formatting: bool,
    pub status_bar: bool,
    pub spell_check: bool,
    pub new_window: bool,
    pub restore_session: bool,
    pub keep_recent: bool,
    pub match_case: bool,
    pub wrap_around: bool,
    pub window: [i32; 4],
    pub maximized: bool,
    pub recent: Vec<String>,
    /// Page margins in thousandths of an inch: left, top, right, bottom.
    pub margins: [i32; 4],
    pub landscape: bool,
}

pub fn dir() -> String {
    // NOTEPADLITE_DATA lets tests (and portable installs) redirect the profile.
    let custom = env("NOTEPADLITE_DATA");
    let d = if custom.is_empty() { env("LOCALAPPDATA") + r"\NotepadLite" } else { custom };
    make_dir(&d);
    d
}

fn parse(s: &str) -> i32 {
    s.parse().unwrap_or(0)
}

impl Config {
    pub fn load() -> Config {
        let mut c = Config {
            theme: 2,
            font: "Consolas".into(),
            font_size: 11,
            font_weight: 400,
            italic: false,
            word_wrap: true,
            formatting: true,
            status_bar: true,
            spell_check: false,
            new_window: false,
            restore_session: true,
            keep_recent: true,
            match_case: false,
            wrap_around: true,
            window: [0, 0, 0, 0],
            maximized: false,
            recent: Vec::new(),
            margins: [750, 1000, 750, 1000],
            landscape: false,
        };
        let Some(bytes) = read_file(&(dir() + r"\settings.ini")) else { return c };
        for line in String::from_utf8_lossy(&bytes).lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let n = parse(v);
            let on = n != 0;
            match k {
                "theme" => c.theme = n as u32,
                "font" => c.font = v.into(),
                "font_size" => c.font_size = (n as u32).clamp(1, 200),
                "font_weight" => c.font_weight = n as u32,
                "italic" => c.italic = on,
                "word_wrap" => c.word_wrap = on,
                "formatting" => c.formatting = on,
                "status_bar" => c.status_bar = on,
                "spell_check" => c.spell_check = on,
                "new_window" => c.new_window = on,
                "restore_session" => c.restore_session = on,
                "keep_recent" => c.keep_recent = on,
                "match_case" => c.match_case = on,
                "wrap_around" => c.wrap_around = on,
                "x" => c.window[0] = n,
                "y" => c.window[1] = n,
                "w" => c.window[2] = n,
                "h" => c.window[3] = n,
                "maximized" => c.maximized = on,
                "ml" => c.margins[0] = n,
                "mt" => c.margins[1] = n,
                "mr" => c.margins[2] = n,
                "mb" => c.margins[3] = n,
                "landscape" => c.landscape = on,
                "recent" => c.recent.push(v.into()),
                _ => {}
            }
        }
        c
    }

    pub fn save(&self) {
        let mut out = String::new();
        let mut put = |k: &str, v: i32| out.push_str(&alloc::format!("{k}={v}\n"));
        put("theme", self.theme as i32);
        put("font_size", self.font_size as i32);
        put("font_weight", self.font_weight as i32);
        put("italic", self.italic as i32);
        put("word_wrap", self.word_wrap as i32);
        put("formatting", self.formatting as i32);
        put("status_bar", self.status_bar as i32);
        put("spell_check", self.spell_check as i32);
        put("new_window", self.new_window as i32);
        put("restore_session", self.restore_session as i32);
        put("keep_recent", self.keep_recent as i32);
        put("match_case", self.match_case as i32);
        put("wrap_around", self.wrap_around as i32);
        put("x", self.window[0]);
        put("y", self.window[1]);
        put("w", self.window[2]);
        put("h", self.window[3]);
        put("maximized", self.maximized as i32);
        put("ml", self.margins[0]);
        put("mt", self.margins[1]);
        put("mr", self.margins[2]);
        put("mb", self.margins[3]);
        put("landscape", self.landscape as i32);
        out.push_str("font=");
        out.push_str(&self.font);
        out.push('\n');
        for r in &self.recent {
            out.push_str("recent=");
            out.push_str(r);
            out.push('\n');
        }
        write_file_atomic(&(dir() + r"\settings.ini"), out.as_bytes());
    }

    pub fn add_recent(&mut self, path: &str) {
        if !self.keep_recent {
            return;
        }
        self.recent.retain(|p| !p.eq_ignore_ascii_case(path));
        self.recent.insert(0, path.into());
        self.recent.truncate(10);
    }
}

const MAGIC: &[u8; 4] = b"NLS1";

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        if n > self.0.len() {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.bytes(8)?.try_into().ok()?))
    }
}

/// Stores every tab; unsaved text is included so nothing is lost on exit.
pub fn save_session(tabs: &mut [Tab], current: usize) -> bool {
    let mut out = MAGIC.to_vec();
    out.extend((tabs.len() as u32).to_le_bytes());
    out.extend((current as u32).to_le_bytes());
    for t in tabs {
        let path = t.path.as_deref().unwrap_or("");
        let keep_text = t.modified || t.path.is_none();
        let caret = if t.edit.is_null() { t.caret } else { crate::doc::selection(t.edit).0 };
        let flags = t.modified as u32 | (t.markdown as u32) << 1 | (t.formatted as u32) << 2 | (keep_text as u32) << 3;
        let enc = ENCODINGS.iter().position(|&e| e == t.encoding).unwrap_or(4) as u32;
        let eol = match t.eol {
            Eol::Crlf => 0,
            Eol::Lf => 1,
            Eol::Cr => 2,
        };
        for v in [flags, enc, eol, caret as u32] {
            out.extend(v.to_le_bytes());
        }
        out.extend(t.mtime.to_le_bytes());
        out.extend((path.len() as u32).to_le_bytes());
        out.extend(path.as_bytes());
        let text = if keep_text { t.text() } else { Vec::new() };
        out.extend((text.len() as u32).to_le_bytes());
        out.extend(text.iter().flat_map(|c| c.to_le_bytes()));
    }
    write_file_atomic(&(dir() + r"\session.bin"), &out)
}

pub fn clear_session() {
    save_session(&mut [], 0);
}

pub fn load_session() -> (Vec<Tab>, usize) {
    let mut tabs = Vec::new();
    let Some(data) = read_file(&(dir() + r"\session.bin")) else { return (tabs, 0) };
    let mut r = Reader(&data);
    if r.bytes(4) != Some(&MAGIC[..]) {
        return (tabs, 0);
    }
    let (Some(count), Some(current)) = (r.u32(), r.u32()) else { return (tabs, 0) };
    for _ in 0..count {
        let Some(tab) = read_tab(&mut r) else { break };
        if let Some(t) = tab {
            tabs.push(t);
        }
    }
    (tabs, current as usize)
}

/// Outer None: the data is damaged. Inner None: the file no longer exists.
fn read_tab(r: &mut Reader) -> Option<Option<Tab>> {
    let flags = r.u32()?;
    let enc = r.u32()?;
    let eol = r.u32()?;
    let caret = r.u32()?;
    let mtime = r.u64()?;
    let n = r.u32()? as usize;
    let path = String::from_utf8_lossy(r.bytes(n)?).into_owned();
    let n = r.u32()? as usize;
    let text: Vec<u16> = r.bytes(n.checked_mul(2)?)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let mut t = Tab::new();
    t.modified = flags & 1 != 0;
    t.markdown = flags & 2 != 0;
    t.formatted = flags & 4 != 0;
    t.encoding = Encoding::from_index(enc);
    t.eol = Eol::from_index(eol);
    t.caret = caret as i32;
    t.mtime = mtime;
    if !path.is_empty() {
        t.path = Some(path.clone());
    }
    if flags & 8 != 0 {
        t.pending = text;
    } else {
        // A saved file: read it again from disk.
        let Some(bytes) = read_file(&path) else { return Some(None) };
        let (text, enc, eol) = crate::doc::decode(&bytes);
        t.pending = text;
        t.encoding = enc;
        t.eol = eol;
        t.mtime = file_time(&path);
    }
    Some(Some(t))
}
