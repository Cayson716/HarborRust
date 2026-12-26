//! Pop-up menus and the little name labels.
use crate::{Core, Shared, View, gfx::*, sys, theme::*, ui::*, scenes};

pub struct Item { pub label: String, pub icon: &'static str, pub dot: Option<Color>, pub on: Option<bool>, pub sub: Vec<Item>, pub act: Option<Box<dyn FnOnce(&mut Core)>>, sep: bool }
pub fn item(label: impl Into<String>, act: impl FnOnce(&mut Core) + 'static) -> Item { Item { label: label.into(), icon: "", dot: None, on: None, sub: vec![], act: Some(Box::new(act)), sep: false } }
pub fn sep() -> Item { Item { label: String::new(), icon: "", dot: None, on: None, sub: vec![], act: None, sep: true } }
pub fn group(label: &str, sub: Vec<Item>) -> Item { Item { label: label.into(), icon: "", dot: None, on: None, sub, act: None, sep: false } }
impl Item { pub fn on(mut self, v: bool) -> Self { self.on = Some(v); self } pub fn dot(mut self, c: Color) -> Self { self.dot = Some(c); self } pub fn icon(mut self, i: &'static str) -> Self { self.icon = i; self } }

#[derive(Default)] pub struct Menu { pub items: Vec<Item>, pub at: (f32, f32), pub sub: Option<usize>, pub pick: Option<usize>, left: bool, up: bool, main: Rect }
const W: f32 = 236.; const SUB: f32 = 214.; const PAD: f32 = 7.; const M: f32 = 34.;
fn tall(l: &[Item]) -> f32 { l.iter().map(|i| if i.sep { 11. } else { 34. }).sum::<f32>() + PAD * 2. }
impl Menu {
    pub fn place(&self, _: &Shared) -> Rect { let (h, w) = (tall(&self.items), W + SUB + 8.); let sh = self.items.iter().map(|i| tall(&i.sub)).fold(0., f32::max); let x = if self.left { self.at.0 - w } else { self.at.0 }; let full = h + sh; rect(x - M, if self.up { self.at.1 - full } else { self.at.1 } - M, w + 2. * M, full + 2. * M) }
}

/// Opens a menu at a point on the screen, turned so that it always fits.
pub fn open(c: &mut Core, items: Vec<Item>, at: (f32, f32)) {
    c.close(View::Tip); if let Some(p) = c.pane(View::Menu) { let h = p.h; unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(h); } c.panes.retain(|p| p.view != View::Menu); } c.s.popups.retain(|v| *v != View::Menu);
    let k = c.s.scale; let scr = crate::wall::screens().into_iter().map(|r| rect(r[0] as f32 / k, r[1] as f32 / k, (r[2] - r[0]) as f32 / k, (r[3] - r[1]) as f32 / k)).find(|r| r.has(at)).unwrap_or(rect(0., 0., c.s.w, c.s.h));
    let h = tall(&items); c.s.menu = Menu { left: at.0 + W + 12. > scr.right(), up: at.1 + h + 12. > scr.bottom(), items, at, ..Default::default() }; c.open(View::Menu);
}

pub fn draw(u: &mut Ui) {
    let (full_w, full_h) = (u.w - 2. * M, u.h - 2. * M); let m = &u.app.menu; let (left, up) = (m.left, m.up); let h = tall(&m.items); let main = rect(M + if left { full_w - W } else { 0. }, M + if up { full_h - h } else { 0. }, W, h); u.app.menu.main = main; let mut chosen: Option<(usize, Option<usize>)> = None;
    for e in u.st.events.clone() { if let Ev::Key(k) = e { let n = u.app.menu.items.len(); let step = |p: Option<usize>, d: i32, l: &[Item]| { let mut i = p.map_or(if d > 0 { -1 } else { n as i32 }, |x| x as i32); for _ in 0..n { i = (i + d).rem_euclid(n as i32); if !l[i as usize].sep { break; } } Some(i as usize) }; match k { 27 => u.app.later(|c| c.close(View::Menu)), 0x28 => u.app.menu.pick = step(u.app.menu.pick, 1, &u.app.menu.items), 0x26 => u.app.menu.pick = step(u.app.menu.pick, -1, &u.app.menu.items), 0x27 => u.app.menu.sub = u.app.menu.pick, 0x25 => u.app.menu.sub = None, 13 => if let Some(p) = u.app.menu.pick { chosen = Some((p, None)); }, _ => {} } } }
    let o = u.open; let from = (if left { main.right() } else { main.x }, if up { main.bottom() } else { main.y }); sheet(u, main, 14., from, o, |u, r| rows(u, None, r, &mut chosen));
    let sub = u.app.menu.sub.filter(|i| !u.app.menu.items[*i].sub.is_empty());
    if let Some(i) = sub { let y: f32 = main.y + u.app.menu.items[..i].iter().map(|x| if x.sep { 11. } else { 34. }).sum::<f32>(); let sh = tall(&u.app.menu.items[i].sub); let mut y = y; if up { y = (y + 34. + 2. * PAD - sh).max(M).min(y); } let r = rect(if left { main.x - SUB - 6. } else { main.right() + 6. }, y, SUB, sh); let (a, b) = u.th.spring; let p = u.go_from(("sub", i), 0., 1., a * 1.4, b * 1.2); sheet(u, r, 14., (if left { r.right() } else { r.x }, y + 17.), p * o, |u, r| rows(u, Some(i), r, &mut chosen)); }
    if let Some((i, j)) = chosen { let it = &mut u.app.menu.items[i]; let act = match j { Some(j) => it.sub[j].act.take(), None if !it.sub.is_empty() => { u.app.menu.sub = Some(i); None } None => it.act.take() }; if let Some(a) = act { u.app.later(move |c| { c.close(View::Menu); a(c); }); } }
}

/// Glass that grows out of a point, with its content on top.
pub fn sheet(u: &mut Ui, r: Rect, radius: f32, from: (f32, f32), open: f32, f: impl FnOnce(&mut Ui, Rect)) {
    let k = 0.80 + 0.20 * open; let g = |x: f32, a: f32| a + (x - a) * k; let q = rect(g(r.x, from.0), g(r.y, from.1), r.w * k, r.h * k); let a = (open * 1.5).clamp(0., 1.); let was = u.alpha; u.alpha = was * a; u.glass(q, radius, false, |p| p.alpha = a * was); u.alpha = was; u.with_move(0., 0., k, from, a, |u| { if u.th.stuff.tint >= 1. { crate::bar::bevel(u, r, true); } f(u, r) });
}

fn rows(u: &mut Ui, of: Option<usize>, r: Rect, chosen: &mut Option<(usize, Option<usize>)>) {
    let l = std::mem::take(match of { Some(i) => &mut u.app.menu.items[i].sub, None => &mut u.app.menu.items }); let mut y = r.y + PAD; let ink = u.ink; let marks = l.iter().any(|i| i.on.is_some() || i.dot.is_some() || !i.icon.is_empty());
    for (i, it) in l.iter().enumerate() {
        if it.sep { u.fill(rect(r.x + 14., y + 5., r.w - 28., 1.), 0., ink.edge); y += 11.; continue; } let q = rect(r.x + PAD, y, r.w - 2. * PAD, 34.); let k = id(("menu", of, i)); let h = u.hit_id(k, q, &it.label, it.on);
        let hot = h.over || of.is_none() && (u.app.menu.pick == Some(i) || u.app.menu.sub == Some(i) && !it.sub.is_empty()); let a = u.go((k, 1), hot as u8 as f32, 700., 50.).clamp(0., 1.); if a > 0.01 { let c = mix(u.wash(0.12), ink.accent, 0.9); u.fill(q.inset(1.5 * (1. - a), 1.5 * (1. - a)), u.th.r(9.), fade(c, a * 0.92)); }
        let c = mix(ink.ink, ink.on_accent(), a); let x = q.x + if marks { 34. } else { 12. };
        if let Some(d) = it.dot { u.fill(rect(q.x + 11., y + 11., 12., 12.), u.th.r(4.), d); if it.on == Some(true) { u.line_box(rect(q.x + 8., y + 8., 18., 18.), u.th.r(7.), c, 1.5); } } else if it.on == Some(true) { u.icon("\u{E73E}", rect(q.x + 6., y, 22., 34.), 12., c); } else if !it.icon.is_empty() { u.icon(it.icon, rect(q.x + 6., y, 22., 34.), 14., c); }
        u.text(&it.label, rect(x, y, q.right() - x - if it.sub.is_empty() { 8. } else { 26. }, 34.), if it.on == Some(true) { 1 } else { 0 }, 13.5, c, LEFT); if !it.sub.is_empty() { u.icon("\u{E76C}", rect(q.right() - 24., y, 18., 34.), 9., c); }
        if h.over && of.is_none() { if u.app.menu.sub != Some(i) { u.app.menu.sub = Some(i); u.busy = true; } u.app.menu.pick = None; } if h.click { *chosen = Some(match of { Some(o) => (o, Some(i)), None => (i, None) }); } y += 34.;
    }
    *(match of { Some(i) => &mut u.app.menu.items[i].sub, None => &mut u.app.menu.items }) = l;
}

pub fn tip(u: &mut Ui) {
    let Some(t) = &u.app.tip else { return }; let (s, near) = (t.text.clone(), t.near); let w = (u.measure(&s, 0, 12.5) + 24.).min(380.); let sc = u.app.screens[u.app.screen_at(near.mid())]; let below = near.y < sc.y + sc.h / 2.; let x = (near.mid().0 - w / 2.).clamp(sc.x + 8., sc.right() - w - 8.); let y = if below { near.bottom() + 9. } else { near.y - 39. };
    let at = rect(x - 20., y - 20., 420., 74.); if (u.org.0 - at.x).abs() > 0.5 || (u.org.1 - at.y).abs() > 0.5 { u.app.later(move |c| c.move_to(View::Tip, at)); } let o = u.open; let ink = u.ink; sheet(u, rect(20., 20., w, 30.), 10., (20. + w / 2., if below { 20. } else { 50. }), o, |u, r| u.text(&s, r, 0, 12.5, ink.ink, MID));
}

// ---- the menus Harbor uses in several places ----

pub fn looks(c: &Shared) -> Item { group("Colours", LOOKS.iter().map(|l| item(l.name, |c| c.use_look(l.name)).dot(Paint::of(l, sys::accent()).accent).on(c.set.look == l.name)).collect()).icon("\u{E790}") }
pub fn themes(c: &Shared) -> Item { group("Theme", THEMES.iter().map(|t| item(t.name, |c| c.use_theme(t.name)).on(c.th.name == t.name)).collect()).icon("\u{E771}") }
pub fn scene_menu(c: &Shared) -> Item {
    let mut l: Vec<Item> = std::iter::once("").chain(scenes::NAMES).map(|n| item(if n.is_empty() { "Off" } else { n }, move |c| { c.s.set.scene = n.into(); c.s.set.save(); c.scene(); }).on(c.set.scene == n)).collect(); l.push(sep());
    l.push(item("Show on every screen", |c| { c.s.set.scene_on_all = !c.s.set.scene_on_all; c.s.set.save(); c.scene(); }).on(c.set.scene_on_all)); group("Wallpaper", l).icon("\u{E91B}")
}
pub fn old_harbor() -> Option<std::path::PathBuf> { std::env::current_exe().ok()?.ancestors().nth(3).map(|p| p.join("Harbor/app/Harbor.exe")).filter(|p| p.exists()) }
pub fn go_back(c: &mut Core, p: std::path::PathBuf) { let p = p.to_string_lossy().replace('/', "\\"); let id = std::process::id(); use std::os::windows::process::CommandExt; let _ = std::process::Command::new("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &format!("Wait-Process -Id {id} -ErrorAction SilentlyContinue; Start-Sleep 2; Start-Process '{}'", p.replace('\'', "''"))]).creation_flags(0x08000000).spawn(); c.quit = true; }
pub fn harbor(c: &mut Core, at: (f32, f32)) {
    let mut l = vec![themes(&c.s), looks(&c.s), scene_menu(&c.s), sep(), item("Harbor settings", |c| c.options("Look")).icon("\u{E713}"), item("Open Desktop folder", |_| sys::go(desktop(), "")).icon("\u{E8B7}"), sep()];
    if let Some(p) = old_harbor() { l.push(item("Go back to the first Harbor", move |c| go_back(c, p)).icon("\u{E7A7}")); }
    l.push(item("Quit Harbor", |c| c.quit = true).icon("\u{E7E8}")); open(c, l, at);
    fn desktop() -> String { format!("{}\\Desktop", std::env::var("USERPROFILE").unwrap_or_default()) }
}
pub fn desktop(c: &mut Core) {
    let at = c.s.cursor; let l = vec![item("Search and apps", |c| c.launcher()).icon("\u{E721}"), item("Show all windows", |c| c.overview()).icon("\u{E7C5}"), item("Open Desktop folder", |_| sys::go("shell:Desktop", "")).icon("\u{E8B7}"), item("Open Terminal", |_| sys::go("wt.exe", "")).icon("\u{E756}"), sep(), themes(&c.s), looks(&c.s), scene_menu(&c.s), sep(), item("Harbor settings", |c| c.options("Look")).icon("\u{E713}"), item("Display settings", |_| sys::go("ms-settings:display", "")).icon("\u{E7F4}")]; open(c, l, at);
}
