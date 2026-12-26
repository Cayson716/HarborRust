//! A text box: typing, selecting, copy and paste. Used by the launcher, notes, settings and the ask bar.
use crate::{ui::*, gfx::*};
use windows::{Win32::{Foundation::*, Graphics::{Direct2D::*, DirectWrite::*}, System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT}}, core::*};
use windows_numerics::Vector2;

#[derive(Default, Clone)] pub struct Text { pub s: Vec<char>, pub at: usize, pub from: usize, pub blink: f32, pub off: f32, drag: bool }
impl Text {
    pub fn get(&self) -> String { self.s.iter().collect() } pub fn set(&mut self, s: &str) { self.s = s.chars().collect(); self.at = self.s.len(); self.from = self.at; }
    fn sel(&self) -> (usize, usize) { (self.at.min(self.from), self.at.max(self.from)) }
    fn cut(&mut self) -> bool { let (a, z) = self.sel(); if a == z { return false; } self.s.drain(a..z); self.at = a; self.from = a; true }
    fn put(&mut self, s: &str) { self.cut(); for c in s.chars() { self.s.insert(self.at, c); self.at += 1; } self.from = self.at; }
    fn word(&self, back: bool) -> usize { let mut i = self.at; if back { while i > 0 && self.s[i - 1].is_whitespace() { i -= 1; } while i > 0 && !self.s[i - 1].is_whitespace() { i -= 1; } } else { while i < self.s.len() && !self.s[i].is_whitespace() { i += 1; } while i < self.s.len() && self.s[i].is_whitespace() { i += 1; } } i }
}
pub fn copy(s: &str) { unsafe { if OpenClipboard(None).is_ok() { let _ = EmptyClipboard(); let v: Vec<u16> = s.encode_utf16().chain([0]).collect(); if let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, v.len() * 2) { let p = GlobalLock(m) as *mut u16; std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len()); let _ = GlobalUnlock(m); let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(m.0))); } let _ = CloseClipboard(); } } }
pub fn paste() -> String { unsafe { if OpenClipboard(None).is_err() { return String::new(); } let s = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().map(|h| { let g = HGLOBAL(h.0); let p = GlobalLock(g) as *const u16; let s = if p.is_null() { String::new() } else { PCWSTR(p).to_string().unwrap_or_default() }; let _ = GlobalUnlock(g); s }).unwrap_or_default(); let _ = CloseClipboard(); s } }

#[derive(Default)] pub struct Typed { pub changed: bool, pub enter: bool, pub keys: Vec<u16> }
impl Ui<'_> {
    /// `many`: several lines. Enter is reported, not typed, unless `many` is set (Shift+Enter always makes a line when `many`).
    pub fn input(&mut self, key: &str, r: Rect, hint: &str, size: f32, many: bool, enter_sends: bool) -> Typed {
        let k = id(key); let mut out = Typed::default(); let name = if hint.is_empty() { key } else { hint }; let h = self.hit_id(k, r, name, None); if h.pressed { self.st.focus = k; }
        let mut t = self.st.text.remove(&k).unwrap_or_default(); let focus = self.st.focus == k; let (ctrl, shift, _) = self.st.mods; let was = t.s.clone(); let old = t.at;
        if focus { for e in self.st.events.clone() { match e {
            Ev::Char(c) if c >= ' ' && c != '\u{7f}' => t.put(&c.to_string()),
            Ev::Key(v) => match v {
                8 => { if !t.cut() && t.at > 0 { let a = if ctrl { t.word(true) } else { t.at - 1 }; t.from = a; t.cut(); } } 0x2E => { if !t.cut() && t.at < t.s.len() { let z = if ctrl { t.word(false) } else { t.at + 1 }; t.from = z; t.cut(); } }
                0x25 => { t.at = if ctrl { t.word(true) } else if t.at != t.from && !shift { t.sel().0 } else { t.at.saturating_sub(1) }; if !shift { t.from = t.at; } } 0x27 => { t.at = if ctrl { t.word(false) } else if t.at != t.from && !shift { t.sel().1 } else { (t.at + 1).min(t.s.len()) }; if !shift { t.from = t.at; } }
                0x24 => { t.at = if many { t.s[..t.at].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1) } else { 0 }; if !shift { t.from = t.at; } } 0x23 => { t.at = if many { t.s[t.at..].iter().position(|c| *c == '\n').map_or(t.s.len(), |i| i + t.at) } else { t.s.len() }; if !shift { t.from = t.at; } }
                0x41 if ctrl => { t.from = 0; t.at = t.s.len(); } 0x43 | 0x58 if ctrl => { let (a, z) = t.sel(); if a < z { copy(&t.s[a..z].iter().collect::<String>()); if v == 0x58 { t.cut(); } } }
                0x56 if ctrl => { let p = paste().replace("\r\n", "\n").replace('\r', "\n"); t.put(&if many { p } else { p.replace('\n', " ") }); }
                13 => if many && (!enter_sends || shift) { t.put("\n") } else { out.enter = true }, 0x26 | 0x28 if many => out.keys.push(v), v => out.keys.push(v),
            }, _ => {} } } }
        let s = t.get(); let l = self.layout(&s, 0, size, if many { r.w } else { 99999. }, 99999., many); let u16_at = |n: usize| t.s[..n.min(t.s.len())].iter().map(|c| c.len_utf16()).sum::<usize>() as u32;
        let spot = |n: usize| { let (mut x, mut y, mut m) = (0., 0., DWRITE_HIT_TEST_METRICS::default()); unsafe { let _ = l.HitTestTextPosition(u16_at(n), false, &mut x, &mut y, &mut m); } (x, y, m.height) };
        let chars = |l: &IDWriteTextLayout, x: f32, y: f32, t: &Text| { let (mut a, mut b, mut m) = (BOOL::default(), BOOL::default(), DWRITE_HIT_TEST_METRICS::default()); unsafe { let _ = l.HitTestPoint(x, y, &mut a, &mut b, &mut m); } let goal = m.textPosition + if a.as_bool() { m.length } else { 0 }; let mut n = 0u32; t.s.iter().position(|c| { let y = n >= goal; n += c.len_utf16() as u32; y }).unwrap_or(t.s.len()) };
        let mut cm = DWRITE_TEXT_METRICS::default(); unsafe { let _ = l.GetMetrics(&mut cm); } let line = size * 1.36; let ty = if many { r.y } else { r.y + (r.h - cm.height) / 2. };
        if many && focus { for v in out.keys.clone() { if v == 0x26 || v == 0x28 { let c = spot(t.at); let to = chars(&l, c.0, c.1 + if v == 0x26 { -line * 0.5 } else { c.2 + line * 0.5 }, &t); t.at = to; if !shift { t.from = to; } } } }
        let m = self.mouse(); if h.pressed || h.held && t.drag { let to = chars(&l, m.0 - r.x + if many { 0. } else { t.off }, m.1 - ty + if many { t.off } else { 0. }, &t); t.at = to; if h.pressed && !shift { t.from = to; } t.drag = true; } if !h.held && !h.pressed { t.drag = false; } if h.double { t.from = 0; t.at = t.s.len(); }
        let c = spot(t.at); if many { if h.wheel != 0. { t.off -= h.wheel * 48.; } if t.at != old || t.s != was { t.off = t.off.min(c.1).max(c.1 + c.2 - r.h); } t.off = t.off.clamp(0., (cm.height - r.h).max(0.)); } else { t.off = t.off.min(c.0 - 4.).max(c.0 - r.w + 4.).max(0.); }
        if t.at != old || t.s != was || h.pressed { t.blink = self.t; } let (ox, oy) = if many { (r.x, r.y - t.off) } else { (r.x - t.off, ty) }; let ink = self.ink; let (a, z) = t.sel(); let on = focus && (self.t - t.blink) % 1.1 < 0.6;
        self.with_clip(rect(r.x - 1., r.y, r.w + 2., r.h), |u| {
            if a < z { let mut b = vec![DWRITE_HIT_TEST_METRICS::default(); 64]; let mut n = 0; unsafe { let _ = l.HitTestTextRange(u16_at(a), u16_at(z) - u16_at(a), ox, oy, Some(&mut b), &mut n); } for q in b.iter().take(n as usize) { u.fill(rect(q.left, q.top, q.width.max(3.), q.height), 3., fade(ink.accent, 0.34)); } }
            if t.s.is_empty() { u.text(hint, if many { rect(r.x, r.y, r.w, line) } else { r }, 0, size, fade(ink.dim, 0.85), LEFT); } else { unsafe { u.brush.SetColor(&windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: ink.ink[0], g: ink.ink[1], b: ink.ink[2], a: u.alpha }); u.dc.DrawTextLayout(Vector2 { x: ox, y: oy }, &l, &u.brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT); } }
            if on { let hh = if c.2 > 0. { c.2 } else { line }; u.fill(rect(ox + c.0 - 0.8, oy + c.1 + 1., 1.8, hh - 2.), 1., ink.accent); }
        });
        if focus { self.app.blink = true; } out.changed = t.s != was; self.st.text.insert(k, t); out
    }
    pub fn text_of(&self, key: &str) -> String { self.st.text.get(&id(key)).map(|t| t.get()).unwrap_or_default() }
    pub fn set_text(&mut self, key: &str, s: &str) { self.st.text.entry(id(key)).or_default().set(s); }
}
