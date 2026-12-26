//! The top bar. Each theme lays the same pieces out its own way.
use crate::{Core, dock::ANCHOR, gfx::*, menu, sys, theme::*, tray, ui::*};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)] pub enum What { Mark, Space, Windows, Front, Tray(usize), More, Vol, Net, Bat, Search, Quick, Clock, Update }
struct Piece { what: What, icon: String, label: String, bold: bool, name: String, w: f32 }

fn piece(u: &Ui, what: What, icon: &str, label: &str, bold: bool, name: &str) -> Piece { let i = if icon.is_empty() && !matches!(what, What::Mark | What::Tray(_)) { 0. } else { 17. }; let l = if label.is_empty() { 0. } else { u.measure(label, bold as u8, 13.).min(210.) }; Piece { what, icon: icon.into(), label: label.into(), bold, name: name.into(), w: i + l + if i > 0. && l > 0. { 7. } else { 0. } + 18. - if matches!(what, What::Tray(_)) { 6. } else { 0. } } }

pub fn draw(u: &mut Ui) {
    let s = &u.app; let h = u.th.bar_h; let style = u.th.bar; let space = if !s.busy_text.is_empty() { s.busy_text.clone() } else if s.set.workspace.is_empty() { "Workspaces".into() } else { s.set.workspace.clone() }; let front = s.front_name.clone(); let vol = s.vol; let (net, bat) = (s.net, s.bat); let (time, date) = (s.time.clone(), s.date.clone());
    let mac = style == Bar::Clear; let mut l = vec![piece(u, What::Mark, "", "", false, "Harbor menu")]; if mac { l.push(piece(u, What::Front, "", &front, true, "")); } l.push(piece(u, What::Space, "\u{E7C4}", &space, false, "Switch workspace")); l.push(piece(u, What::Windows, "\u{E7C5}", "", false, "Show all windows")); if !mac { l.push(piece(u, What::Front, "", &front, true, "")); }
    let mut r = vec![]; if matches!(crate::update::now().stage, crate::update::Stage::Ready | crate::update::Stage::Fetching) { r.push(piece(u, What::Update, "\u{E896}", "Update", true, "Update Harbor")); } let (shown, tucked, open) = u.app.tray.split(&u.app.set.tucked_tray); if !tucked.is_empty() { if open { for i in &tucked { r.push(piece(u, What::Tray(*i), "", "", false, &u.app.tray.name(*i))); } } r.push(piece(u, What::More, if open { "\u{E76C}" } else { "\u{E76B}" }, "", false, if open { "Show fewer icons" } else { "Show all icons" })); } for i in &shown { r.push(piece(u, What::Tray(*i), "", "", false, &u.app.tray.name(*i))); }
    let (vi, vt) = match vol { None => ("\u{E74F}", "No audio".to_string()), Some((_, true)) => ("\u{E74F}", "Muted".into()), Some((p, _)) => (if p == 0 { "\u{E992}" } else if p < 34 { "\u{E993}" } else if p < 67 { "\u{E994}" } else { "\u{E995}" }, format!("{p}%")) }; r.push(piece(u, What::Vol, vi, &vt, false, "Scroll to change volume, click to mute"));
    r.push(piece(u, What::Net, match net { 1 => "\u{E839}", 2 => "\u{E701}", _ => "\u{F384}" }, "", false, match net { 1 => "Connected by cable", 2 => "Connected by Wi-Fi", _ => "No network" })); if let Some((p, ac)) = bat { let g = if ac { '\u{E83E}' } else if p >= 100 { '\u{E83F}' } else { char::from_u32(0xE850 + p as u32 / 10).unwrap() }; r.push(piece(u, What::Bat, &g.to_string(), &format!("{p}%"), false, "Battery")); }
    r.push(piece(u, What::Search, "\u{E721}", "", false, "Search")); r.push(piece(u, What::Quick, "\u{E9E9}", "", false, "Quick settings")); let ck = piece(u, What::Clock, "", &if style == Bar::Block { time.clone() } else { format!("{date}   {time}") }, true, "Calendar");
    // a narrow screen puts the tray icons behind the arrow, and with them shown it gives up the names on the left
    let wide = |v: &[Piece]| v.iter().map(|p| p.w).sum::<f32>(); let (cw, full, mid) = (ck.w, u.w, style == Bar::Centered); let tight = |l: &[Piece], r: &[Piece]| if mid { 2. * wide(l).max(wide(r)) + cw + 30. > full } else { wide(l) + wide(r) + cw + 60. > full };
    if tight(&l, &r) { if open { if !r.iter().any(|p| p.what == What::More) && let Some(i) = r.iter().position(|p| matches!(p.what, What::Tray(_))) { r.insert(i, piece(u, What::More, "\u{E76C}", "", false, "Show fewer icons")); } l.retain(|p| p.what != What::Front); if tight(&l, &r) { l.retain(|p| p.what != What::Space); } } else if r.iter().any(|p| matches!(p.what, What::Tray(_))) { let at = r.iter().position(|p| matches!(p.what, What::Tray(_) | What::More)).unwrap(); r.retain(|p| !matches!(p.what, What::Tray(_) | What::More)); r.insert(at, piece(u, What::More, "\u{E76B}", "", false, "Show all icons")); } }
    if tight(&l, &r) { l.retain(|p| p.what != What::Front); } while tight(&l, &r) && let Some(i) = r.iter().position(|p| matches!(p.what, What::Tray(_))) { r.remove(i); }
    let (lw, rw) = (wide(&l), wide(&r)); let w = u.w;
    match style {
        Bar::Islands => { let (y, ih) = (6., h - 7.); let gw = u.go("lw", lw + 10., 420., 32.); let g2 = u.go("rw", rw + 10., 420., 32.); let ca = cw + 8.; let rad = ih / 2. / u.th.round; for q in [rect(10., y, gw, ih), rect(w - 10. - ca - 8. - g2, y, g2, ih), rect(w - 10. - ca, y, ca, ih)] { u.glass(q, rad, true, |p| { p.shadow *= 0.45; p.lens *= 0.6; p.bend *= 0.55; }); }
            run(u, &l, 15., y, ih); run(u, &r, w - 10. - ca - 8. - g2 + 5., y, ih); run(u, &[ck], w - 10. - ca + 4., y, ih); }
        Bar::Clear => { u.glass(rect(-40., -40., w + 80., h + 40.), 0., true, |p| { p.shadow = 0.; p.edge = 0.; p.tint[3] *= 0.55; p.lens = 1.; p.bend = 0.; }); run(u, &l, 8., 0., h); let x = w - rw - cw - 8.; run(u, &r, x, 0., h); run(u, &[ck], x + rw, 0., h); }
        Bar::Centered => { u.glass(rect(-40., -40., w + 80., h + 40.), 0., true, |p| { p.shadow = 0.; p.edge = 0.; }); run(u, &l, 8., 0., h); run(u, &[ck], (w - cw) / 2., 0., h); run(u, &r, w - rw - 8., 0., h); }
        Bar::Strip => { let q = rect(10., 6., w - 20., h - 8.); u.glass(q, 13., true, |p| p.shadow *= 0.5); run(u, &l, 16., 6., h - 8.); let x = w - rw - cw - 16.; run(u, &r, x, 6., h - 8.); run(u, &[ck], x + rw, 6., h - 8.); }
        Bar::Block => { u.glass(rect(0., 0., w, h), 0., true, |_| {}); bevel(u, rect(0., 0., w, h), true); run(u, &l, 4., 0., h); let x = w - rw - cw - 8.; let q = rect(x - 2., 4., rw + cw + 4., h - 8.); bevel(u, q, false); run(u, &r, x, 0., h); run(u, &[ck], x + rw, 0., h); }
    }
}
/// Raised or sunken edges for the flat theme.
pub fn bevel(u: &Ui, r: Rect, up: bool) { let (a, b) = if up { ([1.; 4], [0.35, 0.35, 0.35, 1.]) } else { ([0.45, 0.45, 0.45, 1.], [1.; 4]) }; u.fill(rect(r.x, r.y, r.w, 1.5), 0., a); u.fill(rect(r.x, r.y, 1.5, r.h), 0., a); u.fill(rect(r.x, r.bottom() - 1.5, r.w, 1.5), 0., b); u.fill(rect(r.right() - 1.5, r.y, 1.5, r.h), 0., b); }

fn run(u: &mut Ui, l: &[Piece], x: f32, y: f32, h: f32) {
    let mut x = x; let ink = u.ink;
    for p in l {
        let key = ("bar", format!("{:?}", if let What::Tray(i) = p.what { What::Tray(u.app.tray.key(i)) } else { p.what })); let r = rect(x, y + 3., p.w, h - 6.); let k = id(&key); let press = p.what != What::Front; let hit = if press { u.button(k, r, &p.name, false) } else { Hit::default() }; let g = u.go((k, 9), if hit.held { 0.88 } else if hit.over { 1.07 } else { 1. }, 700., 21.); let pad = if matches!(p.what, What::Tray(_)) { 6. } else { 9. }; let mut tx = x + pad; let my = y + h / 2.; let c = if p.what == What::Update { ink.accent } else { ink.ink };
        let ir = rect(tx, my - 8.5, 17., 17.); let mid = ir.mid();
        match p.what { What::Mark => { u.with_move(0., 0., g, mid, 1., |u| u.shape(ANCHOR, tx + 1.5, my - 7.6, 1., ink.accent, 1.8)); tx += 24.; } What::Tray(i) => { u.with_move(0., 0., g, mid, 1., |u| u.tray_icon(i, rect(tx, my - 8., 16., 16.))); } _ => if !p.icon.is_empty() { u.with_move(0., 0., g, mid, 1., |u| u.icon(&p.icon, ir, if p.what == What::More { 10. } else { 14.5 }, c)); tx += 24.; } }
        if !p.label.is_empty() { u.text(&p.label, rect(tx, y, x + p.w - tx - pad + 2., h), p.bold as u8, 13., c, LEFT); }
        if let What::Tray(i) = p.what { let q = u.out(r); tray::events(u, i, &hit, q); } if p.what == What::Vol && hit.wheel != 0. && let Some((v, _)) = u.app.vol { let n = (v + (hit.wheel * 2.) as i32).clamp(0, 100); u.app.vol = Some((n, false)); sys::set_volume(n); }
        if hit.click { let w = p.what; let q = u.out(rect(r.x, u.th.bar_h + 4., 0., 0.)); let at = (q.x, q.y); u.app.later(move |c| press_(c, w, at)); } x += p.w;
    }
}
fn press_(c: &mut Core, w: What, at: (f32, f32)) {
    match w { What::Mark => menu::harbor(c, at), What::Space => spaces(c, at), What::Windows => c.overview(), What::More => { c.s.tray.open = !c.s.tray.open; c.touch(crate::View::Bar); } What::Vol => { if let Some((v, m)) = c.s.vol { sys::set_mute(!m); c.s.vol = Some((v, !m)); c.touch(crate::View::Bar); } } What::Net => sys::go("ms-settings:network", ""), What::Bat => sys::go("ms-settings:powersleep", ""), What::Search => if c.s.set.own_start { c.launcher() } else { sys::press(&[0x5B, 0x53]) }, What::Update => c.options("General"), What::Quick => c.panel(false), What::Clock => c.panel(true), _ => {} }
}
fn spaces(c: &mut Core, at: (f32, f32)) { let now = c.s.set.workspace.clone(); let mut l = c.s.set.spaces().iter().map(|w| { let n = w.name.clone(); let d = Paint::of(look_named(&w.look), sys::accent()).accent; menu::item(w.name.clone(), move |c| c.workspace(&n)).dot(d).on(w.name == now) }).collect::<Vec<_>>(); if !l.is_empty() { l.push(menu::sep()); } l.push(menu::item("Save open windows", |_| crate::spaces::capture()).icon("\u{E74E}")); l.push(menu::item("Edit workspaces", |c| c.options("Workspaces")).icon("\u{E70F}")); menu::open(c, l, at); }
#[allow(unused)] fn keep(h: windows::Win32::Foundation::HWND) { unsafe { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }
