//! Drawing and input for one window. Everything is drawn from scratch each time something changes, and springs carry the motion.
use crate::{gfx::*, theme::*, Shared};
use std::{cell::RefCell, collections::HashMap, hash::{DefaultHasher, Hash, Hasher}, rc::Rc, sync::{Arc, atomic::{AtomicU64, Ordering}}};
use windows::{Win32::Graphics::{Direct2D::{Common::*, *}, DirectWrite::*, Dxgi::Common::*}, core::*};
use windows_numerics::{Matrix3x2, Vector2};

pub fn id(t: impl Hash) -> u64 { let mut h = DefaultHasher::new(); t.hash(&mut h); h.finish() }

#[derive(Clone, Copy, PartialEq, Debug, Default)] pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect { Rect { x, y, w, h } }
impl Rect {
    pub fn has(&self, p: (f32, f32)) -> bool { p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h }
    pub fn right(&self) -> f32 { self.x + self.w } pub fn bottom(&self) -> f32 { self.y + self.h } pub fn mid(&self) -> (f32, f32) { (self.x + self.w / 2., self.y + self.h / 2.) }
    pub fn inset(&self, x: f32, y: f32) -> Rect { rect(self.x + x, self.y + y, (self.w - 2. * x).max(0.), (self.h - 2. * y).max(0.)) }
    pub fn shift(&self, x: f32, y: f32) -> Rect { rect(self.x + x, self.y + y, self.w, self.h) }
    pub fn meet(&self, o: &Rect) -> Rect { let (x, y) = (self.x.max(o.x), self.y.max(o.y)); rect(x, y, (self.right().min(o.right()) - x).max(0.), (self.bottom().min(o.bottom()) - y).max(0.)) }
    fn d2(&self) -> D2D_RECT_F { D2D_RECT_F { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() } }
}

/// A picture that can move between threads; the GPU copy is made the first time it is drawn.
#[derive(Clone)] pub struct Pic { pub id: u64, pub w: u32, pub h: u32, pub bits: Arc<Vec<u8>>, pub tone: Color }
impl Pic {
    pub fn new(w: u32, h: u32, bits: Vec<u8>) -> Self {
        static N: AtomicU64 = AtomicU64::new(1); let (mut c, mut n) = ([0f32; 3], 0f32);      // its strongest colour, for light and shadows
        for p in bits.chunks_exact(4).step_by(7) { let (hi, lo) = (p[0].max(p[1]).max(p[2]) as f32, p[0].min(p[1]).min(p[2]) as f32); let k = (hi - lo) * p[3] as f32 / 255. + p[3] as f32 * 0.04; for i in 0..3 { c[i] += p[2 - i] as f32 * k; } n += k; }
        let top = c.iter().fold(1f32, |a, b| a.max(*b / n.max(1.))); let tone = if n < 1. { [0.6, 0.65, 0.7, 1.] } else { [c[0] / n / top, c[1] / n / top, c[2] / n / top, 1.] };
        Self { id: N.fetch_add(1, Ordering::Relaxed), w, h, bits: Arc::new(bits), tone }
    }
}

#[derive(Clone, Copy, Debug)] pub enum Ev { Down(u8), Up(u8), Double, Wheel(f32), Char(char), Key(u16), Leave }
#[derive(Clone)] pub struct Region { pub id: u64, pub rect: Rect, pub name: String, pub on: Option<bool> }
#[derive(Clone, Copy, Default)] pub struct Spring { pub at: f32, pub v: f32, pub seen: u64 }

/// What a window remembers between drawings.
#[derive(Default)] pub struct State {
    pub springs: HashMap<u64, Spring>, pub regions: Vec<Region>, pub active: Option<(u8, u64)>, pub press: (f32, f32), pub mouse: Option<(f32, f32)>, pub focus: u64, pub events: Vec<Ev>, pub frame: u64, pub scroll: HashMap<u64, f32>, pub born: f32, pub fresh: bool, pub tip: Option<(u64, f32)>, pub mods: (bool, bool, bool), pub held: Option<(bool, bool, bool)>, pub push: Option<u64>, pub light: Option<(f32, f32)>, pub text: HashMap<u64, crate::edit::Text>,
}

#[derive(Default, Clone, Copy)] pub struct Hit { pub over: bool, pub held: bool, pub click: bool, pub right: bool, pub middle: bool, pub double: bool, pub wheel: f32, pub pressed: bool, pub let_go: bool }

thread_local! { static PICS: RefCell<HashMap<u64, (ID2D1Bitmap1, u64)>> = RefCell::default(); static GEOS: RefCell<HashMap<&'static str, ID2D1Geometry>> = RefCell::default(); }

pub struct Ui<'a> {
    pub g: &'a Rc<Gfx>, pub dc: &'a ID2D1DeviceContext, pub brush: ID2D1SolidColorBrush, pub w: f32, pub h: f32, pub scale: f32, pub t: f32, pub dt: f32,
    pub st: &'a mut State, pub app: &'a mut Shared, pub panels: Vec<Panel>, pub regions: Vec<Region>, pub busy: bool, pub slow: bool, pub ink: Paint, pub th: &'static Theme, pub clip: Vec<Rect>, pub at: (f32, f32), pub alpha: f32, pub open: f32, pub org: (f32, f32), pub screen: usize, pub z: f32,
}

fn col(c: Color) -> D2D1_COLOR_F { D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] } }
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().collect() }
pub const LEFT: u8 = 0; pub const MID: u8 = 1; pub const RIGHT: u8 = 2;

impl<'a> Ui<'a> {
    // ---- motion ----

    /// Moves toward a target on a spring. Remembered by id, so it carries on from wherever it is.
    pub fn go(&mut self, key: impl Hash, to: f32, stiff: f32, damp: f32) -> f32 { let from = to; self.go_from(key, from, to, stiff, damp) }
    pub fn go_from(&mut self, key: impl Hash, from: f32, to: f32, stiff: f32, damp: f32) -> f32 {
        let k = id(key); let f = self.st.frame; let s = self.st.springs.entry(k).or_insert(Spring { at: from, v: 0., seen: f });
        if !self.app.motion { s.at = to; s.v = 0.; s.seen = f; return to; }
        if s.seen != f { let n = (self.dt / 0.004).ceil().max(1.); let h = self.dt / n; for _ in 0..n as i32 { s.v += (stiff * (to - s.at) - damp * s.v) * h; s.at += s.v * h; } s.seen = f; }
        if (to - s.at).abs() < 0.0015 * (1. + to.abs()).min(8.) && s.v.abs() < 0.02 * (1. + to.abs()).min(10.) { s.at = to; s.v = 0.; } else { self.busy = true; } s.at
    }
    pub fn soft(&mut self, key: impl Hash, on: bool) -> f32 { self.go((id(key), 0x50u8), on as u8 as f32, 420., 40.).clamp(0., 1.) }
    /// Time-based entrance: 0 to 1 with a small overshoot, staggered by `wait` seconds since the window opened.
    pub fn enter(&mut self, key: impl Hash, wait: f32) -> f32 { let on = self.t - self.st.born >= wait; if !on { self.busy = true; } let (a, b) = self.th.spring; self.go_from((id(key), 0x51u8), 0., on as u8 as f32, a, b) }

    // ---- where things are ----

    pub fn hit(&mut self, key: impl Hash, r: Rect, name: &str) -> Hit { let k = id(key); self.hit_id(k, r, name, None) }
    pub fn hit_id(&mut self, k: u64, r: Rect, name: &str, on: Option<bool>) -> Hit {
        let mut v = r.shift(self.at.0, self.at.1); if let Some(c) = self.clip.last() { v = v.meet(c); }
        if v.w > 0. && v.h > 0. { self.regions.push(Region { id: k, rect: v, name: name.into(), on }); }
        let top = self.st.mouse.and_then(|m| self.st.regions.iter().rev().find(|x| x.rect.has(m)).map(|x| x.id)); let over = top == Some(k) && self.st.active.is_none_or(|a| a.1 == k);
        let mut h = Hit { over, ..Default::default() };
        if self.st.push == Some(k) { self.st.push = None; h.click = true; }                  // pressed by a screen reader or a test
        for e in self.st.events.clone() {
            match e {
                Ev::Down(b) if over => { self.st.active = Some((b, k)); self.st.press = self.st.mouse.unwrap_or_default(); h.pressed = b == 0; }
                Ev::Up(b) => if self.st.active == Some((b, k)) { self.st.active = None; h.let_go = true; if top == Some(k) { match b { 0 => h.click = true, 1 => h.right = true, _ => h.middle = true } } },
                Ev::Double if over => h.double = true, Ev::Wheel(d) if over => h.wheel += d, _ => {}
            }
        }
        h.held = self.st.active == Some((0, k)); h
    }
    /// From this window's own units to the ones all windows share.
    pub fn out(&self, r: Rect) -> Rect { let z = self.z; rect(self.org.0 + r.x * z, self.org.1 + r.y * z, r.w * z, r.h * z) }
    pub fn mouse(&self) -> (f32, f32) { let m = self.st.mouse.unwrap_or((-999., -999.)); (m.0 - self.at.0, m.1 - self.at.1) }
    pub fn over(&self, r: Rect) -> bool { r.has(self.mouse()) }

    // ---- drawing ----

    fn paint(&self, c: Color) -> &ID2D1SolidColorBrush { unsafe { self.brush.SetColor(&col(fade(c, self.alpha))); } &self.brush }
    pub fn fill(&self, r: Rect, radius: f32, c: Color) { let b = self.paint(c); unsafe { if radius <= 0. { self.dc.FillRectangle(&r.d2(), b) } else { let q = radius.min(r.w / 2.).min(r.h / 2.); self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: q, radiusY: q }, b) } } }
    pub fn line_box(&self, r: Rect, radius: f32, c: Color, w: f32) { let b = self.paint(c); let q = radius.min(r.w / 2.).min(r.h / 2.); unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.inset(w / 2., w / 2.).d2(), radiusX: q, radiusY: q }, b, w, None) } }
    pub fn disc(&self, x: f32, y: f32, r: f32, c: Color) { let b = self.paint(c); unsafe { self.dc.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { x: x, y: y }, radiusX: r, radiusY: r }, b) } }
    pub fn line(&self, a: (f32, f32), z: (f32, f32), c: Color, w: f32) {
        let b = self.paint(c); unsafe { let f: ID2D1Factory1 = self.g.d2d.GetFactory().unwrap().cast().unwrap(); let st = f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES1 { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1., ..Default::default() }, None).ok(); self.dc.DrawLine(Vector2 { x: a.0, y: a.1 }, Vector2 { x: z.0, y: z.1 }, b, w, st.as_ref().map(|s| s.cast::<ID2D1StrokeStyle>().unwrap()).as_ref()) }
    }
    /// Light that fades out from the middle.
    pub fn glow(&self, x: f32, y: f32, rx: f32, ry: f32, c: Color) {
        if self.flat() { return; }
        unsafe {
            let c = fade(c, self.alpha); let s = |p: f32, a: f32| D2D1_GRADIENT_STOP { position: p, color: col(fade(c, a)) };
            let Ok(st) = self.dc.cast::<ID2D1RenderTarget>().unwrap().CreateGradientStopCollection(&[s(0., 1.), s(0.25, 0.62), s(0.55, 0.2), s(1., 0.)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            if let Ok(b) = self.dc.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: Vector2 { x: x, y: y }, radiusX: rx, radiusY: ry, ..Default::default() }, None, &st) { self.dc.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { x: x, y: y }, radiusX: rx, radiusY: ry }, &b); }
        }
    }
    pub fn blend(&self, r: Rect, radius: f32, a: Color, z: Color, angle: f32) {
        unsafe {
            let s = |p: f32, c: Color| D2D1_GRADIENT_STOP { position: p, color: col(fade(c, self.alpha)) }; let Ok(st) = self.dc.cast::<ID2D1RenderTarget>().unwrap().CreateGradientStopCollection(&[s(0., a), s(1., z)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let (m, (sn, cs)) = (r.mid(), angle.to_radians().sin_cos()); let l = (r.w * cs.abs() + r.h * sn.abs()) / 2.;
            if let Ok(b) = self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { x: m.0 - cs * l, y: m.1 - sn * l }, endPoint: Vector2 { x: m.0 + cs * l, y: m.1 + sn * l } }, None, &st) { let q = radius.min(r.w / 2.).min(r.h / 2.); self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: q, radiusY: q }, &b); }
        }
    }

    pub fn layout(&self, s: &str, face: u8, size: f32, w: f32, h: f32, wrap: bool) -> IDWriteTextLayout { unsafe { self.g.dw.CreateTextLayout(&wide(s), &self.g.format(face, size, wrap), w.max(0.), h.max(0.)).unwrap() } }
    pub fn measure(&self, s: &str, face: u8, size: f32) -> f32 { self.block(s, face, size, 9999., false).0 }
    pub fn block(&self, s: &str, face: u8, size: f32, w: f32, wrap: bool) -> (f32, f32) { let l = self.layout(s, face, size, w, 9999., wrap); let mut m = DWRITE_TEXT_METRICS::default(); unsafe { let _ = l.GetMetrics(&mut m); } (m.widthIncludingTrailingWhitespace.ceil(), m.height) }
    /// One line of text, centred up and down in its box, cut with dots when it doesn't fit.
    pub fn text(&self, s: &str, r: Rect, face: u8, size: f32, c: Color, align: u8) { self.put(s, r, face, size, c, align, false, true) }
    pub fn words(&self, s: &str, r: Rect, face: u8, size: f32, c: Color, align: u8) { self.put(s, r, face, size, c, align, true, false) }
    fn put(&self, s: &str, r: Rect, face: u8, size: f32, c: Color, align: u8, wrap: bool, middle: bool) {
        if s.is_empty() || r.w <= 0. { return; } let l = self.layout(s, face, size, r.w, r.h, wrap);
        unsafe {
            let _ = l.SetTextAlignment(match align { 1 => DWRITE_TEXT_ALIGNMENT_CENTER, 2 => DWRITE_TEXT_ALIGNMENT_TRAILING, _ => DWRITE_TEXT_ALIGNMENT_LEADING }); if middle { let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER); }
            self.dc.DrawTextLayout(Vector2 { x: r.x, y: r.y }, &l, self.paint(c), if wrap { D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT } else { D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT });
        }
    }
    pub fn icon(&self, ch: &str, r: Rect, size: f32, c: Color) { self.text(ch, r, 3, size, c, 1) }
    pub fn pic(&self, p: &Pic, r: Rect, a: f32) { self.pic_round(p, r, 0., a, false) }
    /// `cover` fills the box and crops; otherwise the picture is stretched to it.
    pub fn pic_round(&self, p: &Pic, r: Rect, radius: f32, a: f32, cover: bool) {
        let f = self.st.frame; let Some(b) = PICS.with(|m| {
            let mut m = m.borrow_mut(); if let Some(x) = m.get_mut(&p.id) { x.1 = f; return Some(x.0.clone()); }
            if m.len() > 700 { m.clear(); }
            let b = unsafe { self.dc.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, Some(p.bits.as_ptr() as _), p.w * 4, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96., ..Default::default() }) }.ok()?;
            m.insert(p.id, (b.clone(), f)); Some(b)
        }) else { return };
        unsafe {
            if radius > 0. || cover {
                let k = if cover { (r.w / p.w as f32).max(r.h / p.h as f32) } else { r.w / p.w as f32 }; let (w, h) = (p.w as f32 * k, p.h as f32 * k); let m = Matrix3x2 { m11: k, m12: 0., m21: 0., m22: if cover { k } else { r.h / p.h as f32 }, m31: r.x + (r.w - w) / 2., m32: r.y + if cover { (r.h - h) / 2. } else { 0. } };
                if let Ok(br) = self.dc.CreateBitmapBrush(&b, Some(&D2D1_BITMAP_BRUSH_PROPERTIES1 { interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, ..Default::default() }), None) { br.SetTransform(&m); br.SetOpacity(a * self.alpha); let q = radius.min(r.w / 2.); self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: q, radiusY: q }, &br); }
            } else { self.dc.DrawBitmap(&b, Some(&r.d2()), a * self.alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None); }
        }
    }
    /// Shapes written the way SVG writes them (M L C Z, upper case only).
    pub fn shape(&self, d: &'static str, x: f32, y: f32, k: f32, c: Color, stroke: f32) {
        let Some(g) = GEOS.with(|m| { let mut m = m.borrow_mut(); if let Some(g) = m.get(d) { return Some(g.clone()); } let g = path(self.g, d).ok()?; m.insert(d, g.clone()); Some(g) }) else { return };
        unsafe {
            let mut old = Matrix3x2::default(); self.dc.GetTransform(&mut old); self.dc.SetTransform(&(Matrix3x2 { m11: k, m12: 0., m21: 0., m22: k, m31: x, m32: y } * old)); let b = self.paint(c).clone();
            if stroke > 0. { let f: ID2D1Factory1 = self.g.d2d.GetFactory().unwrap().cast().unwrap(); let st = f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES1 { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1., ..Default::default() }, None).ok(); self.dc.DrawGeometry(&g, &b, stroke, st.as_ref().map(|s| s.cast::<ID2D1StrokeStyle>().unwrap()).as_ref()) } else { self.dc.FillGeometry(&g, &b, None) }
            self.dc.SetTransform(&old);
        }
    }

    pub fn with_clip(&mut self, r: Rect, f: impl FnOnce(&mut Self)) {
        let mut c = r.shift(self.at.0, self.at.1); if let Some(o) = self.clip.last() { c = c.meet(o); } self.clip.push(c);
        unsafe { self.dc.PushAxisAlignedClip(&r.d2(), D2D1_ANTIALIAS_MODE_ALIASED); } f(self); unsafe { self.dc.PopAxisAlignedClip(); } self.clip.pop();
    }
    /// Draws a part shifted, scaled about its middle and faded. Hits follow the shift.
    pub fn with_move(&mut self, dx: f32, dy: f32, k: f32, about: (f32, f32), a: f32, f: impl FnOnce(&mut Self)) {
        unsafe {
            let mut old = Matrix3x2::default(); self.dc.GetTransform(&mut old); self.dc.SetTransform(&(Matrix3x2 { m11: k, m12: 0., m21: 0., m22: k, m31: about.0 * (1. - k) + dx, m32: about.1 * (1. - k) + dy } * old));
            let (was, al) = (self.at, self.alpha); self.at = (was.0 + dx, was.1 + dy); self.alpha = al * a.clamp(0., 1.); f(self); self.at = was; self.alpha = al; self.dc.SetTransform(&old);
        }
    }

    // ---- glass ----

    /// Adds a sheet of the theme's glass under everything drawn.
    pub fn glass(&mut self, r: Rect, radius: f32, live: bool, tune: impl FnOnce(&mut Panel)) {
        let s = self.scale; let q = r.shift(self.at.0, self.at.1); let mut p = self.th.panel(&self.ink, [q.x * s, q.y * s, q.right() * s, q.bottom() * s], radius * s, live);
        p.lens *= s; p.bend *= s; p.shadow *= s; p.alpha = self.alpha; let m = self.st.light.or(self.st.mouse); let near = m.is_some_and(|m| q.inset(-60., -60.).has(m));
        p.glow = self.go(("glow", self.panels.len()), near as u8 as f32, 120., 20.).clamp(0., 1.) * 0.85; if let Some(m) = m { self.st.scroll.insert(1, m.0); self.st.scroll.insert(2, m.1); }
        p.light = [self.st.scroll.get(&1).copied().unwrap_or(-999.) * s, self.st.scroll.get(&2).copied().unwrap_or(-999.) * s]; tune(&mut p); self.panels.push(p);
    }

    // ---- small controls ----

    /// The theme with no light, no shadow and square corners.
    pub fn flat(&self) -> bool { self.th.stuff.tint >= 1. }
    pub fn wash(&self, a: f32) -> Color { if self.ink.light > 0.5 { [0., 0., 0., a * 0.8] } else { [1., 1., 1., a] } }
    /// A flat button. The highlight swells in from the middle.
    pub fn button(&mut self, key: impl Hash, r: Rect, name: &str, on: bool) -> Hit {
        let k = id(key); let h = self.hit_id(k, r, name, Some(on)); let a = self.soft((k, 1), h.over); let d = self.go((k, 2), h.held as u8 as f32, 900., 45.); let o = self.soft((k, 3), on);
        let v = (a * 0.10 + d * 0.07 + o * 0.12).max(0.); if v > 0.004 { let g = (1. - a.max(o)) * 5. + d * 1.5; let c = self.wash(v); self.fill(r.inset(g, g * 0.6), self.th.r(11.), c); }
        if h.over && !name.is_empty() { self.tip(k, r, name); } h
    }
    pub fn tip(&mut self, k: u64, r: Rect, name: &str) { let since = match self.st.tip { Some((q, t)) if q == k => t, _ => { self.st.tip = Some((k, self.t)); self.t } }; let q = self.out(r.shift(self.at.0, self.at.1)); self.app.want_tip(name, q, since, self.t); }
    pub fn glyph(&mut self, key: impl Hash, r: Rect, ch: &str, size: f32, name: &str, on: bool) -> bool { let k = id(key); let h = self.button(k, r, name, on); let p = self.go((k, 4), if h.held { 0.86 } else if h.over { 1.08 } else { 1. }, 700., 22.); let c = self.ink.ink; let m = r.mid(); self.with_move(0., 0., p, m, 1., |u| u.icon(ch, r, size, c)); h.click }
    /// Was this control pressed by a screen reader or a test, without the mouse?
    pub fn pushed(&mut self, k: u64) -> bool { if self.st.push == Some(k) { self.st.push = None; true } else { false } }
    /// A click on a spot that is only there for screen readers and tests; the mouse is handled elsewhere.
    pub fn hit_name(&mut self, key: impl Hash, r: Rect, name: &str) -> bool { let k = id(key); self.regions.insert(0, Region { id: k, rect: r.shift(self.at.0, self.at.1), name: name.into(), on: None }); self.pushed(k) }
    pub fn pill(&mut self, key: impl Hash, r: Rect, label: &str) -> bool { let k = id(key); let h = self.hit_id(k, r, label, None); let v = self.soft((k, 1), h.over); let d = self.go((k, 2), h.held as u8 as f32, 900., 34.); let q = self.th.r(12.); let c = self.ink.ink; self.with_move(0., 0., 1. - 0.03 * d, r.mid(), 1., |u| { u.fill(r, q, u.wash(0.11 + 0.08 * v)); if u.th.stuff.tint >= 1. { crate::bar::bevel(u, r, d < 0.5); } else { u.line_box(r, q, fade(u.ink.edge, 0.7), 1.); } u.text(label, r, 0, 13.5, c, MID); }); h.click }
    /// The one button that matters most.
    pub fn strong(&mut self, key: impl Hash, r: Rect, label: &str) -> bool { let k = id(key); let h = self.hit_id(k, r, label, None); let v = self.soft((k, 1), h.over); let d = self.go((k, 2), h.held as u8 as f32, 900., 34.); let q = self.th.r(12.); let (a, c) = (self.ink.accent, self.ink.on_accent()); if v > 0.02 && self.th.stuff.bend > 0. { self.glow(r.mid().0, r.bottom(), r.w * 0.6, 24., fade(a, 0.4 * v)); } self.with_move(0., 0., 1. - 0.03 * d, r.mid(), 1., |u| { u.fill(r, q, mix(a, [1.; 4], 0.1 * v)); u.text(label, r, 1, 13.5, c, MID); }); h.click }
    pub fn switch(&mut self, key: impl Hash, x: f32, y: f32, on: bool, name: &str) -> bool {
        let r = rect(x, y, 46., 26.); let k = id(key); let h = self.hit_id(k, r, name, Some(on)); let v = self.go((k, 1), on as u8 as f32, 420., 26.); let st = self.go((k, 2), h.held as u8 as f32, 600., 36.);
        let q = self.th.r(13.); self.fill(r, q, self.wash(0.18)); self.fill(r, q, fade(self.ink.accent, v.clamp(0., 1.))); let w = 18. + st * 5.; let kx = r.x + 4. + v * 20. - st * 5. * v; let ink = mix([1.; 4], self.ink.on_accent(), v.clamp(0., 1.)); self.fill(rect(kx, r.y + 4., w, 18.), self.th.r(9.), ink); h.click
    }
    /// Press anywhere on it and keep dragging. Returns the new value while it changes.
    pub fn slider(&mut self, key: impl Hash, r: Rect, v: f32, name: &str, dim: f32) -> Option<f32> { let c = self.ink.accent; self.slider_in(key, r, v, name, dim, c, 6.) }
    pub fn slider_in(&mut self, key: impl Hash, r: Rect, v: f32, name: &str, dim: f32, tone: Color, thick: f32) -> Option<f32> {
        let k = id(key); let h = self.hit_id(k, r, name, None); let a = self.soft((k, 1), h.over || h.held); let th = thick + a * 3.; let q = self.th.r(th); let mut out = None;
        if h.held { let n = ((self.mouse().0 - r.x - 9.) / (r.w - 18.)).clamp(0., 1.); if (n - v).abs() > 0.001 { out = Some(n); } } if h.wheel != 0. { out = Some((v + h.wheel * 0.02).clamp(0., 1.)); }
        let s = self.go((k, 2), out.unwrap_or(v), 900., 58.).clamp(0., 1.); let y = r.mid().1; let x = r.x + 9. + s * (r.w - 18.); let c = fade(tone, dim);
        if self.flat() { let t = rect(r.x, y - 4., r.w, 8.); self.fill(t, 0., [1., 1., 1., 0.55]); self.fill(rect(r.x, y - 4., x - r.x, 8.), 0., c); crate::bar::bevel(self, t, false); let k = rect(x - 5.5, y - 10., 11., 20.); self.fill(k, 0., [0.776, 0.776, 0.776, 1.]); crate::bar::bevel(self, k, true); return out; }
        self.fill(rect(r.x, y - th / 2., r.w, th), q, self.wash(0.16)); self.blend(rect(r.x, y - th / 2., x - r.x, th), q, fade(mix(tone, self.ink.glass, 0.25), dim), mix(c, [1., 1., 1., c[3]], 0.12), 0.); if a > 0.02 { self.glow(x, y, 24., 24., fade(c, 0.35 * a)); }
        let kr = 5. + thick / 2. + a * 1.5; self.glow(x, y + 1.5, kr * 1.7, kr * 1.7, [0., 0., 0., 0.35 * dim]); self.fill(rect(x - kr, y - kr, kr * 2., kr * 2.), kr, mix(c, [1., 1., 1., c[3]], 0.86)); out
    }
    /// A scrolling box. Returns nothing; `inner` says how tall its content is.
    pub fn scroll(&mut self, key: impl Hash, r: Rect, inner: f32, f: impl FnOnce(&mut Self, f32)) {
        let k = id(key); let most = (inner - r.h).max(0.); let v = r.shift(self.at.0, self.at.1); let over = self.st.mouse.is_some_and(|m| v.has(m)); let mut to = self.st.scroll.get(&k).copied().unwrap_or(0.);
        if over && most > 0. { for e in &self.st.events { if let Ev::Wheel(d) = e { to -= d * 64.; } } } to = to.clamp(0., most); self.st.scroll.insert(k, to); let y = self.go((k, 1), to, 300., 34.).clamp(-20., most + 20.);
        self.with_clip(r, |u| f(u, r.y - y)); if most > 0. { let a = self.soft((k, 2), over); let hh = (r.h * r.h / inner).max(24.); let c = self.wash(0.10 + 0.2 * a); self.fill(rect(r.right() - 5., r.y + y / most * (r.h - hh), 3.5, hh), 2., c); }
    }
}

fn path(g: &Gfx, d: &str) -> Result<ID2D1Geometry> {
    unsafe {
        let p = g.d2d.GetFactory()?.CreatePathGeometry()?; let s = p.Open()?; let mut n = vec![]; let mut c = ' '; let mut open = false; let v = |x: f32, y: f32| Vector2 { x: x, y: y };
        let mut run = |c: char, n: &mut Vec<f32>, open: &mut bool| match (c, n.len()) {
            ('M', 2) => { if *open { s.EndFigure(D2D1_FIGURE_END_OPEN); } s.BeginFigure(v(n[0], n[1]), D2D1_FIGURE_BEGIN_FILLED); *open = true; n.clear(); }
            ('L', 2) => { s.AddLine(v(n[0], n[1])); n.clear(); } ('C', 6) => { s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(n[0], n[1]), point2: v(n[2], n[3]), point3: v(n[4], n[5]) }); n.clear(); } _ => {}
        };
        for w in d.replace(',', " ").split_whitespace() {
            let mut w = w; if let Some(f) = w.chars().next().filter(|f| f.is_ascii_alphabetic()) { c = f; n.clear(); w = &w[1..]; if c == 'Z' { s.EndFigure(D2D1_FIGURE_END_CLOSED); open = false; } }
            if !w.is_empty() { n.push(w.parse::<f32>().unwrap_or(0.)); run(c, &mut n, &mut open); }
        }
        if open { s.EndFigure(D2D1_FIGURE_END_OPEN); } s.Close()?; p.cast()
    }
}
