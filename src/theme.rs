//! A theme is the shape of the whole desktop: where things sit, what they are made of and how they move.
//! A look is only its colours. Any look works with any theme.
use crate::gfx::{Color, Panel, rgba};

#[derive(Clone, Copy, PartialEq, Debug)] pub enum Side { Bottom, Left }
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Bar { Islands, Strip, Clear, Centered, Block }
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Mark { Glow, Dot, Pill, Neon, Block }

/// What panels are made of.
#[derive(Clone, Copy, Debug)] pub struct Stuff { pub bend: f32, pub lens: f32, pub blur: f32, pub tint: f32, pub edge: f32, pub grain: f32, pub shadow: f32, pub rim: f32 }

#[derive(Clone, Copy, Debug)] pub struct Theme {
    pub name: &'static str, pub note: &'static str, pub side: Side, pub bar: Bar, pub mark: Mark, pub bar_h: f32, pub round: f32, pub float: f32,
    pub stuff: Stuff, pub grow: f32, pub reach: f32, pub spring: (f32, f32), pub tile: f32, pub own: Option<Look>,
}
const S: Stuff = Stuff { bend: 22., lens: 16., blur: 3.6, tint: 0.46, edge: 0.85, grain: 0.03, shadow: 26., rim: 0. };

pub const THEMES: [Theme; 6] = [
    Theme { name: "Harbor", note: "Deep glass, lantern light and a dock that glows under your apps", side: Side::Bottom, bar: Bar::Islands, mark: Mark::Glow, bar_h: 38., round: 1., float: 10., stuff: S, grow: 1.62, reach: 165., spring: (260., 21.), tile: 0., own: None },
    Theme { name: "Liquid Glass", note: "Clear glass that bends the wallpaper behind it", side: Side::Bottom, bar: Bar::Islands, mark: Mark::Dot, bar_h: 40., round: 1.35, float: 12., stuff: Stuff { bend: 120., lens: 46., blur: 0.25, tint: 0.12, edge: 1.45, grain: 0., shadow: 30., rim: 0. }, grow: 1.7, reach: 180., spring: (210., 15.), tile: 0., own: None },
    Theme { name: "Mac-style", note: "A clear menu bar and a frosted dock", side: Side::Bottom, bar: Bar::Clear, mark: Mark::Dot, bar_h: 30., round: 1.1, float: 6., stuff: Stuff { bend: 14., lens: 10., blur: 4.6, tint: 0.30, edge: 0.7, grain: 0.012, shadow: 22., rim: 0. }, grow: 1.9, reach: 170., spring: (320., 30.), tile: 0., own: None },
    Theme { name: "Linux-style", note: "A solid top bar with the clock in the middle and a dock down the left", side: Side::Left, bar: Bar::Centered, mark: Mark::Pill, bar_h: 32., round: 0.75, float: 0., stuff: Stuff { bend: 0., lens: 1., blur: 5., tint: 0.90, edge: 0.18, grain: 0., shadow: 14., rim: 0. }, grow: 1., reach: 1., spring: (420., 40.), tile: 0., own: Some(LOOKS[6]) },
    Theme { name: "Neon", note: "Dark panels with bright tube edges", side: Side::Bottom, bar: Bar::Strip, mark: Mark::Neon, bar_h: 34., round: 0.45, float: 10., stuff: Stuff { bend: 8., lens: 7., blur: 3., tint: 0.74, edge: 0.5, grain: 0.05, shadow: 34., rim: 0.95 }, grow: 1.5, reach: 150., spring: (380., 22.), tile: 0., own: Some(LOOKS[7]) },
    Theme { name: "Retro", note: "Flat grey panels, square corners, no fuss", side: Side::Bottom, bar: Bar::Block, mark: Mark::Block, bar_h: 32., round: 0., float: 0., stuff: Stuff { bend: 0., lens: 1., blur: 0., tint: 1., edge: 0., grain: 0., shadow: 0., rim: 0. }, grow: 1., reach: 1., spring: (900., 60.), tile: 0., own: Some(LOOKS[8]) },
];
pub fn theme(n: &str) -> &'static Theme { THEMES.iter().find(|t| t.name == n).unwrap_or(&THEMES[0]) }

/// Colours. No accent means "use the Windows accent colour".
#[derive(Clone, Copy, Debug)] pub struct Look { pub name: &'static str, pub glass: u32, pub ink: u32, pub dim: u32, pub edge: u32, pub accent: Option<u32>, pub light: bool,
    /// The scene behind it all: the top of the sky, the horizon, and the lights.
    pub sky: [u32; 3] }
const fn look(name: &'static str, glass: u32, ink: u32, dim: u32, edge: u32, accent: Option<u32>, light: bool, high: u32, dusk: u32, lamp: u32) -> Look { Look { name, glass, ink, dim, edge, accent, light, sky: [high, dusk, lamp] } }
pub const LOOKS: [Look; 9] = [
    look("Harbor", 0xE014181F, 0xFFF2F4F7, 0xFFA9B1BD, 0x2EFFFFFF, None, false, 0xFF0A1734, 0xFF7A6A9E, 0xFFFFB662), look("Blueprint", 0xE8102A52, 0xFFEAF3FF, 0xFF9DB8DC, 0x4D9CC8FF, Some(0xFFFFD166), false, 0xFF06183C, 0xFF2F7CC8, 0xFFFFD166),
    look("Ember", 0xE8331510, 0xFFFFF0E8, 0xFFD3A797, 0x40FFB08A, Some(0xFFFF8A4C), false, 0xFF1C0F30, 0xFFC4472C, 0xFFFFC26A), look("Moss", 0xE8152E22, 0xFFEDF7EE, 0xFF9FBFA8, 0x3DA8E0B4, Some(0xFF8EDB8A), false, 0xFF07202B, 0xFF4E8F63, 0xFFFFDB8C),
    look("Plum", 0xE82D1540, 0xFFF8EEFF, 0xFFC0A2D3, 0x42D9A8FF, Some(0xFFF08BD0), false, 0xFF180B38, 0xFFB5527F, 0xFFFFB57C), look("Paper", 0xF2F4F2EE, 0xFF22262C, 0xFF626A75, 0x2E22262C, Some(0xFFC2412D), true, 0xFFB4C8DC, 0xFFF7D2B8, 0xFFEE8A44),
    look("Graphite", 0xFF242428, 0xFFFFFFFF, 0xFFB4B4BA, 0x24FFFFFF, Some(0xFFE9683A), false, 0xFF171226, 0xFF94424A, 0xFFFFA45E), look("Midnight", 0xE80B0820, 0xFFF1EDFF, 0xFFA79BD6, 0x5538E1FF, Some(0xFF2FE6FF), false, 0xFF0B0630, 0xFFC4309C, 0xFFFF62CC),
    look("Putty", 0xFFC6C6C6, 0xFF000000, 0xFF4A4A4A, 0xFF808080, Some(0xFF00007B), true, 0xFF4F9C9C, 0xFFD8D6C6, 0xFFF0B24A),
];
pub fn look_named(n: &str) -> &'static Look { LOOKS.iter().find(|l| l.name == n).unwrap_or(&LOOKS[0]) }

#[derive(Clone, Copy, PartialEq, Debug)] pub struct Paint { pub glass: Color, pub ink: Color, pub dim: Color, pub edge: Color, pub accent: Color, pub light: f32, pub high: Color, pub dusk: Color, pub lamp: Color }
impl Paint {
    pub fn of(l: &Look, windows: u32) -> Self { Self { glass: rgba(l.glass), ink: rgba(l.ink), dim: rgba(l.dim), edge: rgba(l.edge), accent: l.accent.map(rgba).unwrap_or_else(|| readable(windows)), light: l.light as u8 as f32, high: rgba(l.sky[0]), dusk: rgba(l.sky[1]), lamp: rgba(l.sky[2]) } }
    pub fn toward(&mut self, to: &Paint, k: f32) -> bool {
        if self == to { return false; } let m = crate::gfx::mix; let near = |a: &Color, b: &Color| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.003);
        *self = Paint { glass: m(self.glass, to.glass, k), ink: m(self.ink, to.ink, k), dim: m(self.dim, to.dim, k), edge: m(self.edge, to.edge, k), accent: m(self.accent, to.accent, k), light: self.light + (to.light - self.light) * k, high: m(self.high, to.high, k), dusk: m(self.dusk, to.dusk, k), lamp: m(self.lamp, to.lamp, k) };
        if near(&self.glass, &to.glass) && near(&self.ink, &to.ink) && near(&self.accent, &to.accent) && near(&self.dusk, &to.dusk) { *self = *to; } true
    }
    /// Black or white, whichever reads on the accent.
    pub fn on_accent(&self) -> Color { let a = self.accent; if a[0] * 0.299 + a[1] * 0.587 + a[2] * 0.114 > 0.55 { [0.05, 0.05, 0.07, 1.] } else { [1.; 4] } }
}
fn readable(c: u32) -> Color { let mut c = rgba(c | 0xFF000000); for _ in 0..12 { if c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722 >= 150. / 255. { break; } for v in &mut c[..3] { *v += (1. - *v) * 0.15; } } c }

impl Theme {
    pub fn r(&self, r: f32) -> f32 { r * self.round }
    /// A panel of this theme's material. `live` panels sit on the wallpaper and can bend it; the others open over your windows.
    pub fn panel(&self, p: &Paint, rect: [f32; 4], radius: f32, live: bool) -> Panel {
        let s = &self.stuff; let mut tint = p.glass; let light = p.light;
        tint[3] = if live { (s.tint + light * (1. - s.tint) * 0.6).min(1.) } else if s.tint >= 0.9 { 1. } else { (0.52 + s.tint * 0.5 + light * 0.12).min(0.94) };
        Panel { rect, tint, radius: self.r(radius), bend: s.bend, blur: if live { s.blur } else { 4. }, edge: s.edge * (1. - light * 0.25), light: [-9999.; 2], glow: 0., shadow: s.shadow, accent: [p.accent[0], p.accent[1], p.accent[2], s.rim], accent2: p.lamp, alpha: 1., lens: s.lens, live: live as u8 as f32, grain: s.grain }
    }
}
