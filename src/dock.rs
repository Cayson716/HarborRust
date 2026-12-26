//! The dock: your pinned and running apps on a sheet of glass, moving on real springs.
use crate::{Core, Shared, View, data_dir, gfx::*, menu::{self, item, sep}, set::Settings, sys::{self, AppEntry, Win}, theme::*, ui::*};
use std::path::Path;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Tile { pub app: Option<AppEntry>, key: u64, hop: f32 }
/// How the dock stands on one screen.
#[derive(Default)] struct Spot { hidden: bool, over: bool, plate: Rect, drag: bool, hold: f32, label: (String, f32, f32), mids: Vec<f32> }
#[derive(Default)] pub struct Dock { pub tiles: Vec<Tile>, last: isize, wins: Vec<isize>, next: u64, at: Vec<Spot> }
const PAD: f32 = 12.; const HEAD: f32 = 10.; const FOOT: f32 = 14.; pub const EDGE: f32 = 10.;

impl Dock {
    pub fn fit(&mut self, n: usize) { self.at.resize_with(n.max(1), Default::default); }
    fn dragged(&self) -> bool { self.at.iter().any(|a| a.drag) }
    fn add(&mut self, a: Option<AppEntry>) { self.next += 1; self.tiles.push(Tile { app: a, key: self.next, hop: -9. }); }
    pub fn load(&mut self, s: &mut Settings) {
        self.add(None); let dir = data_dir().join("pins");
        if s.pins.is_none() { let mut l = vec![]; let from = Path::new(&std::env::var("APPDATA").unwrap_or_default()).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"); if let Ok(d) = std::fs::read_dir(from) { for f in d.flatten().filter(|f| f.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))) { let _ = std::fs::copy(f.path(), dir.join(f.file_name())); l.push(f.file_name().to_string_lossy().into_owned()); } } s.pins = Some(l); s.save(); }
        for p in s.pins.clone().unwrap() { let full = if p.starts_with("shell:") { p } else { dir.join(&p).to_string_lossy().into_owned() }; if full.starts_with("shell:") || Path::new(&full).exists() { self.add(Some(AppEntry::from(&full, true))); } }
    }
    pub fn save(&self, s: &mut Settings) { let dir = data_dir().join("pins"); s.pins = Some(self.tiles.iter().filter_map(|t| t.app.as_ref()).filter(|a| a.pinned).map(|a| { let p = Path::new(&a.path); if p.parent() == Some(&dir) { p.file_name().unwrap().to_string_lossy().into_owned() } else { a.path.clone() } }).collect()); s.save(); }
    fn sort(&mut self) { self.tiles.sort_by_key(|t| match &t.app { None => 0, Some(a) if a.pinned => 1, _ => 2 }); }
    /// Matches open windows to tiles. True when something visible changed.
    pub fn update(&mut self, wins: &[Win], front: isize) -> bool {
        let mut hs: Vec<isize> = wins.iter().map(|w| w.h).collect(); hs.sort(); let last = if wins.iter().any(|w| w.h == front) { front } else { 0 }; if self.dragged() || hs == self.wins && last == self.last { return false; } let same = hs == self.wins; self.wins = hs; self.last = last; if same { return true; }
        for t in &mut self.tiles { if let Some(a) = &mut t.app { a.wins.clear(); } } let mut l: Vec<&Win> = wins.iter().collect(); l.sort_by_key(|w| w.h);
        for w in l { let p = w.path().to_lowercase(); let at = self.tiles.iter().position(|t| t.app.as_ref().is_some_and(|a| a.pinned && a.owns(w))).or_else(|| self.tiles.iter().position(|t| t.app.as_ref().is_some_and(|a| !a.pinned && a.path.to_lowercase() == p))); let at = at.unwrap_or_else(|| { self.add(Some(AppEntry::from(&w.path(), false))); self.tiles.len() - 1 }); self.tiles[at].app.as_mut().unwrap().wins.push(w.clone()); }
        self.tiles.retain(|t| t.app.as_ref().is_none_or(|a| a.pinned || !a.wins.is_empty())); true
    }
    pub fn apps(&self) -> impl Iterator<Item = &AppEntry> { self.tiles.iter().filter_map(|t| t.app.as_ref()) }
}

pub fn pin(c: &mut Core, f: &str) {
    let low = f.to_lowercase(); if !low.starts_with("shell:") && !low.ends_with(".lnk") && !low.ends_with(".exe") { return; } let mut p = f.to_string();
    if low.ends_with(".lnk") { let to = data_dir().join("pins").join(Path::new(f).file_name().unwrap()); if to != Path::new(f) { let _ = std::fs::copy(f, &to); } p = to.to_string_lossy().into_owned(); } let d = &mut c.s.dock; if d.apps().any(|a| a.pinned && a.path.eq_ignore_ascii_case(&p)) { return; }
    d.add(Some(AppEntry::from(&p, true))); d.sort(); d.save(&mut c.s.set); d.wins.clear(); d.last = -1; let (w, f) = (c.s.wins.clone(), c.s.front_win); c.s.dock.update(&w, f); c.touch(View::Dock);
}

fn click(c: &mut Core, key: u64) {
    let now = c.s.now; let d = &mut c.s.dock; let Some(t) = d.tiles.iter_mut().find(|t| t.key == key) else { return }; let Some(a) = &t.app else { if c.s.set.own_start { c.launcher() } else { sys::press(&[0x5B]) } return };
    let w = a.wins.clone(); if w.is_empty() { a.launch(); t.hop = now; } else { let i = w.iter().position(|x| x.h == d.last); if i.is_some() && w.len() == 1 { unsafe { let _ = ShowWindowAsync(sys::h(w[0].h), SW_MINIMIZE); } d.last = 0; } else { let n = i.map_or(w[0].h, |i| w[(i + 1) % w.len()].h); sys::activate(n); d.last = n; } }
    c.close_popups(); c.touch(View::Dock);
}

fn tile_menu(c: &mut Core, key: u64) {
    let at = c.s.cursor; let Some(t) = c.s.dock.tiles.iter().find(|t| t.key == key) else { return }; let Some(a) = &t.app else { menu::harbor(c, at); return }; let mut l = vec![]; for w in a.wins.iter().take(12) { let h = w.h; l.push(item(w.title.clone(), move |_| sys::activate(h))); } if !a.wins.is_empty() { l.push(sep()); }
    let more = move |c: &mut Core| { let now = c.s.now; if let Some(t) = c.s.dock.tiles.iter_mut().find(|t| t.key == key) { t.app.as_ref().unwrap().launch(); t.hop = now; } c.touch(View::Dock); }; l.push(item(if a.wins.is_empty() { "Open" } else { "Open another" }, more));
    let pinned = a.pinned; l.push(item(if pinned { "Remove from dock" } else { "Keep in dock" }, move |c| { let d = &mut c.s.dock; if let Some(t) = d.tiles.iter_mut().find(|t| t.key == key) { t.app.as_mut().unwrap().pinned = !pinned; } d.sort(); d.save(&mut c.s.set); d.wins.clear(); d.last = -1; let (w, f) = (c.s.wins.clone(), c.s.front_win); c.s.dock.update(&w, f); c.touch(View::Dock); }));
    let hs: Vec<isize> = a.wins.iter().map(|w| w.h).collect(); if !hs.is_empty() { l.push(sep()); l.push(item(if hs.len() > 1 { format!("Close {} windows", hs.len()) } else { "Close window".into() }, move |_| for h in &hs { unsafe { let _ = PostMessageW(Some(sys::h(*h)), WM_CLOSE, Default::default(), Default::default()); } })); } menu::open(c, l, at);
}

/// Gets out of the way of the window you are using, and comes back when you go to its edge.
pub fn watch(c: &mut Core) -> bool {
    let s = &mut c.s; let left = s.th.side == Side::Left; let k = s.scale; let m = s.cursor; let busy = s.dock.dragged() || s.popups.iter().any(|v| *v != View::Tip); let mut changed = false;
    for n in 0..s.dock.at.len().min(s.screens.len()) {
        let sc = s.screens[n]; let z = s.zooms.get(n).copied().unwrap_or(1.); let (o, p, hid) = (if left { (sc.x, sc.y + s.th.bar_h * z) } else { (sc.x, sc.bottom() - 196. * z) }, s.dock.at[n].plate, s.dock.at[n].hidden); let r = rect(o.0 + p.x * z, o.1 + p.y * z, p.w * z, p.h * z);
        let near = sc.has(m) && if left { m.1 > r.y - 10. && m.1 < r.bottom() + 10. && if hid { m.0 <= sc.x + 2. } else { m.0 < r.right() + 16. } } else { m.0 > r.x - 10. && m.0 < r.right() + 10. && if hid { m.1 >= sc.bottom() - 2. } else { m.1 > r.y - 16. } };
        let meets = |f: &windows::Win32::Foundation::RECT| (f.left as f32) / k < r.right() - 1. && (f.right as f32) / k > r.x + 1. && (f.bottom as f32) / k > r.y + 1. && (f.top as f32) / k < r.bottom();
        // on a screen you are not using, the windows there still count, so the dock doesn't pop up over them
        let on = match &s.front { Some(f) if s.meets(n, f) => meets(f), None if sc.has(m) => false, _ => s.rects.iter().any(|f| s.meets(n, &f.0) && meets(&f.0)) };
        let busy = busy && (s.on == n || s.dock.at[n].drag || sc.has(m)); if near || busy { s.dock.at[n].hold = s.now; } let a = &s.dock.at[n];
        let hide = s.fulls.get(n) == Some(&true) || !s.set.always_show_dock && on && !near && !busy && !a.over && s.now - a.hold > 0.25; if hide != hid { s.dock.at[n].hidden = hide; changed = true; }
    }
    changed
}

pub fn draw(u: &mut Ui) {
    let on = u.screen; if on >= u.app.dock.at.len() { return; } let left = u.th.side == Side::Left; let (sf, dm) = u.th.spring; let ink = u.ink; let (span, deep) = if left { (u.h, u.w) } else { (u.w, u.h) }; let n = u.app.dock.tiles.len(); let pins = u.app.dock.tiles.iter().filter(|t| t.app.as_ref().is_none_or(|a| a.pinned)).count(); let gap = 9.; let sp = if pins < n { 16. } else { 0. };
    let base = u.app.set.dock_size.clamp(34., 56.).min((span * 0.92 - 2. * PAD - sp) / n as f32 - gap).max(22.); let big = (base * u.th.grow).min(92.); let th = base + HEAD + FOOT; let edge = if u.th.float == 0. { 0. } else { EDGE };
    let hidden = u.app.dock.at[on].hidden; let hide = u.go("hide", hidden as u8 as f32, 210., 25.); let slide = hide * (th + edge + 30.);
    // the plate's far side sits `edge` from the screen's edge; `c` runs away from the edge
    let m = u.st.mouse; let along = m.map(|m| if left { m.1 } else { m.0 }); let old = u.app.dock.at[on].plate; let over = along.is_some() && !hidden && !u.app.popups.contains(&View::Menu) && (u.app.dock.at[on].over || m.is_some_and(|m| old.inset(-2., -2.).has(m))) && m.is_some_and(|m| old.inset(-6., -44.).has(m) || left && old.inset(-44., -6.).has(m)); u.app.dock.at[on].over = over;
    let drag = u.app.dock.at[on].drag; let mag = u.go("mag", (over && !drag && u.app.motion) as u8 as f32, 200., 26.).clamp(0., 1.); if let Some(a) = along && over { u.st.scroll.insert(9, a); } let at = u.st.scroll.get(&9).copied().unwrap_or(span / 2.);
    let total = n as f32 * (base + gap) - gap + sp; let start = (span - total) / 2.; let mut size = vec![0.; n]; let (mut before, mut sum) = (0., 0.);
    for i in 0..n {
        let key = u.app.dock.tiles[i].key; let b = start + i as f32 * (base + gap) + if i >= pins { sp } else { 0. }; let d = (at - (b + base / 2.)).abs(); let want = base + (big - base) * mag * if d < u.th.reach { 0.5 + 0.5 * (std::f32::consts::PI * d / u.th.reach).cos() } else { 0. };
        let sz = u.go_from((key, "size"), if u.t - u.st.born < 0.5 { base } else { 0. }, want, sf * 1.9, dm * 1.55).max(1.); size[i] = sz; before += (sz - base) * ((at - b) / base).clamp(0., 1.); sum += sz - base;
    }
    let spread = u.go("spread", total + sum, 700., 48.); let x0 = start - before; let plate = if left { rect(edge - slide, x0 - PAD, th, spread + 2. * PAD) } else { rect(x0 - PAD, deep - edge - th + slide, spread + 2. * PAD, th) }; u.app.dock.at[on].plate = if left { plate.shift(slide, 0.) } else { plate.shift(0., -slide) }; if hide > 0.995 && hidden { return; }
    // the glass, then light from the running apps spilling onto it
    let blocked = u.app.front.is_some_and(|f| { let k = u.app.scale; let r = u.out(plate); (f.left as f32) / k < r.right() && (f.right as f32) / k > r.x && (f.bottom as f32) / k > r.y && (f.top as f32) / k < r.bottom() }); let sheet = if left && u.th.float == 0. { rect(plate.x - 30., -40., plate.w + 30., u.h + 80.) } else { plate }; u.glass(sheet, if u.th.float == 0. && left { 0. } else { 22. }, !blocked, |p| if u_dark(&ink) { p.edge *= 1.1; }); if u.th.stuff.tint >= 1. { crate::bar::bevel(u, plate, true); }
    u.hit("plate", plate, "Dock").right.then(|| u.app.later(|c| { let at = c.s.cursor; menu::harbor(c, at) })); let mark = u.th.mark; let lvl = u.app.level; let mut x = x0; let mut act: Option<(u64, u8)> = None; let mut label: Option<(String, f32, f32)> = None; let mut order: Option<(usize, usize)> = None; let last = u.app.dock.last; let foot = |c: f32| if left { edge + FOOT - slide + c } else { deep - edge - FOOT + slide - c };
    for i in 0..n {
        if i == pins && sp > 0. { let c = ink.edge; if left { u.fill(rect(edge + FOOT - slide, x + sp / 2. - gap / 2., base, 1.), 0., c) } else { u.fill(rect(x + sp / 2. - gap / 2., foot(base * 0.92), 1., base * 0.84), 0., c) } x += sp; }
        let t = &u.app.dock.tiles[i]; let (key, hop) = (t.key, t.hop); let a = t.app.as_ref(); let name = a.map_or("Start".to_string(), |a| a.name.clone()); let (icon, tone) = (a.and_then(|a| a.icon.clone()), a.and_then(|a| a.icon.as_ref()).map_or(ink.accent, |p| p.tone)); let runs = a.map_or(0, |a| a.wins.len()); let front = a.is_some_and(|a| a.wins.iter().any(|w| w.h == last)); let sz = size[i]; let pinned = a.is_some_and(|a| a.pinned); let isapp = a.is_some();
        let since = u.t - hop; let lift = if (0. ..1.5).contains(&since) { u.busy = true; let q = since / 0.46; 26. * (std::f32::consts::PI * q).sin().abs() * (1. - since / 1.5).powi(2) } else { 0. };
        let sx = u.go_from((key, "slot"), x, x, 520., 42.); let sx = if mag > 0. && !drag { x } else { sx }; let cell = if left { rect(edge - slide, sx - gap / 2., th.max(sz + FOOT), sz + gap) } else { rect(sx - gap / 2., deep - edge - th.max(sz + FOOT) + slide, sz + gap, th.max(sz + FOOT)) };
        let h = u.hit_id(key, cell, &name, None); let hot = u.go((key, "hot"), (h.over && !drag) as u8 as f32, 260., 24.).clamp(0., 1.); let sink = u.go((key, "sink"), h.held as u8 as f32, 900., 34.); { let v = &mut u.app.dock.at[on].mids; v.resize(n, 0.); v[i] = sx + sz / 2.; }
        let mut r = if left { rect(foot(lift), sx, sz, sz) } else { rect(sx, foot(sz + lift), sz, sz) }; if h.held && drag { let m = u.mouse(); r = if left { rect(r.x + 6., m.1 - sz / 2., sz, sz) } else { rect(m.0 - sz / 2., r.y - 8., sz, sz) }; } let r = r.inset(sink * sz * 0.045, sink * sz * 0.045); let (cx, cy) = r.mid();
        if u.th.stuff.bend > 0. && hot > 0.01 { u.glow(cx, cy + sz * 0.10, sz * 1.02, sz * 0.92, fade(tone, 0.42 * hot)); }
        // the running mark
        let run = u.go((key, "run"), (runs > 0) as u8 as f32, 300., 24.).clamp(0., 1.3); let fr = u.go((key, "front"), front as u8 as f32, 300., 22.).clamp(0., 1.2); if run > 0.01 { let c = mix(ink.dim, if mark == Mark::Dot || mark == Mark::Pill { ink.accent } else { mix(tone, [1.; 4], 0.25) }, fr.min(1.)); let e = if left { edge - slide + 5. } else { deep - edge + slide - 6.5 };
            let (len, wd) = match mark { Mark::Dot => (4.5 + fr, 4.5 + fr), Mark::Pill => (6. + 16. * fr, 3.5), Mark::Block => (r.w * (0.5 + 0.5 * fr), 3.), Mark::Neon => (r.w * (0.35 + 0.5 * fr), 2.4), Mark::Glow => (7. + (base * 0.50) * fr, 3.6) }; let len = len * run; let q = if left { rect(e - wd / 2., sx + sz / 2. - len / 2., wd, len) } else { rect(sx + sz / 2. - len / 2., e - wd / 2., len, wd) };
            if matches!(mark, Mark::Glow | Mark::Neon) { let g = fr.min(1.) * (0.75 + 0.6 * lvl) + 0.18; let m = q.mid(); if left { u.glow(m.0, m.1, 24., len * 0.9 + 12., fade(tone, 0.55 * g)) } else { u.glow(m.0, m.1, len * 0.9 + 12., 24., fade(tone, 0.55 * g)) } } u.fill(q, u.th.r(wd), c); }
        match (&icon, isapp) { (Some(p), _) => { let s = 0.16 + 0.12 * hot; if u.th.stuff.shadow > 0. { u.glow(cx, r.bottom() - sz * 0.05, sz * 0.50, sz * 0.13, [0., 0., 0., s * 1.6]); } u.pic(p, r, 1.) } (None, true) => { let q = r.inset(sz * 0.05, sz * 0.05); u.fill(q, u.th.r(sz * 0.22), u.wash(0.2)); u.text(&name.chars().next().unwrap_or('?').to_uppercase().to_string(), q, 2, sz * 0.46, ink.ink, MID) } (None, false) => start_face(u, r, hot) }
        if h.over && !drag { let top = if left { foot(sz + 14.) } else { foot(sz + lift + 14.) }; label = Some((name.clone(), sx + sz / 2., top)); }
        if h.held && !drag && pinned { let m = u.mouse(); let p = u.st.press; if (if left { m.1 - p.1 } else { m.0 - p.0 }).abs() > 12. { u.app.dock.at[on].drag = true; } }
        if drag && h.held { let m = if left { u.mouse().1 } else { u.mouse().0 }; if i > 1 && m < u.app.dock.at[on].mids[i - 1] { order = Some((i, i - 1)); } else if i + 1 < pins && m > u.app.dock.at[on].mids[i + 1] { order = Some((i, i + 1)); } }
        if h.let_go && drag { u.app.dock.at[on].drag = false; u.app.later(|c| c.s.dock.save(&mut c.s.set)); } else if h.click { act = Some((key, 0)); } else if h.right { act = Some((key, 1)); } else if h.middle && isapp { act = Some((key, 2)); } x += sz + gap;
    }
    if let Some((a, b)) = order { u.app.dock.tiles.swap(a, b); u.busy = true; } if u.app.dock.at[on].drag && u.st.active.is_none() { u.app.dock.at[on].drag = false; }
    let show = u.go("label", (label.is_some() && !u.app.popups.contains(&View::Menu)) as u8 as f32, 380., 28.); if let Some(l) = &label { u.app.dock.at[on].label = l.clone(); } if show > 0.02 {
        let (s, along, top) = u.app.dock.at[on].label.clone(); let w = u.go("labelw", u.measure(&s, 1, 13.) + 26., 500., 34.); let a = u.go("labelx", along, 700., 44.); let r = if left { rect(top, a - 15., w, 30.) } else { rect((a - w / 2.).clamp(8., span - w - 8.), top - 32. + (1. - show) * 8., w, 30.) }; let was = u.alpha; u.alpha = show.clamp(0., 1.); u.glass(r, 11., !blocked && u.th.stuff.bend > 0., |p| p.shadow *= 0.5); u.text(&s, r, 1, 13., ink.ink, MID); u.alpha = was; }
    if let Some((k, what)) = act { u.app.later(move |c| match what { 0 => click(c, k), 1 => tile_menu(c, k), _ => { let now = c.s.now; if let Some(t) = c.s.dock.tiles.iter_mut().find(|t| t.key == k) { t.app.as_ref().unwrap().launch(); t.hop = now; } } }); }
}
fn u_dark(p: &Paint) -> bool { p.light < 0.5 }

pub const ANCHOR: &str = "M7 1 C8.1 1 9 1.9 9 3 C9 4.1 8.1 5 7 5 C5.9 5 5 4.1 5 3 C5 1.9 5.9 1 7 1 M7 5 L7 14 M1 9 C1.5 12.5 4 14 7 14 C10 14 12.5 12.5 13 9";
fn start_face(u: &mut Ui, r: Rect, hot: f32) {
    let q = r.inset(r.w * 0.055, r.w * 0.055); let a = u.ink.accent; let dark = mix(a, [0.02, 0.03, 0.08, 1.], 0.62); let flat = u.th.stuff.shadow == 0. || u.th.stuff.bend == 0.; let rd = u.th.r(r.w * 0.235);
    if flat { u.fill(q, rd, a) } else { u.blend(q, rd, mix(a, [1.; 4], 0.18 + 0.12 * hot), dark, 62.); u.blend(rect(q.x + 1., q.y + 1., q.w - 2., q.h * 0.5), rd, [1., 1., 1., 0.26], [1., 1., 1., 0.0], 90.); u.line_box(q, rd, [1., 1., 1., 0.28], 1.); } let k = r.w * 0.52 / 15.; let c = if flat { u.ink.on_accent() } else { [1.; 4] }; u.shape(ANCHOR, r.x + (r.w - 14. * k) / 2., r.y + (r.h - 15. * k) / 2. , k, c, 1.75);
}
pub fn dark(s: &Shared) -> bool { u_dark(&s.paint) }
