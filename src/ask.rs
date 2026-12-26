//! The bar you ask Claude in, the ring it points with, and the pointer it works with.
use crate::{Core, Shared, View, bar::SPARK, claude::{self, Run, Shot}, control, core::on_main, gfx::*, menu, sys, theme::Side, ui::*};
use std::{collections::HashSet, sync::{Arc, atomic::Ordering::SeqCst, mpsc::{Sender, channel}}, time::Duration};
use windows::{Win32::{Foundation::*, Graphics::{Dwm::DwmFlush, Imaging::*}, System::Com::{*, StructuredStorage::*}, UI::{Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::*}}, core::*};

pub struct Card { words: String, yes: Vec<(&'static str, bool)>, tx: Sender<bool> }       // the flag means "and don't ask about looking again"
#[derive(Default)] pub struct Ask { asked: String, answer: String, trouble: String, doing: String, pub work: Option<Arc<Run>>, card: Option<Card>, pointed: bool, side: i8, tall: f32, yes: HashSet<usize>, end: bool, pub text: bool, early: String }
pub const W: f32 = 620.; pub const M: f32 = 44.; const TALL: f32 = 640.;

impl Ask { pub fn busy(&self) -> bool { !self.answer.is_empty() || !self.trouble.is_empty() } }
/// What the bar shows, for Harbor's own tests.
pub fn state(c: &Core) -> serde_json::Value { let a = &c.s.ask; serde_json::json!({ "open": c.is_open(View::Ask), "busy": a.work.is_some(), "asked": a.asked, "answer": a.answer, "trouble": a.trouble, "doing": a.doing, "card": a.card.as_ref().map(|c| c.words.clone()), "paused": control::PAUSED.load(SeqCst), "side": a.side, "point": c.is_open(View::Point), "hand": c.is_open(View::Hand), "ready": c.s.claude_state }) }
pub fn room(s: &Shared) -> f32 { if s.th.side == Side::Left { 34. } else { s.set.dock_size + 62. } }
pub fn place(s: &Shared) -> Rect { let x = match s.ask.side { -1 => 14. + if s.th.side == Side::Left { 80. } else { 0. }, 1 => s.w - W - 14., _ => (s.w - W) / 2. }; rect(x - M, s.h - room(s) - TALL - M, W + 2. * M, TALL + 2. * M) }
impl Core {
    pub fn ask(&mut self) { if self.is_open(View::Ask) { leave(self); return; } if !self.s.set.claude { return; } self.close_popups(); if claude::fresh() { self.s.ask.asked.clear(); self.s.ask.answer.clear(); } self.s.ask.trouble.clear(); self.s.ask.side = 0; if self.s.claude_state != 3 { claude::check(); } else { claude::warm(self.s.set.claude_acts); } self.open(View::Ask); }
    pub fn ask_now(&mut self, q: &str) { if !self.is_open(View::Ask) { self.ask(); } go(self, q); }
}
/// Asks what was typed before Claude had been found.
pub fn found(c: &mut Core) { let q = std::mem::take(&mut c.s.ask.early); if c.is_open(View::Ask) { go(c, &q); } }
fn halt(c: &mut Core) { if let Some(r) = &c.s.ask.work { r.stop(); if let Some(k) = c.s.ask.card.take() { let _ = k.tx.send(false); } control::carry_on(); std::thread::spawn(claude::clear); c.touch(View::Ask); } }
pub fn leave(c: &mut Core) { halt(c); point_clear(c); c.close(View::Ask); }
fn go(c: &mut Core, q: &str) {
    let q = q.trim().to_string(); if q.is_empty() || c.s.ask.work.is_some() { return; } if c.s.claude_state != 3 { if c.s.claude_state == 0 { c.s.ask.early = q; } return; } let run = Arc::new(Run::default()); let a = &mut c.s.ask; a.asked = q.clone(); a.answer.clear(); a.trouble.clear(); a.doing = "Thinking".into(); a.pointed = false; a.yes.clear(); a.end = true; a.work = Some(run.clone()); point_clear(c); let s = describe(c.s.cursor, c.s.scale); claude::warm(c.s.set.claude_acts); c.touch(View::Ask);
    std::thread::spawn(move || { sys::com(); let r = claude::put(&q, &s, run.clone()); on_main(move |c| { if !c.s.ask.work.as_ref().is_some_and(|w| Arc::ptr_eq(w, &run)) { return; } c.s.ask.work = None; c.s.ask.card = None; if let Err(e) = r { c.s.ask.trouble = e; c.s.ask.answer.clear(); c.s.ask.pointed = false; point_clear(c); } c.s.ask.end = true; c.touch(View::Ask); }); });
}

// ---- what Claude may do, called from its own thread ----

/// Runs something on the interface and waits for it.
pub fn ui<T: Send + 'static>(f: impl FnOnce(&mut Core) -> T + Send + 'static) -> Option<T> { let (tx, rx) = channel(); on_main(move |c| { let _ = tx.send(f(c)); }); rx.recv_timeout(Duration::from_secs(5)).ok() }
pub fn refresh() { on_main(|c| c.touch(View::Ask)); } pub fn halt_soon() { on_main(halt); }
pub fn doing(s: String) { on_main(move |c| { c.s.ask.doing = s; c.touch(View::Ask); }); } pub fn said(s: String) { on_main(move |c| if c.s.ask.work.is_some() { c.s.ask.answer = s; c.touch(View::Ask); }); }
fn card(run: &Run, words: String, yes: Vec<(&'static str, bool)>) -> bool { if run.stopped() { return false; } control::waiting(true); let (tx, rx) = channel(); on_main(move |c| if c.s.ask.work.as_ref().is_some_and(|w| !w.stopped()) && c.is_open(View::Ask) { c.s.ask.card = Some(Card { words, yes, tx }); c.s.ask.end = true; c.touch(View::Ask); }); let r = rx.recv().unwrap_or(false); control::waiting(false); on_main(|c| { c.s.ask.card = None; c.touch(View::Ask); }); r && !run.stopped() }
pub fn allow(run: &Run, words: String, yes: &'static str) -> bool { card(run, words, vec![(yes, false)]) }
pub fn look(run: &Run, n: usize) -> Result<Option<Shot>> {
    let ok = control::shared(n) || ui(move |c| c.s.set.claude_sees || c.s.ask.yes.contains(&n)).unwrap_or(false);
    if !ok { let w = if screens().len() > 1 { format!("Claude wants to look at {}.", if n == 1 { "your main screen".into() } else { format!("screen {n}") }) } else { "Claude wants to look at your screen.".into() }; if !card(run, w + " A picture of it goes to Anthropic, so hide anything private first.", vec![("Allow", false), ("Always allow", true)]) { return Ok(None); } on_main(move |c| { c.s.ask.yes.insert(n); }); }
    if run.stopped() { return Ok(None); } if !control::active() { doing("Looking at your screen".into()); } take(n).map(Some)
}

/// The main one first, then from left to right.
pub fn screens() -> Vec<[i32; 4]> { let mut l = crate::wall::screens(); l.sort_by_key(|r| ((r[0], r[1]) != (0, 0), r[0], r[1])); l }
fn describe(p: (f32, f32), k: f32) -> String {
    let l = screens(); let (x, y) = ((p.0 * k) as i32, (p.1 * k) as i32); if l.len() < 2 { return "There is one screen, number 1.".into(); } let at = l.iter().position(|r| x >= r[0] && x < r[2] && y >= r[1] && y < r[3]);
    let s: Vec<String> = l.iter().enumerate().map(|(i, r)| if i == 0 { "1 is the main one, with the dock and top bar".into() } else { format!("{} is {}", i + 1, if r[2] <= l[0][0] { "to its left" } else if r[0] >= l[0][2] { "to its right" } else if r[3] <= l[0][1] { "above it" } else { "below it" }) }).collect(); format!("There are {} screens: {}.{}", l.len(), s.join(", "), at.map(|a| format!(" The mouse is on screen {}.", a + 1)).unwrap_or_default())
}
/// The largest size Claude sees without shrinking the picture itself, which would shift what it points at.
fn fit(w: u32, h: u32) -> (u32, u32) { let ok = |w: u32, h: u32| { let (a, b) = (w.div_ceil(28), h.div_ceil(28)); a * 28 <= 2576 && b * 28 <= 2576 && a * b <= 4784 }; if ok(w, h) { return (w, h); } if h > w { let (y, x) = fit(h, w); return (x, y); } let shape = w as f64 / h as f64; let of = |w: u32| ((w as f64 / shape).round() as u32).max(1); let (mut lo, mut hi) = (1, w); while lo + 1 < hi { let m = (lo + hi) / 2; if ok(m, of(m)) { lo = m } else { hi = m } } (lo, of(lo)) }
/// One picture of one screen, kept in memory. Claude's own windows are left out of it, but not out of anyone else's screenshots.
fn take(n: usize) -> Result<Shot> {
    let a = screens().get(n - 1).copied().ok_or(Error::from_hresult(E_INVALIDARG))?; let hide = |on: bool| ui(move |c| for p in c.panes.iter().filter(|p| matches!(p.view, View::Ask | View::Point | View::Hand | View::Tip)) { unsafe { let _ = SetWindowDisplayAffinity(p.h, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }); } }); hide(true); for _ in 0..3 { unsafe { let _ = DwmFlush(); } }
    let (w, h) = ((a[2] - a[0]) as u32, (a[3] - a[1]) as u32); let p = sys::grab(a[0], a[1], w as i32, h as i32); hide(false); let p = p.ok_or(Error::from_hresult(E_FAIL))?; let (rw, rh) = fit(w, h); Ok(Shot { screen: n, area: a, w: rw, h: rh, jpeg: jpeg(&p, rw, rh)? })
}
fn jpeg(p: &Pic, w: u32, h: u32) -> Result<Vec<u8>> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?; let b = f.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppBGR, p.w * 4, &p.bits)?; let s = f.CreateBitmapScaler()?; s.Initialize(&b, w, h, WICBitmapInterpolationModeFant)?; let v = f.CreateFormatConverter()?; v.Initialize(&s, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        let m = CreateStreamOnHGlobal(HGLOBAL::default(), true)?; let e = f.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?; e.Initialize(&m, WICBitmapEncoderNoCache)?; let (mut fr, mut o) = (None, None); e.CreateNewFrame(&mut fr, &mut o)?; let (fr, o) = (fr.unwrap(), o.unwrap()); let mut name: Vec<u16> = "ImageQuality\0".encode_utf16().collect(); o.Write(1, &PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() }, &windows::Win32::System::Variant::VARIANT::from(0.9f32))?; fr.Initialize(&o)?; fr.SetSize(w, h)?; let mut pf = GUID_WICPixelFormat24bppBGR; fr.SetPixelFormat(&mut pf)?; fr.WriteSource(&v, std::ptr::null())?; fr.Commit()?; e.Commit()?;
        let mut st = STATSTG::default(); m.Stat(&mut st, STATFLAG_NONAME)?; let mut out = vec![0u8; st.cbSize as usize]; m.Seek(0, STREAM_SEEK_SET, None)?; let mut n = 0; m.Read(out.as_mut_ptr() as _, out.len() as u32, Some(&mut n)).ok()?; out.truncate(n as usize); Ok(out)
    }
}
/// Windows of Harbor's let clicks through where they are empty; this makes that true for a spot the real mouse isn't at yet.
pub fn see_through(p: POINT) { ui(move |c| c.through_at(p)); }
fn covers(c: &mut Core, side: i8, r: Rect) -> bool { let s = &mut c.s; let was = s.ask.side; s.ask.side = side; let p = place(s); s.ask.side = was; let t = (s.ask.tall.min(TALL - 80.) + 110.).max(200.); let q = rect(p.x + M, p.y + M + TALL - t, W, t).meet(&r); q.w > 0. && q.h > 0. }
/// Gets the bar off a spot before it is clicked, or out of the way of what is pointed at.
fn aside(c: &mut Core, r: Rect) -> bool { if !c.is_open(View::Ask) || !covers(c, c.s.ask.side, r) { return false; } for s in [0, -1, 1] { if !covers(c, s, r) { c.s.ask.side = s; return true; } } false }
pub fn make_room(p: POINT) { ui(move |c| { let k = c.s.scale; if aside(c, rect(p.x as f32 / k - 4., p.y as f32 / k - 4., 8., 8.)) { let at = place(&c.s); c.move_to(View::Ask, at); if let Some(p) = c.pane(View::Ask) { p.st.springs.remove(&id("ax")); } } }); }

// ---- the bar ----

pub fn draw(u: &mut Ui) {
    let ink = u.ink; let o = u.open; let work = u.app.ask.work.clone(); let ready = u.app.claude_state == 3; if u.st.fresh { u.st.focus = id("ask"); }
    let to = place(u.app); let x = u.go("ax", to.x, 210., 25.); if (x - u.org.0).abs() > 0.4 { u.app.later(move |c| c.move_to(View::Ask, rect(x, to.y, to.w, to.h))); }
    let mut keep = vec![]; for e in u.st.events.clone() { if matches!(e, Ev::Key(27)) { if work.is_some() { u.app.later(halt) } else { u.app.later(leave) } } else { keep.push(e); } } u.st.events = keep; let bar = 56.; let body = u.app.ask.tall.min(TALL - 110.); let tall = u.go("atall", if body > 1. { body + bar + 30. } else { bar + 20. }, 320., 29.).max(bar + 20.); let r = rect(M, M + TALL - tall, W, tall); let from = (r.mid().0, r.bottom() + 24.); let mut end = 0.; let busy = work.is_some() && u.app.motion;
    if busy { let a = u.t * 1.3; for i in 0..3 { let q = a + i as f32 * 2.094; let c = if i == 1 { mix(ink.accent, [0.45, 0.65, 1., 1.], 0.5) } else { ink.accent }; u.glow(r.mid().0 + q.cos() * r.w * 0.36, r.mid().1 + q.sin() * r.h * 0.42, 190., 76., fade(c, 0.30 * o)); } u.busy = true; }        // light drifting round it while it thinks
    menu::sheet(u, r, 26., from, o, |u, r| {
        let view = rect(r.x + 8., r.y + 10., r.w - 16., (r.h - bar - 20.).max(0.)); let inner = u.app.ask.tall; if u.app.ask.end { u.st.scroll.insert(id("abody"), 1e6); if inner > 0. { u.app.ask.end = false; } }
        u.scroll("abody", view, inner, |u, y0| { let mut y = y0; let x = view.x + 14.; let w = view.w - 28.; content(u, x, &mut y, w, ready, &work); end = y - y0; });
        let f = rect(r.x + 10., r.bottom() - bar - 10., r.w - 20., bar); u.fill(f, u.th.r(18.), u.wash(0.09)); u.line_box(f, u.th.r(18.), fade(ink.edge, 0.8), 1.); let turn = if busy { 1. + 0.12 * (u.t * 5.).sin() } else { 1. }; let c = (f.x + 27., f.mid().1); u.glow(c.0, c.1, 26., 26., fade(ink.accent, if busy { 0.6 } else { 0.35 })); u.with_move(0., 0., turn, c, 1., |u| u.shape(SPARK, c.0 - 9., c.1 - 9., 1.125, ink.accent, 0.));
        let hint = if work.is_some() { "" } else if !u.app.ask.answer.is_empty() { "Ask something else about it" } else { "Ask Claude" }; let mut send = false; if ready { u.regions.len(); send = u.input("ask", rect(f.x + 52., f.y, f.w - 156., f.h), hint, 17., false, true).enter; } else { u.text("Ask Claude", rect(f.x + 52., f.y, 200., f.h), 0, 17., fade(ink.dim, 0.6), LEFT); } let t = u.text_of("ask"); u.app.ask.text = !t.is_empty();
        let on = ready && (work.is_some() || !t.trim().is_empty()); let q = rect(f.right() - 96., f.y + 7., 42., 42.); let v = u.soft("sendon", on); if v > 0.01 { u.fill(q, u.th.r(14.), fade(ink.accent, 0.92 * v)); } let h = u.button("send", q, if work.is_some() { "Stop" } else { "Send" }, false); u.icon(if work.is_some() { "\u{E71A}" } else { "\u{E74A}" }, q, 15., mix(fade(ink.ink, 0.4), ink.on_accent(), v)); if h.click && work.is_some() { u.app.later(halt); } else if (h.click || send) && on && work.is_none() { u.set_text("ask", ""); u.app.later(move |c| go(c, &t)); }
        if u.glyph("askx", rect(f.right() - 49., f.y + 7., 42., 42.), "\u{E711}", 12., "Close", false) { u.app.later(leave); }
    }); if (u.app.ask.tall - end).abs() > 0.5 { let k = id("abody"); let at = u.st.scroll.get(&k).copied().unwrap_or(0.); if at >= u.app.ask.tall - (TALL - 110.) - 4. { u.st.scroll.insert(k, 1e6); } u.app.ask.tall = end; u.busy = true; }
}
fn say(u: &Ui, x: f32, y: &mut f32, w: f32, s: &str, size: f32, c: Color) { let h = u.block(s, 0, size, w, true).1; u.words(s, rect(x, *y, w, h + 6.), 0, size, c, LEFT); *y += h + 8.; }
fn choices(u: &mut Ui, x: f32, y: &mut f32, l: &[&str]) -> Option<usize> { let mut x = x; let mut hit = None; *y += 4.; for (i, s) in l.iter().enumerate() { let w = u.measure(s, 0, 13.5) + 30.; if if i == 0 { u.strong(("ch", s), rect(x, *y, w, 34.), s) } else { u.pill(("ch", s), rect(x, *y, w, 34.), s) } { hit = Some(i); } x += w + 8.; } *y += 44.; hit }
fn content(u: &mut Ui, x: f32, y: &mut f32, w: f32, ready: bool, work: &Option<Arc<Run>>) {
    let ink = u.ink; let a = &u.app.ask; let (asked, answer, trouble, doing) = (a.asked.clone(), a.answer.clone(), a.trouble.clone(), a.doing.clone()); let state = u.app.claude_state; if !ready { *y += 8.; if state == 0 { say(u, x, y, w, "Finding Claude on this PC", 15., ink.dim); } else { say(u, x, y, w, "Ask questions here and have things pointed out on your screen. It uses your Claude plan, through the Claude Code app.", 15., ink.ink); if choices(u, x, y, &["Set up Claude"]).is_some() { u.app.later(|c| { leave(c); c.options("Claude"); }); } } return; }
    if asked.is_empty() { return; } *y += 8.; let short: String = if asked.chars().count() > 150 { asked.chars().take(150).collect::<String>() + "…" } else { asked.clone() }; say(u, x, y, w, &short, 13.5, ink.dim); if !answer.is_empty() { say(u, x, y, w, &answer, 15., ink.ink); }
    if work.is_some() {
        if let Some(c) = &u.app.ask.card { let mut l: Vec<&str> = c.yes.iter().map(|y| y.0).collect(); l.push("Don't allow"); let s = c.words.clone(); say(u, x, y, w, &s, 15., ink.ink); if let Some(i) = choices(u, x, y, &l) && let Some(c) = u.app.ask.card.take() { if c.yes.get(i).is_some_and(|y| y.1) { u.app.set.claude_sees = true; u.app.set.save(); } let _ = c.tx.send(i < c.yes.len()); } }
        else if control::PAUSED.load(SeqCst) { say(u, x, y, w, "Paused, because you used your mouse or keyboard.", 15., ink.ink); match choices(u, x, y, &["Continue", "Stop"]) { Some(0) => control::carry_on(), Some(_) => u.app.later(halt), None => {} } }
        else { let k = if u.app.motion { 0.7 + 0.3 * (u.t * 4.).sin() } else { 1. }; say(u, x, y, w, &doing, 13.5, fade(ink.dim, k)); }
    } else if !trouble.is_empty() { say(u, x, y, w, &trouble, 15., ink.ink); if choices(u, x, y, &["Try again"]).is_some() { u.app.later(move |c| go(c, &asked)); } }
    else if !answer.is_empty() { let p = u.app.ask.pointed; let l: &[&str] = if p { &["Next step", "New question"] } else { &["New question"] }; match choices(u, x, y, l) { Some(0) if p => u.app.later(|c| go(c, "Done. What's next?")), Some(_) => u.app.later(|c| { std::thread::spawn(claude::clear); point_clear(c); let a = &mut c.s.ask; a.asked.clear(); a.answer.clear(); a.pointed = false; a.side = 0; c.touch(View::Ask); }), None => {} } }
}

// ---- pointing: only drawn, so clicks go straight through and your mouse is never touched ----

#[derive(Default)] pub struct Point { area: [i32; 4], on: RECT, label: String, from: (f32, f32), under: isize, was: RECT, beats: u32 }
const ARROW: &str = "M0 0 L7.2 21.5 L11.6 12.4 L21 8.6 Z";
pub fn point_place(s: &Shared) -> Rect { let (a, k) = (s.point.area, s.scale); rect(a[0] as f32 / k, a[1] as f32 / k, (a[2] - a[0]) as f32 / k, (a[3] - a[1]) as f32 / k) }
fn start(s: &Shared) -> (f32, f32) { let p = place(s); (p.x + p.w / 2., p.bottom() - M - 38.) }
fn point_clear(c: &mut Core) { c.close(View::Point); }
pub fn point(on: &Shot, b: [i32; 4], label: String) { let (a, w, h) = (on.area, on.w as f64, on.h as f64); let (kx, ky) = ((a[2] - a[0]) as f64 / w, (a[3] - a[1]) as f64 / h); let r = RECT { left: a[0] + (b[0] as f64 * kx) as i32, top: a[1] + (b[1] as f64 * ky) as i32, right: a[0] + (b[2] as f64 * kx).ceil() as i32, bottom: a[1] + (b[3] as f64 * ky).ceil() as i32 };
    ui(move |c| { if c.s.ask.work.as_ref().is_none_or(|w| w.stopped()) { return; } let k = c.s.scale; let from = start(&c.s); aside(c, rect(r.left as f32 / k - 30., r.top as f32 / k - 60., (r.right - r.left) as f32 / k + 60., (r.bottom - r.top) as f32 / k + 120.)); c.drop_pane(View::Point); c.s.point = Point { area: a, on: r, label, from, ..Default::default() }; c.open(View::Point); c.s.ask.pointed = true; c.touch(View::Ask); }); }
fn arrow(u: &Ui, x: f32, y: f32, a: f32) { let c = u.ink.accent; u.glow(x + 9., y + 11., 30., 30., fade(c, 0.5 * a)); u.shape(ARROW, x + 1.5, y + 2.5, 1., [0., 0., 0., 0.35 * a], 2.5); u.shape(ARROW, x, y, 1., fade(c, a), 0.); u.shape(ARROW, x, y, 1., [1., 1., 1., a], 1.8); }
pub fn point_draw(u: &mut Ui) {
    let k = u.app.scale; let p = &u.app.point; let (on, label, a0) = (p.on, p.label.clone(), p.area); let from = (p.from.0 - u.org.0, p.from.1 - u.org.1); let t = rect((on.left - a0[0]) as f32 / k, (on.top - a0[1]) as f32 / k, (on.right - on.left) as f32 / k, (on.bottom - on.top) as f32 / k); let ink = u.ink; let r = t.inset(-7., -7.).meet(&rect(3., 3., u.w - 6., u.h - 6.)); let rd = 14f32.min(r.h / 2.);
    let tip = if t.w < 24. { (t.x + t.w * 0.6, t.y + t.h * 0.6) } else { ((t.x + t.w * 0.72).min(t.right() - 4.), (t.y + t.h * 0.62).min(t.bottom() - 3.)) }; let from = (from.0.clamp(0., u.w), from.1.clamp(0., u.h)); let far = (tip.0 - from.0).hypot(tip.1 - from.1); let e = if u.app.motion { u.t - u.st.born } else { 9. }; let dur = ((300. + far * 0.45) / 1000.).clamp(0.38, 0.9); let o = u.open.clamp(0., 1.);
    let f = (e / dur).clamp(0., 1.); let s = |x: f32| if x < 0.5 { 4. * x * x * x } else { 1. - (-2. * x + 2.).powi(3) / 2. }; let at = (from.0 + (tip.0 - from.0) * s(f), from.1 + (tip.1 - from.1) * (1. - (1. - f) * (1. - f))); if f < 1. { for i in 1..=7 { let g = (f - i as f32 * 0.022).max(0.); let q = (from.0 + (tip.0 - from.0) * s(g), from.1 + (tip.1 - from.1) * (1. - (1. - g) * (1. - g))); u.disc(q.0 + 5., q.1 + 7., 5. - i as f32 * 0.6, fade(ink.accent, 0.22 * o)); } }
    let l = e - dur + 0.11; let ra = (l / 0.2).clamp(0., 1.) * o; if ra > 0. { let x = (l / 0.42).clamp(0., 1.); let big = 1. + (26. / r.w.max(40.)) * (1. - x) * (1. - x) * (1. - 1.7 * x * x).max(-0.3); let q = rect(r.mid().0 - r.w * big / 2., r.mid().1 - r.h * big / 2., r.w * big, r.h * big); let beat = 0.5 + 0.5 * (u.t * 3.).sin(); for i in 0..4 { let g = 2. + i as f32 * 3.5; u.line_box(q.inset(-g, -g), rd + g, fade(ink.accent, (0.22 - i as f32 * 0.05) * ra * (0.6 + 0.4 * beat)), 3.5); } u.line_box(q.inset(-1.5, -1.5), rd + 1.5, [0., 0., 0., 0.55 * ra], 1.5); u.line_box(q.inset(3., 3.), (rd - 3.).max(0.), [0., 0., 0., 0.55 * ra], 1.5); u.line_box(q, rd, fade(ink.accent, ra), 3.); }
    let pa = ((l - 0.13) / 0.22).clamp(0., 1.) * o; if !label.is_empty() && pa > 0. { let (w, h) = u.block(&label, 1, 14., 320., true); let (w, h) = (w.min(320.) + 28., h + 16.); let below = r.bottom().max(tip.1 + 22.) + 8.; let y = if below + h < u.h - 8. { below } else { (r.y - h - 8.).max(8.) }; let q = rect((r.mid().0 - w / 2.).clamp(8., (u.w - w - 8.).max(8.)), y + (1. - pa) * 8., w, h); u.fill(q.inset(-1., -1.), u.th.r(14.), [0., 0., 0., 0.3 * pa]); u.fill(q, u.th.r(13.), fade([ink.glass[0], ink.glass[1], ink.glass[2], 0.95], pa)); u.line_box(q, u.th.r(13.), fade(ink.accent, 0.6 * pa), 1.); u.words(&label, rect(q.x + 14., q.y + 8., q.w - 26., q.h), 1, 14., fade(ink.ink, pa), LEFT); }
    arrow(u, at.0, at.1, o); if u.app.motion { u.busy = true; }
}
/// Goes away once you click the thing, or when the window it was on moves, closes or is covered.
pub fn point_watch(c: &mut Core) {
    if !c.is_open(View::Point) { return; } let on = c.s.point.on; let now = unsafe { GetAsyncKeyState(1) } != 0; let p = sys::cursor(); let p0 = &mut c.s.point; p0.beats += 1; if now && p0.beats > 1 && p.x >= on.left - 8 && p.x <= on.right + 8 && p.y >= on.top - 8 && p.y <= on.bottom + 8 { point_clear(c); return; }
    let mid = POINT { x: (on.left + on.right) / 2, y: (on.top + on.bottom) / 2 }; let top = unsafe { GetAncestor(WindowFromPoint(mid), GA_ROOT) }; let mut r = RECT::default(); if p0.beats == 2 { p0.under = top.0 as isize; unsafe { let _ = GetWindowRect(top, &mut p0.was); } return; } if p0.beats < 2 || p0.under == 0 { return; } let (under, was) = (p0.under, p0.was); if c.panes.iter().any(|p| p.h == top) { return; } if top.0 as isize != under || unsafe { GetWindowRect(top, &mut r).is_err() } || r != was { point_clear(c); }
}

// ---- its pointer while it works. Yours stays yours, apart from the blink a click takes ----

#[derive(Default)] pub struct Hand { pub at: (f32, f32), from: (f32, f32), to: (f32, f32), t0: f32, dur: f32, tap: f32, placed: bool }
pub fn hand_place(s: &Shared) -> Rect { let p = s.hand.at; rect(p.0 / s.scale - 32., p.1 / s.scale - 32., 84., 84.) }
/// Glides there, and returns once it has arrived.
pub fn hand_go(p: POINT) { let d = ui(move |c| { point_clear(c); let k = c.s.scale; let s = start(&c.s); let now = c.s.now; let m = c.s.motion; let h = &mut c.s.hand; if !h.placed { h.at = (s.0 * k, s.1 * k); h.placed = true; h.tap = -9.; } h.from = h.at; h.to = (p.x as f32, p.y as f32); let far = (h.to.0 - h.from.0).hypot(h.to.1 - h.from.1); h.dur = if !m || far < 3. { 0.001 } else { ((160. + far * 0.26) / 1000.).clamp(0.18, 0.52) }; h.t0 = now; let d = h.dur; c.open(View::Hand); c.touch(View::Hand); d }).unwrap_or(0.); std::thread::sleep(Duration::from_secs_f32(d + 0.05)); }
pub fn hand_jump(p: POINT) { on_main(move |c| { let h = &mut c.s.hand; h.at = (p.x as f32, p.y as f32); h.from = h.at; h.to = h.at; h.dur = 0.001; c.touch(View::Hand); }); }
pub fn hand_tap() { on_main(|c| { c.s.hand.tap = c.s.now; c.touch(View::Hand); }); } pub fn hand_rest() { on_main(|c| { c.s.hand.placed = false; c.close(View::Hand); }); }
pub fn hand_draw(u: &mut Ui) {
    let t = u.t; let h = &mut u.app.hand; let f = ((t - h.t0) / h.dur.max(0.001)).clamp(0., 1.); let k = if f < 0.5 { 4. * f * f * f } else { 1. - (-2. * f + 2.).powi(3) / 2. }; let (dx, dy) = (h.to.0 - h.from.0, h.to.1 - h.from.1); let far = dx.hypot(dy).max(1.); let arc = (std::f32::consts::PI * k).sin() * (far * 0.08).min(40.); h.at = if f >= 1. { h.to } else { (h.from.0 + dx * k - dy / far * arc, h.from.1 + dy * k + dx / far * arc) }; let tap = t - h.tap; if f < 1. || tap < 0.34 { u.busy = true; }       // a slight curve, as a hand would
    let at = hand_place(u.app); if (at.x - u.org.0).abs() + (at.y - u.org.1).abs() > 0.3 { u.app.later(move |c| c.move_to(View::Hand, at)); u.busy = true; } let c = u.ink.accent; if tap < 0.32 { let e = 1. - (1. - tap / 0.32).powi(3); let r = 5. + 14. * e; u.line_box(rect(32. - r, 32. - r, r * 2., r * 2.), r, fade(c, 0.95 * (1. - tap / 0.32)), 3.); } arrow(u, 32., 32., u.open.clamp(0., 1.));
}
