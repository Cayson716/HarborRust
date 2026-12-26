//! Windows on screen, the loop that draws them, and everything they share.
use crate::{access, bar, desk, dock, gfx::*, menu, set::Settings, sys::{self, Win}, theme::*, tray, ui::*, wall::Wall};
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::Rc, sync::{Mutex, OnceLock, atomic::{AtomicU32, Ordering::Relaxed}, mpsc::{Receiver, Sender, channel}}, time::Instant};
use windows::{Win32::{Foundation::*, Graphics::{Direct2D::Common::*, Dwm::*, Gdi::*}, Media::*, System::{LibraryLoader::GetModuleHandleW, Threading::*}, UI::{Accessibility::*, Controls::WM_MOUSELEAVE, HiDpi::*, Input::{KeyboardAndMouse::*, *}, Shell::*, WindowsAndMessaging::*}}, core::*};
use windows_numerics::Matrix3x2;

pub type Job = Box<dyn FnOnce(&mut Core) + Send>;
pub enum Act { Launcher, Panel(bool), Overview, DeskMenu, Do(Job) }
static OUT: OnceLock<Mutex<Sender<Act>>> = OnceLock::new(); static MAIN: AtomicU32 = AtomicU32::new(0);
/// Hands something to the interface from any thread.
pub fn wake(a: Act) { if let Some(o) = OUT.get() { let _ = o.lock().unwrap().send(a); unsafe { let _ = PostThreadMessageW(MAIN.load(Relaxed), WM_APP, WPARAM(0), LPARAM(0)); } } }
pub fn on_main(f: impl FnOnce(&mut Core) + Send + 'static) { wake(Act::Do(Box::new(f))) }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)] pub enum View { Bar, Dock, BarOn(u8), DockOn(u8), Tip, Menu, Launcher, Panel, Options, Widget(u8), Back, Thumbs, Overview, Setup }
impl View {
    fn title(&self) -> &'static str { match self { View::Bar | View::BarOn(_) => "Harbor bar", View::Dock | View::DockOn(_) => "Harbor dock", View::Tip => "Harbor tip", View::Menu => "Harbor menu", View::Launcher => "Harbor launcher", View::Panel => "Quick settings", View::Options => "Harbor settings", View::Widget(i) => crate::widgets::KINDS[*i as usize].1, View::Back => "Harbor backdrop", View::Thumbs => "Harbor previews", View::Overview => "All windows", View::Setup => "Harbor setup" } }
    fn takes_keys(&self) -> bool { matches!(self, View::Menu | View::Launcher | View::Panel | View::Options | View::Overview | View::Setup) }
    pub fn is_bar(&self) -> bool { matches!(self, View::Bar | View::BarOn(_)) }
    pub fn is_dock(&self) -> bool { matches!(self, View::Dock | View::DockOn(_)) }
    /// The screen a bar or dock belongs to. The main one is 0.
    pub fn screen(&self) -> usize { match self { View::BarOn(n) | View::DockOn(n) => *n as usize, _ => 0 } }
    pub fn on_desktop(&self) -> bool { matches!(self, View::Widget(_)) }
    /// Closes as soon as you go elsewhere.
    fn brief(&self) -> bool { matches!(self, View::Tip | View::Menu | View::Launcher | View::Panel) }
    /// Only ever drawn: the mouse goes straight through.
    fn ghost(&self) -> bool { matches!(self, View::Tip | View::Back | View::Thumbs) }
}

pub struct Tip { pub text: String, pub near: Rect, pub since: f32, pub seen: f32 }
/// What every window can see and change while it draws.
pub struct Shared {
    pub set: Settings, pub motion: bool, pub th: &'static Theme, pub paint: Paint, pub goal: Paint, pub wins: Vec<Win>, pub front: Option<RECT>, pub front_win: isize, pub full: bool, pub game: isize, pub screens: Vec<Rect>, pub fulls: Vec<bool>, pub on: usize, pub rects: Vec<(RECT, bool)>, pub w: f32, pub h: f32, pub scale: f32, pub zooms: Vec<f32>, pub ids: Vec<String>, pub now: f32, pub acts: Vec<Box<dyn FnOnce(&mut Core)>>, pub tip: Option<Tip>, pub blink: bool, pub cursor: (f32, f32),
    pub vol: Option<(i32, bool)>, pub net: u8, pub bat: Option<(u8, bool)>, pub time: String, pub date: String, pub busy_text: String, pub front_name: String, pub band: [f32; 64], pub level: f32, pub names: HashMap<String, String>, pub popups: Vec<View>, pub test: bool,
    pub dock: dock::Dock, pub tray: tray::Tray, pub menu: menu::Menu, pub launch: crate::launch::Launch, pub panel: crate::panel::Panel, pub media: crate::media::Media, pub widgets: crate::widgets::Widgets, pub opt: crate::opt::Opt, pub over: crate::over::Over, pub setup: crate::setup::Setup, icons: HashMap<String, Option<Pic>>,
}
impl Shared {
    pub fn later(&mut self, f: impl FnOnce(&mut Core) + 'static) { self.acts.push(Box::new(f)); }
    pub fn want_tip(&mut self, name: &str, near: Rect, since: f32, now: f32) { if self.popups.contains(&View::Menu) { return; } if let Some(t) = &mut self.tip && t.text == name { t.seen = now; t.near = near; return; } self.tip = Some(Tip { text: name.into(), near, since, seen: now }); }
    /// Whether a real window reaches onto a screen, more than just its invisible edge.
    pub fn meets(&self, n: usize, r: &RECT) -> bool { let (k, s) = (self.scale, self.screens[n]); let w = (r.right as f32).min(s.right() * k) - (r.left as f32).max(s.x * k); let h = (r.bottom as f32).min(s.bottom() * k) - (r.top as f32).max(s.y * k); w > 20. && h > 20. }
    pub fn screen_at(&self, p: (f32, f32)) -> usize { self.screens.iter().position(|r| r.has(p)).unwrap_or(0) }
    /// The dock's size on a screen: its own, or the general one for a monitor that has none yet.
    pub fn dock_size(&self, n: usize) -> f32 { self.ids.get(n).and_then(|i| self.set.dock_sizes.get(i)).copied().unwrap_or(self.set.dock_size).clamp(32., 64.) }
    pub fn set_dock_size(&mut self, n: usize, v: f32) {
        // the others keep what they have, so only this one changes
        for i in 0..self.ids.len() { let now = if i == n { v } else { self.dock_size(i) }; self.set.dock_sizes.insert(self.ids[i].clone(), now); } if n == 0 { self.set.dock_size = v; } self.set.save();
    }
    /// What to call a screen: where it stands next to the main one, and its resolution.
    pub fn screen_name(&self, n: usize) -> (String, String) {
        let name = |n: usize| { let (a, b) = (self.screens[0].mid(), self.screens[n].mid()); let (x, y) = (b.0 - a.0, b.1 - a.1); if n == 0 { "Main screen" } else if x.abs() >= y.abs() { if x < 0. { "Left screen" } else { "Right screen" } } else if y < 0. { "Upper screen" } else { "Lower screen" } };
        let me = name(n); let (same, before) = ((1..self.screens.len()).filter(|i| name(*i) == me).count(), (1..n).filter(|i| name(*i) == me).count()); let r = self.screens[n]; let k = self.scale; (if same > 1 { format!("{me} {}", before + 1) } else { me.into() }, format!("{:.0} \u{D7} {:.0}", r.w * k, r.h * k))
    }
    pub fn bar_h(&self) -> f32 { self.th.bar_h }
    /// An app's or file's icon. The first time it is looked up in the background and shows a moment later.
    pub fn icon_of(&mut self, p: &str) -> Option<Pic> { if let Some(i) = self.icons.get(p) { return i.clone(); } self.icons.insert(p.into(), None); let p = p.to_string(); std::thread::spawn(move || { sys::com(); let i = sys::icon(&p, 64); on_main(move |c| { c.s.icons.insert(p, i); c.touch_all(); }); }); None }
    pub fn sound(&self, b: usize) -> f32 { self.band[b.min(63)] }
}

pub struct Pane { pub view: View, pub h: HWND, surf: Option<Surface>, pub st: State, pub at: Rect, pub shown: bool, pub dirty: bool, busy: bool, slow: bool, drawn: f32, panels: Vec<Panel>, through: Option<bool>, pub closing: bool, org: (f32, f32), tracking: bool, pub z: f32, pub px: [i32; 4] }
impl Pane { pub fn pixels(&self, g: &Gfx) -> Option<(u32, u32, Vec<u8>)> { crate::test::read(g, &self.surf.as_ref()?.backbuffer()?).ok() } }
pub struct Core { pub g: Rc<Gfx>, pub s: Shared, pub panes: Vec<Pane>, pub wall: Wall, pub quit: bool, rx: Receiver<Act>, t0: Instant, guard: Option<std::process::Child>, was: (bool, bool), reserved: Vec<(isize, [i32; 4])>, asked: u8, seen: Vec<([i32; 4], f32)>, big: Vec<RECT>, taskbar_up: u32, taskbar: isize }

thread_local! { static EVENTS: RefCell<Vec<(isize, u32, usize, isize)>> = const { RefCell::new(vec![]) }; static MOVED: Cell<bool> = const { Cell::new(false) }; static LOW: RefCell<Vec<isize>> = const { RefCell::new(vec![]) }; }

fn mods() -> (bool, bool, bool) { unsafe { (GetKeyState(0x11) < 0, GetKeyState(0x10) < 0, GetKeyState(0x12) < 0) } }
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let push = |m: u32| { let w = if m == WM_KEYDOWN { let k = mods(); w.0 & 0xFFFF | (k.0 as usize) << 16 | (k.1 as usize) << 17 | (k.2 as usize) << 18 } else { w.0 }; EVENTS.with(|e| e.borrow_mut().push((h.0 as isize, m, w, l.0))) };     // Ctrl, Shift and Alt as they were at the press; they may be up again by the time it is handled
    unsafe {
        match m {
            WM_GETOBJECT => return access::root(h, w, l), WM_CLOSE => { push(m); return LRESULT(0); } WM_MOUSEACTIVATE => { if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 != 0 { return LRESULT(MA_NOACTIVATE as isize); } }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONDBLCLK => { SetCapture(h); push(m); return LRESULT(0); } WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => { push(m); let _ = ReleaseCapture(); return LRESULT(0); }
            WM_MOUSEMOVE | WM_MOUSEWHEEL | WM_KEYDOWN | WM_CHAR | WM_ACTIVATE | WM_DROPFILES | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_CAPTURECHANGED | 0x8001 => { push(m); if m != WM_ACTIVATE { return LRESULT(0); } }
            WM_SYSKEYDOWN if w.0 != 0x73 => push(WM_KEYDOWN), WM_MOUSELEAVE => { push(m); return LRESULT(0); } WM_SETCURSOR => { SetCursor(LoadCursorW(None, IDC_ARROW).ok()); return LRESULT(1); }
            WM_WINDOWPOSCHANGING => { if LOW.with(|l| l.borrow().contains(&(h.0 as isize))) { let p = &mut *(l.0 as *mut WINDOWPOS); if !p.flags.contains(SWP_NOZORDER) { p.hwndInsertAfter = HWND_BOTTOM; } } }       // widgets stay under your windows, even while you type in one
            WM_INPUT => { MOVED.set(true); } WM_ERASEBKGND => return LRESULT(1), WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => push(m), m if m >= 0xC000 => push(m), _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}

fn clock(s: &mut Shared) {
    use windows::Win32::Globalization::*; unsafe { let mut b = [0u16; 80]; let str = |b: &[u16], n: i32| String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]);
        let n = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, None, Some(&mut b)); s.time = str(&b, n); let n = GetLocaleInfoEx(PCWSTR::null(), LOCALE_SSHORTDATE, Some(&mut b)); let us = str(&b, n).starts_with('M'); let n = GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), None, if us { w!("ddd, MMM d") } else { w!("ddd d MMM") }, Some(&mut b), None); s.date = str(&b, n); }
}
fn network_row() -> Option<windows::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2> {
    use windows::Win32::{NetworkManagement::IpHelper::*, Networking::WinSock::*}; unsafe { let mut i = 0u32; let to = SOCKADDR_IN { sin_family: AF_INET, sin_addr: IN_ADDR { S_un: IN_ADDR_0 { S_addr: u32::from_le_bytes([1, 1, 1, 1]) } }, ..Default::default() }; if GetBestInterfaceEx(&to as *const _ as _, &mut i) != 0 { return None; } let mut r = MIB_IF_ROW2 { InterfaceIndex: i, ..Default::default() }; if GetIfEntry2(&mut r).0 != 0 { return None; } Some(r) }
}
/// 0 none, 1 cable, 2 Wi-Fi.
fn network() -> u8 { network_row().map_or(0, |r| if r.Type == 71 { 2 } else { 1 }) }
/// Bytes in and out so far.
pub fn traffic() -> (u64, u64) { network_row().map_or((0, 0), |r| (r.InOctets, r.OutOctets)) }

fn screens_of(k: f32) -> Vec<Rect> { let v: Vec<Rect> = crate::wall::displays().iter().map(|(r, _)| rect(r[0] as f32 / k, r[1] as f32 / k, (r[2] - r[0]) as f32 / k, (r[3] - r[1]) as f32 / k)).collect(); if v.is_empty() { vec![rect(0., 0., 800., 600.)] } else { v } }
fn make(set: Settings) -> Result<Core> {
    let early = Instant::now();
    let (tx, rx) = channel(); let _ = OUT.set(Mutex::new(tx)); MAIN.store(unsafe { GetCurrentThreadId() }, Relaxed); let g = Rc::new(Gfx::new()?);
    let seen = crate::wall::displays(); let (r, scale) = seen[0]; let (w, h) = (r[2] - r[0], r[3] - r[1]); let th = theme(&set.theme); let paint = Paint::of(look_named(&set.look), sys::accent());
    unsafe { let i = GetModuleHandleW(None)?; RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: i.into(), lpszClassName: w!("HarborRust"), hIcon: LoadIconW(Some(i.into()), PCWSTR(1 as _)).unwrap_or_default(), ..Default::default() }); timeBeginPeriod(1); }
    let wall = Wall::new(&g, w as u32, h as u32)?; let test = std::env::var("HARBOR_TEST").is_ok_and(|v| v == "1");
    let s = Shared { motion: sys::motion(), th, paint, goal: paint, wins: vec![], front: None, front_win: 0, full: false, game: 0, screens: screens_of(scale), fulls: vec![], on: 0, rects: vec![], w: w as f32 / scale, h: h as f32 / scale, scale, zooms: seen.iter().map(|s| s.1 / scale).collect(), ids: crate::wall::ids(), now: 0., acts: vec![], tip: None, blink: false, cursor: (0., 0.), vol: None, net: 1, bat: None, time: String::new(), date: String::new(), busy_text: String::new(), front_name: "Desktop".into(), band: [0.; 64], level: 0., names: Default::default(), popups: vec![], test, dock: Default::default(), tray: Default::default(), menu: Default::default(), launch: Default::default(), panel: Default::default(), media: Default::default(), widgets: Default::default(), opt: Default::default(), over: Default::default(), setup: Default::default(), icons: Default::default(), set };
    Ok(Core { g, s, panes: vec![], wall, quit: false, rx, t0: early, guard: None, was: (false, false), reserved: vec![], asked: 0, seen, big: vec![], taskbar_up: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }, taskbar: sys::taskbar().0 as isize })
}
fn follow_mouse(h: HWND) -> Result<()> { unsafe { RegisterRawInputDevices(&[RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: h }], size_of::<RAWINPUTDEVICE>() as u32) } }
/// The setup window alone: no bar, no dock, and Windows' own desktop left as it is.
pub fn run_setup(kind: crate::setup::Kind) -> Result<()> {
    let mut c = make(Settings { hide_taskbar: false, hide_icons: false, ..Default::default() })?; c.s.setup = crate::setup::new(kind); let at = c.place(View::Setup); let k = c.s.scale; c.wall.resize((at.w * k).ceil() as u32, (at.h * k).ceil() as u32); c.wall.alone();
    let r = c.turn(); unsafe { timeEndPeriod(1); } r
}
pub fn run() -> Result<()> {
    let mut c = make(Settings::load())?; let test = c.s.test;
    let t0 = c.t0; let mark = |n: &str| if test { sys::log(format!("{n} at {} ms", t0.elapsed().as_millis())) }; c.take_over(); mark("taken over"); clock(&mut c.s); c.s.dock.load(&mut c.s.set); let n = c.s.screens.len(); c.s.dock.fit(n); c.open(View::Bar); mark("dock loaded"); c.open(View::Dock); c.sides(); c.reserve(); mark("bars up");
    desk::OWN_START.store(c.s.set.own_start, Relaxed); desk::HIDE_ICONS.store(c.s.set.hide_icons, Relaxed); c.scene(); if crate::wall::quiet() { crate::launch::load(&mut c); c.widgets(); return c.turn(); }
    let desk = desk::start(); tray::start(); crate::media::start(); crate::widgets::start(); crate::launch::load(&mut c); c.widgets(); crate::update::start(); mark("started");
    follow_mouse(c.pane(View::Bar).unwrap().h)?;
    let _ = std::thread::Builder::new().name("windows".into()).spawn(|| { sys::com(); let mut t = sys::Tracker::default(); loop { let l = t.scan(); on_main(move |c| c.windows(l)); std::thread::sleep(std::time::Duration::from_millis(500)); } });
    let _ = std::thread::Builder::new().name("levels".into()).spawn(|| { sys::com(); loop { let (v, b, n) = (sys::volume(), sys::battery(), network()); on_main(move |c| if (c.s.vol, c.s.bat, c.s.net) != (v, b, n) { (c.s.vol, c.s.bat, c.s.net) = (v, b, n); c.touch(View::Bar); }); std::thread::sleep(std::time::Duration::from_millis(1000)); } });
    let r = c.turn(); crate::widgets::flush(&mut c); crate::panel::stop(); desk::stop(); tray::stop(); let _ = desk.join(); c.give_back(); unsafe { timeEndPeriod(1); } r
}

impl Core {
    pub fn pane(&mut self, v: View) -> Option<&mut Pane> { self.panes.iter_mut().find(|p| p.view == v) }
    pub fn is_open(&self, v: View) -> bool { self.panes.iter().any(|p| p.view == v && p.shown && !p.closing) }
    pub fn touch(&mut self, v: View) { if v == View::Bar || v == View::Dock { for p in &mut self.panes { if v == View::Bar && p.view.is_bar() || v == View::Dock && p.view.is_dock() { p.dirty = true; } } return; } if let Some(p) = self.pane(v) { p.dirty = true; } }
    pub fn touch_all(&mut self) { for p in &mut self.panes { p.dirty = true; } }
    fn now(&self) -> f32 { self.t0.elapsed().as_secs_f32() }

    /// How much larger a window is drawn than on the main screen. Every screen has its own scaling, and a window too big for its screen shrinks to fit.
    fn zoom(&self, v: View) -> f32 {
        let s = &self.s; let of = |n: usize| s.zooms.get(n).copied().unwrap_or(1.); let fit = |n: usize, w: f32, h: f32| { let z = of(n); let r = s.screens[n]; z * ((r.w / z - 16.) / w).min((r.h / z - s.bar_h() - 20.) / h).clamp(0.4, 1.) };
        match v { View::Tip => of(s.tip.as_ref().map_or(0, |t| s.screen_at(t.near.mid()))), View::Menu => of(s.screen_at(s.menu.at)), View::Launcher | View::Panel => of(s.on), View::Options => fit(s.on, crate::opt::W, crate::opt::H), View::Setup => fit(0, crate::setup::W, crate::setup::H), _ => of(v.screen()) }
    }
    /// Where a window goes, in the main screen's units.
    fn place(&self, v: View) -> Rect {
        let s = &self.s; let z = self.zoom(v); let n = match v { View::Launcher | View::Panel | View::Options => s.on, _ => v.screen() }; let o = s.screens.get(n).copied().unwrap_or(rect(0., 0., s.w, s.h)); let (w, h, bar) = (o.w / z, o.h / z, s.bar_h()); let left = s.th.side == Side::Left;
        // laid out in the window's own units from the corner of its screen
        let r = match v {
            View::Bar | View::BarOn(_) => rect(0., 0., w, bar + 34.), View::Dock | View::DockOn(_) => if left { rect(0., bar, 300., h - bar) } else { rect(0., h - 196., w, 196.) },
            View::Launcher => { use crate::launch::*; let under = if left || s.fulls.get(s.on) == Some(&true) { 34. } else { s.dock_size(s.on) + 62. } - 2.; let tall = H.min(h - under - bar - 10.); rect((w - W) / 2. - M, h - under - tall - M, W + 2. * M, tall + 2. * M) }
            View::Panel => { use crate::panel::*; rect(w - W - 12. - M, bar + 8. - M, W + 2. * M, h - bar - 110. + 2. * M) }
            View::Options => { use crate::opt::*; rect((w - W) / 2. - M, ((h - H) / 2. - 10.).max(bar + 6.) - M, W + 2. * M, H + 2. * M) } View::Setup => { use crate::setup::*; rect((w - W) / 2. - M, (h - H) / 2. - 10. - M, W + 2. * M, H + 2. * M) }
            View::Tip => return rect(0., 0., 420. * z, 74. * z), View::Menu => return s.menu.place(z), View::Widget(i) => return crate::widgets::place(s, i as usize), View::Back | View::Thumbs | View::Overview => return crate::over::whole(s.scale),
        };
        rect(o.x + r.x * z, o.y + r.y * z, r.w * z, r.h * z)
    }
    pub fn open(&mut self, v: View) {
        let at = self.place(v); let z = self.zoom(v); let t = self.now(); let k = self.s.scale; if let Some(p) = self.panes.iter_mut().find(|p| p.view == v) { p.closing = false; if p.shown { p.dirty = true; return; } }
        else {
            let app = v == View::Setup; let top = !v.on_desktop() && !app; let mut ex = WS_EX_NOREDIRECTIONBITMAP | if app { WS_EX_APPWINDOW } else { WS_EX_TOOLWINDOW } | WS_EX_LAYERED | WS_EX_TRANSPARENT; if top { ex |= WS_EX_TOPMOST; } if !v.takes_keys() && v != View::Widget(4) { ex |= WS_EX_NOACTIVATE; }
            let h = unsafe { CreateWindowExW(ex, w!("HarborRust"), &HSTRING::from(v.title()), WS_POPUP, 0, 0, 10, 10, None, None, GetModuleHandleW(None).ok().map(|m| m.into()), None) }; let Ok(h) = h else { sys::log("could not make a window"); return };
            unsafe { let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA); if v.on_desktop() { LOW.with(|l| l.borrow_mut().push(h.0 as isize)); SetWindowLongPtrW(h, GWLP_HWNDPARENT, FindWindowW(w!("Progman"), None).unwrap_or_default().0 as isize); } if v.is_dock() { DragAcceptFiles(h, true); } }
            self.panes.push(Pane { view: v, h, surf: None, st: State::default(), at, shown: false, dirty: true, busy: false, slow: false, drawn: 0., panels: vec![], through: Some(true), closing: false, org: (0., 0.), tracking: false, z: 1., px: [0; 4] });
        }
        let g = self.g.clone(); let p = self.panes.iter_mut().find(|p| p.view == v).unwrap(); p.at = at; p.shown = true; p.dirty = true; p.st.born = t; p.st.fresh = true; p.st.springs.clear(); p.org = (at.x * k, at.y * k); p.z = z; p.px = pixels(&at, k); let [x, y, pw, ph] = p.px; let (w, h) = (pw as u32, ph as u32);
        if p.surf.is_none() { match Surface::new(&g, p.h, w, h, true) { Ok(s) => p.surf = Some(s), Err(e) => { sys::log(format!("surface {v:?}: {e}")); return; } } } else if let Some(s) = &mut p.surf { let _ = s.resize(w, h); }
        let h = p.h; unsafe { let _ = SetWindowPos(h, Some(if v.on_desktop() { HWND_BOTTOM } else if v == View::Setup { HWND_TOP } else { HWND_TOPMOST }), x, y, pw, ph, if crate::wall::quiet() { SWP_NOACTIVATE } else { SWP_NOACTIVATE | SWP_SHOWWINDOW }); }
        if v.brief() && !self.s.popups.contains(&v) { self.s.popups.push(v); } self.draw(v); if v.takes_keys() { sys::take_keyboard(h); if self.s.game != 0 { unsafe { let _ = ClipCursor(None); } } }
    }
    pub fn close(&mut self, v: View) { if let Some(p) = self.pane(v) && p.shown { p.closing = true; p.dirty = true; } self.s.popups.retain(|x| *x != v); }
    pub fn toggle(&mut self, v: View) { if self.is_open(v) { self.close(v) } else { self.open(v) } }
    /// Moves or resizes a window that is already open.
    pub fn refit(&mut self, v: View) {
        let at = self.place(v); let z = self.zoom(v); let k = self.s.scale; let Some(p) = self.pane(v) else { return }; let px = pixels(&at, k); if p.at == at && p.px == px && p.z == z || !p.shown { return; } let resized = p.px[2..] != px[2..]; p.at = at; p.z = z; p.px = px; p.org = (at.x * k, at.y * k); let [x, y, w, h] = px;
        unsafe { let _ = SetWindowPos(p.h, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER); } if resized && let Some(s) = &mut p.surf { let _ = s.resize(w as u32, h as u32); } p.dirty = true;
    }
    pub fn move_to(&mut self, v: View, at: Rect) { let k = self.s.scale; if let Some(p) = self.pane(v) { p.at = at; p.org = (at.x * k, at.y * k); (p.px[0], p.px[1]) = ((at.x * k).round() as i32, (at.y * k).round() as i32); let (h, o) = (p.h, p.px); p.dirty = true; unsafe { let _ = SetWindowPos(h, None, o[0], o[1], 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE); } } }
    pub fn close_popups(&mut self) { for v in self.s.popups.clone() { self.close(v); } }

    // ---- drawing ----

    fn draw(&mut self, v: View) {
        let t = self.now(); let g = self.g.clone(); let s = &mut self.s; s.now = t; let Some(p) = self.panes.iter_mut().find(|p| p.view == v) else { return }; let Some(surf) = p.surf.as_mut() else { return };
        let dt = (t - p.st.springs.get(&0).map(|x| x.at).unwrap_or(t - 0.016)).clamp(0.001, 0.05); p.st.springs.insert(0, Spring { at: t, ..Default::default() }); p.st.frame += 1; let events = !p.st.events.is_empty(); p.st.mods = p.st.held.take().unwrap_or_else(mods);
        surf.begin(); let k = s.scale * p.z; let z = p.z; let brush = unsafe { surf.dc.SetTransform(&Matrix3x2 { m11: k, m12: 0., m21: 0., m22: k, m31: 0., m32: 0. }); surf.dc.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None).unwrap() }; let dc = surf.dc.clone();
        let (ink, th) = (s.paint, s.th); let mut u = Ui { g: &g, dc: &dc, brush, w: p.at.w / z, h: p.at.h / z, scale: k, z, t, dt, st: &mut p.st, app: s, panels: vec![], regions: vec![], busy: false, slow: false, ink, th, clip: vec![], at: (0., 0.), alpha: 1., open: 1., org: (p.at.x, p.at.y), screen: v.screen() };
        if !v.is_bar() && !v.is_dock() { let (a, b) = th.spring; u.open = if p.closing { u.go_from("open", 1., 0., 620., 50.) } else { u.go_from("open", 0., 1., a, b) }; }
        match v { View::Bar | View::BarOn(_) => bar::draw(&mut u), View::Dock | View::DockOn(_) => dock::draw(&mut u), View::Tip => menu::tip(&mut u), View::Menu => menu::draw(&mut u), View::Launcher => crate::launch::draw(&mut u), View::Panel => crate::panel::draw(&mut u), View::Options => crate::opt::draw(&mut u), View::Widget(i) => crate::widgets::draw(&mut u, i), View::Back => crate::over::back(&mut u), View::Thumbs => {} View::Overview => crate::over::draw(&mut u), View::Setup => crate::setup::draw(&mut u) }
        let (panels, regions, busy, slow, open) = (std::mem::take(&mut u.panels), std::mem::take(&mut u.regions), u.busy, u.slow, u.open); p.slow = slow; p.st.events.clear(); p.st.fresh = false; let blink = std::mem::take(&mut s.blink);
        if surf.end().is_err() { sys::log("drawing was interrupted"); } if p.st.regions.len() != regions.len() || p.st.regions.iter().zip(&regions).any(|(a, b)| a.name != b.name || a.id != b.id || a.rect != b.rect || a.on != b.on) { access::update(p.h, &regions, p.org, k); }
        p.st.regions = regions; p.panels = panels; p.busy = busy || events; p.dirty = false; p.drawn = t; if blink { p.st.springs.entry(1).or_default(); } if blink && !p.busy { p.busy = false; }
        p.st.springs.entry(2).or_default().at = blink as u8 as f32; if p.closing && open < 0.02 { p.shown = false; p.closing = false; p.surf = None; p.panels.clear(); p.st.regions.clear(); p.st.mouse = None; p.st.active = None; let h = p.h; if v.takes_keys() { self.to_game(h); } unsafe { let _ = ShowWindow(h, SW_HIDE); } if v != View::Tip { let _ = unsafe { DestroyWindow(h) }; LOW.with(|l| l.borrow_mut().retain(|x| *x != h.0 as isize)); self.panes.retain(|p| p.view != v); } self.closed(v); return; }
        self.show(v); let l = std::mem::take(&mut self.s.acts); for a in l { a(self); }
    }
    /// Goes back to the fullscreen game Harbor was opened over, unless you opened or went to something else.
    fn to_game(&mut self, h: HWND) {
        let g = self.s.game; if g == 0 || self.panes.iter().any(|p| p.h != h && p.shown && !p.closing && p.view.takes_keys()) { return; } self.s.game = 0;
        if !sys::OPENED.load(Relaxed) && unsafe { GetForegroundWindow() == h && IsWindow(Some(sys::h(g))).as_bool() } { sys::activate(g); }
    }
    fn closed(&mut self, v: View) {
        match v { View::Setup => self.quit = true, View::Overview => crate::over::end(self), View::Panel => crate::panel::stop(), View::Menu => if let Some(p) = [View::Launcher, View::Panel].into_iter().find(|v| self.is_open(*v)) { let h = self.pane(p).unwrap().h; sys::take_keyboard(h); }, _ => {} }
        let l = std::mem::take(&mut self.s.acts); for a in l { a(self); }
    }
    /// Takes a window away at once.
    pub fn drop_pane(&mut self, v: View) { if let Some(p) = self.pane(v) { let h = p.h; unsafe { let _ = DestroyWindow(h); } self.panes.retain(|p| p.view != v); } self.s.popups.retain(|x| *x != v); }
    fn show(&mut self, v: View) { let t = self.now(); let mut size = (self.wall.sheet.w as f32, self.wall.sheet.h as f32); let k = self.s.scale; let p = self.panes.iter_mut().find(|p| p.view == v).unwrap(); let mut org = if v == View::Setup { (0., 0.) } else { p.org };
        // the glass bends the wallpaper of the screen it is on
        if !matches!(v, View::Setup | View::Back | View::Thumbs | View::Overview) { let m = p.at.mid(); if let Some(r) = self.s.screens.iter().skip(1).find(|r| r.has(m)) { org = (org.0 - r.x * k, org.1 - r.y * k); size = (r.w * k, r.h * k); } } if let Some(s) = &mut p.surf && let Err(e) = s.show(&p.panels, Some(&self.wall.sheet), org, size, t) { sys::log(format!("present: {e}")); } }

    // ---- input ----

    /// Lets clicks through wherever a window has nothing drawn, and moves the light with the pointer.
    fn pointer(&mut self) {
        let c = sys::cursor(); self.through_at(c); let k = self.s.scale; self.s.cursor = (c.x as f32 / k, c.y as f32 / k); let cur = self.s.cursor; let mut leave = vec![];
        for p in &mut self.panes {
            if !p.shown { continue; } let k = k * p.z; let m = ((cur.0 - p.at.x) / p.z, (cur.1 - p.at.y) / p.z); if p.through == Some(true) && !p.view.ghost() { leave.push(p.view); }
            let near = m.0 > -90. && m.1 > -90. && m.0 < p.at.w / p.z + 90. && m.1 < p.at.h / p.z + 90.; let light = near.then_some(m); if light != p.st.light && (light.is_some() || p.st.light.is_some()) { p.st.light = light; if p.panels.iter().any(|q| m.0 * k > q.rect[0] - 90. && m.0 * k < q.rect[2] + 90. && m.1 * k > q.rect[1] - 90. && m.1 * k < q.rect[3] + 90.) || p.panels.iter().any(|q| q.glow > 0.01) { p.dirty = true; } }
        }
        for v in leave { let p = self.pane(v).unwrap(); if p.st.mouse.take().is_some() { p.dirty = true; } }
    }

    /// Makes each window solid or see-through for one spot, in real pixels.
    pub fn through_at(&mut self, c: POINT) {
        let k = self.s.scale; let cur = (c.x as f32 / k, c.y as f32 / k); for p in &mut self.panes {
            if !p.shown || p.view.ghost() { continue; } let k = k * p.z; let m = ((cur.0 - p.at.x) / p.z, (cur.1 - p.at.y) / p.z); let on = p.st.active.is_some() || !p.closing && (p.panels.iter().any(|q| q.alpha > 0.4 && (q.rect[0]..q.rect[2]).contains(&(m.0 * k)) && (q.rect[1]..q.rect[3]).contains(&(m.1 * k))) || p.st.regions.iter().any(|r| r.rect.has(m)));
            if p.through != Some(!on) { p.through = Some(!on); unsafe { let e = GetWindowLongPtrW(p.h, GWL_EXSTYLE) as u32; let bits = WS_EX_TRANSPARENT.0; SetWindowLongPtrW(p.h, GWL_EXSTYLE, if on { e & !bits } else { e | bits } as isize); } }
        }
    }

    fn event(&mut self, (h, m, w, l): (isize, u32, usize, isize)) {
        if m == self.taskbar_up { let t = sys::taskbar().0 as isize; if t != 0 && t != self.taskbar { self.taskbar = t; self.reserved.clear(); self.reserve(); self.take_over(); desk::nudge(); } return; }
        let Some(i) = self.panes.iter().position(|p| p.h.0 as isize == h) else { return }; let v = self.panes[i].view; let k = self.s.scale * self.panes[i].z; let pt = ((l as i16) as f32 / k, ((l >> 16) as i16) as f32 / k); let down = matches!(m, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONDBLCLK);
        if down && v != View::Menu && self.is_open(View::Menu) { self.close(View::Menu); }
        match m {
            WM_DISPLAYCHANGE | WM_DPICHANGED => { if crate::wall::displays() != self.seen || crate::wall::ids() != self.s.ids { self.screen_changed(); } return; } 0x8001 => { if w == 1 { self.reserve_one(v); } return; } WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => { if v == View::Bar { self.s.motion = sys::motion(); self.s.goal = Paint::of(look_named(&self.s.set.look), sys::accent()); } return; }
            WM_DROPFILES => { let d = HDROP(w as _); unsafe { let n = DragQueryFileW(d, u32::MAX, None); for i in 0..n { let mut b = [0u16; 1024]; let c = DragQueryFileW(d, i, Some(&mut b)); let f = String::from_utf16_lossy(&b[..c as usize]); dock::pin(self, &f); } DragFinish(d); } return; }
            WM_CLOSE => { match v { View::Overview => crate::over::leave(self, None), View::Options | View::Setup => self.close(v), v if v.brief() => self.close(v), _ => {} } return; } WM_ACTIVATE => { if w & 0xFFFF == 0 && v.takes_keys() && !self.s.test { self.lost_keys(v, l); } return; } _ => {}
        }
        let p = &mut self.panes[i]; p.dirty = true; let st = &mut p.st;
        match m {
            WM_MOUSEMOVE => { st.mouse = Some(pt); if !p.tracking { p.tracking = true; unsafe { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: p.h, dwHoverTime: 0 }); } } }
            WM_MOUSELEAVE => { p.tracking = false; if st.active.is_none() { st.mouse = None; } } WM_CAPTURECHANGED => { if st.active.is_some() && !st.events.iter().any(|e| matches!(e, Ev::Up(_))) { st.active = None; } }
            WM_LBUTTONDOWN => { st.mouse = Some(pt); st.events.push(Ev::Down(0)); } WM_LBUTTONDBLCLK => { st.mouse = Some(pt); st.events.push(Ev::Down(0)); st.events.push(Ev::Double); } WM_RBUTTONDOWN => { st.mouse = Some(pt); st.events.push(Ev::Down(1)); } WM_MBUTTONDOWN => st.events.push(Ev::Down(2)),
            WM_LBUTTONUP => { st.mouse = Some(pt); st.events.push(Ev::Up(0)); } WM_RBUTTONUP => st.events.push(Ev::Up(1)), WM_MBUTTONUP => st.events.push(Ev::Up(2)), WM_MOUSEWHEEL => st.events.push(Ev::Wheel(((w >> 16) as i16) as f32 / 120.)),
            WM_KEYDOWN => { st.held = Some((w & 1 << 16 != 0, w & 1 << 17 != 0, w & 1 << 18 != 0)); st.events.push(Ev::Key(w as u16)); } WM_CHAR => if let Some(c) = char::from_u32(w as u32) { st.events.push(Ev::Char(c)); }, _ => {}
        }
        // a press and its release must not be lost to a slow frame, and a click needs the layout from before it
        if matches!(m, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_KEYDOWN) { self.draw(v); }
    }
    fn lost_keys(&mut self, v: View, _to: isize) {
        let f = unsafe { GetForegroundWindow() }; let to = self.panes.iter().find(|p| p.h == f).map(|p| p.view); if to == Some(v) { return; }     // Windows can say so while it is still handing the keyboard over
        if to == Some(View::Menu) && v != View::Menu { return; }
        match v { View::Options | View::Setup => {} View::Overview => crate::over::leave(self, None), View::Menu => { self.close(v); if to.is_none() { self.close_popups(); } } _ => self.close(v) }
    }
    /// Presses a control by name, for screen readers and tests.
    pub fn push(&mut self, h: isize, id: u64) { if let Some(p) = self.panes.iter_mut().find(|p| p.h.0 as isize == h) { p.st.push = Some(id); let v = p.view; self.draw(v); } }

    // ---- the loop ----

    fn turn(&mut self) -> Result<()> {
        let (mut watch, mut slow) = (0f32, 0f32);
        loop {
            unsafe { let mut m = MSG::default(); while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { if m.message == WM_QUIT { return Ok(()); } let _ = TranslateMessage(&m); DispatchMessageW(&m); } }
            let l = EVENTS.with(|e| std::mem::take(&mut *e.borrow_mut())); for e in l { self.event(e); }
            while let Ok(a) = self.rx.try_recv() { match a { Act::Launcher => self.launcher(), Act::Panel(c) => self.panel(c), Act::Overview => self.overview(), Act::DeskMenu => menu::desktop(self), Act::Do(f) => f(self) } }
            if self.quit { return Ok(()); } let now = self.now(); if MOVED.replace(false) { self.pointer(); }
            if self.s.setup.on { let lit = self.wall.has(&self.s.set.scene); if lit != self.s.setup.lit { self.s.setup.lit = lit; self.touch(View::Setup); } if self.pane(View::Setup).is_none() { self.open(View::Setup); follow_mouse(self.pane(View::Setup).unwrap().h)?; self.pointer(); } } else if now - watch > 0.12 { watch = now; self.watch(); } if self.s.test { crate::test::orders(self); } if now - slow > 1. && !self.s.setup.on { slow = now; self.slow(); }
            let mut drew = false; if self.s.paint != self.s.goal { let to = self.s.goal; self.s.paint.toward(&to, if self.s.motion { 0.13 } else { 1. }); self.touch_all(); }
            let test = self.s.test; let big = std::mem::take(&mut self.big); let scene = self.s.set.scene.clone(); let up = !Wall::covered(&[0, 0, (self.s.w * self.s.scale) as i32, (self.s.h * self.s.scale) as i32], &big) || self.panes.iter().any(|p| p.shown && !p.view.ghost() && !p.view.on_desktop() && !p.view.is_bar() && !p.view.is_dock()); let at = [(self.s.cursor.0 / self.s.w - 0.5).clamp(-0.5, 0.5), (self.s.cursor.1 / self.s.h - 0.5).clamp(-0.5, 0.5)];
            let fresh = self.wall.frame(now, &scene, &self.s.paint, &|r| !test && Wall::covered(r, &big), up || test || !self.s.full, !up, at); self.big = big; if fresh { drew = true; if let Some(s) = &self.wall.sound { self.s.band = s.band; self.s.level = s.level; } }
            let beat = fresh && now - self.wall.loud < 4.;
            for v in self.panes.iter().map(|p| p.view).collect::<Vec<_>>() { let Some(p) = self.panes.iter_mut().find(|p| p.view == v) else { continue }; if !p.shown { continue; } let caret = p.st.springs.get(&2).is_some_and(|s| s.at > 0.) && (now * 2.) as i32 != ((now - 0.05) * 2.) as i32;
                let calm = p.slow && now - p.drawn > 1. / 24.; let sings = v.is_bar() || matches!(v, View::Widget(1) | View::Panel) && self.s.media.playing; if p.dirty || p.busy || caret || calm || beat && sings { self.draw(v); drew = true; } else if fresh && p.panels.iter().any(|q| q.live > 0.5) { self.show(v); } }
            self.tips(now);
            unsafe { if drew { let _ = DwmFlush(); } else { let ms = if !up { 60 } else if self.wall.on { ((if now - self.wall.loud > 4. { 1. / 31. } else { 1. / 62. }) * 1000.) as u32 } else { 60 }; MsgWaitForMultipleObjectsEx(None, ms.min(60), QS_ALLINPUT, MWMO_INPUTAVAILABLE); } }
        }
    }
    fn tips(&mut self, now: f32) {
        let Some(t) = &self.s.tip else { return }; if now - t.seen > 0.25 || self.s.popups.contains(&View::Menu) { self.s.tip = None; self.close(View::Tip); return; } if now - t.since > 0.55 && !self.is_open(View::Tip) { self.open(View::Tip); } else if self.is_open(View::Tip) { self.touch(View::Tip); }
        // a hovered control only speaks up while its window is being drawn, so keep the tip alive as long as the pointer is still there
        let near = self.s.tip.as_ref().unwrap().near; if near.has(self.s.cursor) { self.s.tip.as_mut().unwrap().seen = now; }
    }

    fn windows(&mut self, l: Vec<Win>) { self.big = l.iter().filter(|w| unsafe { !IsIconic(sys::h(w.h)).as_bool() }).filter_map(|w| sys::area(sys::h(w.h))).filter(|r| r.right - r.left > 1000 && r.bottom - r.top > 600).collect(); self.s.rects = l.iter().filter(|w| unsafe { !IsIconic(sys::h(w.h)).as_bool() }).filter_map(|w| sys::area(sys::h(w.h)).map(|r| (r, sys::maximised(sys::h(w.h))))).collect(); self.s.wins = l; let f = self.s.front_win; if self.s.dock.update(&self.s.wins, f) { self.touch(View::Dock); } self.name_front(); }
    fn name_front(&mut self) {
        let f = unsafe { GetForegroundWindow() }; if self.panes.iter().any(|p| p.h == f) { return; } let n = match self.s.wins.iter().find(|w| w.h == f.0 as isize) { Some(w) => { let w = w.clone(); self.s.names.entry(w.path()).or_insert_with(|| if w.store() { let n = sys::shell_name(&w.path()); if n.is_empty() { w.title.clone() } else { n } } else { sys::name_of_exe(&w.exe) }).clone() } None if matches!(sys::class(f).as_str(), "Progman" | "WorkerW") => "Desktop".into(), None => return };
        if n != self.s.front_name { self.s.front_name = n; self.touch(View::Bar); }
    }
    fn fills(&self, r: &RECT) -> bool { (0..self.s.screens.len()).any(|n| self.fills_one(n, r)) }
    fn fills_one(&self, n: usize, r: &RECT) -> bool { let (k, s) = (self.s.scale, self.s.screens[n]); r.left as f32 <= s.x * k + 1. && r.top as f32 <= s.y * k + 1. && r.right as f32 >= s.right() * k - 1. && r.bottom as f32 >= s.bottom() * k - 1. }
    fn watch(&mut self) {
        if crate::wall::quiet() { if dock::watch(self) { self.touch(View::Dock); } return; }
        let f = unsafe { GetForegroundWindow() }; let mine = self.panes.iter().any(|p| p.h == f); self.s.front = None; let mut full = false;
        if !f.is_invalid() && !mine && unsafe { !IsIconic(f).as_bool() && IsWindowVisible(f).as_bool() } && !matches!(sys::class(f).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow") && let Some(r) = sys::area(f) { self.s.front = Some(r); full = !sys::maximised(f) && self.fills(&r); }
        // the game is still there behind Harbor's own launcher, so the bar and dock stay away
        if mine && self.s.full && self.s.game != 0 { let g = sys::h(self.s.game); full = unsafe { IsWindowVisible(g).as_bool() && !IsIconic(g).as_bool() } && sys::area(g).is_some_and(|r| self.fills(&r)); if full { self.s.front = sys::area(g); } }
        if !mine && self.s.front_win != f.0 as isize { self.s.front_win = f.0 as isize; let v = self.s.front_win; if self.s.dock.update(&self.s.wins, v) { self.touch(View::Dock); } self.name_front(); }
        self.s.full = full; let front = self.s.front;
        // a screen counts as taken when the window you are in fills it, or when you are elsewhere and the one on top there does
        let fulls: Vec<bool> = (0..self.s.screens.len()).map(|n| match front { Some(r) if self.s.meets(n, &r) => full && self.fills_one(n, &r), _ => self.s.rects.iter().find(|r| self.s.meets(n, &r.0)).is_some_and(|r| !r.1 && self.fills_one(n, &r.0)) }).collect();
        if fulls != self.s.fulls && !crate::wall::quiet() { self.s.fulls = fulls; for p in &mut self.panes { if p.view.is_bar() { let full = self.s.fulls.get(p.view.screen()) == Some(&true); if p.shown == full { unsafe { let _ = ShowWindow(p.h, if full { SW_HIDE } else { SW_SHOWNOACTIVATE }); } p.shown = !full; p.dirty = true; } } } }
        if dock::watch(self) { self.touch(View::Dock); }
    }
    fn slow(&mut self) {
        // checked here too, as not every change of scaling is announced
        if crate::wall::displays() != self.seen { self.screen_changed(); } if crate::wall::quiet() { return; }
        self.reserve_check();
        if self.s.set.hide_taskbar { sys::show_taskbar(false); sys::show_others(!self.s.set.all_screens); } if self.s.set.hide_icons && sys::icons_shown() { sys::show_icons(false); } let was = (self.s.time.clone(), self.s.date.clone()); clock(&mut self.s); if was != (self.s.time.clone(), self.s.date.clone()) { self.touch(View::Bar); } if self.s.tray.tidy() { self.touch(View::Bar); } crate::widgets::tick(self);
    }

    // ---- standing in for Windows ----

    pub fn take_over(&mut self) {
        if crate::wall::quiet() { return; }
        let s = &self.s.set; if s.hide_taskbar || s.hide_icons { if self.guard.as_mut().is_none_or(|g| g.try_wait().is_ok_and(|x| x.is_some())) { self.was = (sys::auto_hide(), sys::icons_shown()); self.guard = std::process::Command::new(std::env::current_exe().unwrap()).args(["--guard", &std::process::id().to_string(), &self.was.0.to_string(), &self.was.1.to_string()]).spawn().ok(); } }
        if s.hide_taskbar { if !sys::auto_hide() { sys::set_auto_hide(true); } sys::show_taskbar(false); sys::show_others(!s.all_screens); } else if self.guard.is_some() { sys::set_auto_hide(self.was.0); sys::show_taskbar(true); sys::show_others(true); } if s.hide_icons { sys::show_icons(false); } else if self.was.1 { sys::show_icons(true); }
    }
    fn give_back(&mut self) { if crate::wall::quiet() { return; } for (h, _) in std::mem::take(&mut self.reserved) { unreserve(h); } if self.s.set.hide_taskbar { sys::set_auto_hide(self.was.0); sys::show_taskbar(true); sys::show_others(true); } if self.was.1 { sys::show_icons(true); } }
    /// Puts a bar and a dock on every other screen, or takes them away.
    pub fn sides(&mut self) {
        let n = if self.s.set.all_screens { self.s.screens.len() } else { 1 }; self.s.dock.fit(self.s.screens.len());
        for v in self.panes.iter().map(|p| p.view).filter(|v| v.screen() >= n).collect::<Vec<_>>() { if let Some(p) = self.pane(v) { let h = p.h.0 as isize; if v.is_bar() { self.reserved.retain(|r| r.0 != h); unreserve(h); } } self.drop_pane(v); }
        for i in 1..n { for v in [View::BarOn(i as u8), View::DockOn(i as u8)] { if self.pane(v).is_none() { self.open(v); if v.is_bar() { self.reserve_one(v); } } } }
    }
    pub fn all_screens(&mut self, on: bool) { self.s.set.all_screens = on; self.s.set.save(); self.asked = 0; self.sides(); if self.s.set.hide_taskbar { sys::show_others(!on); } self.s.fulls.clear(); }
    /// Asks Windows to keep maximised windows below the bars.
    pub fn reserve(&mut self) { for v in self.panes.iter().map(|p| p.view).filter(|v| v.is_bar()).collect::<Vec<_>>() { self.reserve_one(v); } }
    /// Windows sometimes forgets a bar's space, so it is asked again a few times.
    fn reserve_check(&mut self) {
        let k = self.s.scale; let mut lost = vec![]; for p in self.panes.iter().filter(|p| p.view.is_bar() && p.shown) { let Some(s) = self.s.screens.get(p.view.screen()) else { continue }; let y = (s.y * k).round() as i32; if sys::work_top(((s.x + s.w / 2.) * k) as i32, ((s.y + s.h / 2.) * k) as i32).is_some_and(|t| t <= y) { lost.push((p.view, p.h.0 as isize)); } }
        if lost.is_empty() { self.asked = 0; return; } if self.asked >= 5 { return; } self.asked += 1; for (v, h) in lost { self.reserved.retain(|r| r.0 != h); unreserve(h); self.reserve_one(v); }
    }
    fn reserve_one(&mut self, v: View) {
        if crate::wall::quiet() { return; }
        let k = self.s.scale; let Some(s) = self.s.screens.get(v.screen()).copied() else { return }; let Some(h) = self.pane(v).filter(|p| p.view.is_bar()).map(|p| p.h) else { return }; let (x, y, w, hh) = ((s.x * k).round() as i32, (s.y * k).round() as i32, (s.w * k).round() as i32, (self.s.bar_h() * k * self.zoom(v)).round() as i32);
        let at = self.reserved.iter().position(|r| r.0 == h.0 as isize); let at = at.unwrap_or_else(|| { self.reserved.push((h.0 as isize, [0; 4])); self.reserved.len() - 1 }); let first = self.reserved[at].1 == [0; 4];
        crate::tray::aside(|| unsafe {
            let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, uCallbackMessage: 0x8001, uEdge: ABE_TOP, ..Default::default() }; if first { SHAppBarMessage(ABM_NEW, &mut d); } d.rc = RECT { left: x, top: y, right: x + w, bottom: y + hh }; SHAppBarMessage(ABM_QUERYPOS, &mut d); d.rc.bottom = d.rc.top + hh;
            // bars hear about each other's changes, so only a real one is passed on
            let to = [d.rc.left, d.rc.top, d.rc.right, d.rc.bottom]; if self.reserved[at].1 != to { self.reserved[at].1 = to; SHAppBarMessage(ABM_SETPOS, &mut d); }
        });
    }
    fn screen_changed(&mut self) { let seen = crate::wall::displays(); if seen.is_empty() { return; } { let (r, k) = seen[0]; self.s.scale = k; self.s.zooms = seen.iter().map(|s| s.1 / k).collect(); let (w, h) = (r[2] - r[0], r[3] - r[1]); self.s.w = w as f32 / self.s.scale; self.s.h = h as f32 / self.s.scale; self.wall.resize(w as u32, h as u32); } self.seen = seen; self.s.ids = crate::wall::ids(); self.asked = 0; self.s.screens = screens_of(self.s.scale); self.s.rects.clear(); self.s.on = 0; self.s.fulls.clear(); self.sides(); self.scene(); for v in self.panes.iter().map(|p| p.view).collect::<Vec<_>>() { self.refit(v); if let Some(p) = self.pane(v) && (v.is_bar() || v.is_dock()) { p.st.springs.clear(); } } self.reserve(); self.touch_all(); }

    pub fn scene(&mut self) { let t = self.now(); let (s, a) = (self.s.set.scene.clone(), self.s.set.scene_on_all); if crate::wall::quiet() { self.wall.alone(); return; } self.wall.apply(&s, a, t); }
    pub fn use_look(&mut self, n: &str) { self.s.set.look = n.into(); self.s.set.save(); self.s.goal = Paint::of(look_named(n), sys::accent()); }
    /// Changes the whole desktop. Themes that come with colours bring them along; you can pick others afterwards.
    pub fn use_theme(&mut self, n: &str) { let t = theme(n); let was = self.s.th; self.s.th = t; self.s.set.theme = t.name.into(); if let Some(l) = t.own { self.use_look(l.name); } else if was.own.is_some_and(|l| l.name == self.s.set.look) { self.use_look("Harbor"); } self.s.set.save(); for v in self.panes.iter().map(|p| p.view).collect::<Vec<_>>() { self.refit(v); if let Some(p) = self.pane(v) { p.st.springs.clear(); } } self.reserve(); self.touch_all(); }
    /// Harbor opens on the screen your mouse is on.
    pub fn pick_screen(&mut self) { let c = sys::cursor(); let k = self.s.scale; self.s.on = if self.s.set.all_screens { self.s.screen_at((c.x as f32 / k, c.y as f32 / k)) } else { 0 }; }
    pub fn launcher(&mut self) { if self.is_open(View::Launcher) { self.close(View::Launcher); return; } self.alone(); self.pick_screen(); crate::launch::load(self); self.open(View::Launcher); }
    pub fn panel(&mut self, month: bool) { if self.is_open(View::Panel) { let same = self.s.panel.month == month; self.s.panel.month = month; self.touch(View::Panel); if same { self.close(View::Panel); } return; } self.alone(); self.pick_screen(); self.s.panel.month = month; crate::panel::start(self); self.open(View::Panel); }
    pub fn overview(&mut self) { if self.is_open(View::Overview) { crate::over::leave(self, None); } else if self.pane(View::Overview).is_none() { self.alone(); crate::over::start(self); } }
    fn alone(&mut self) { if self.s.full && self.s.game == 0 { self.s.game = self.s.front_win; sys::OPENED.store(false, Relaxed); } self.close_popups(); if self.is_open(View::Overview) { crate::over::leave(self, None); } }
}
/// Real pixels: left, top, width and height. Sizes that are whole apart from rounding stay whole.
fn pixels(r: &Rect, k: f32) -> [i32; 4] { let up = |v: f32| ((v * k - 0.02).ceil() as i32).max(1); [(r.x * k).round() as i32, (r.y * k).round() as i32, up(r.w), up(r.h)] }
fn unreserve(h: isize) { crate::tray::aside(|| unsafe { SHAppBarMessage(ABM_REMOVE, &mut APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: sys::h(h), ..Default::default() }) }); }
