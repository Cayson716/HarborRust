//! Hears about tray icons the way the taskbar does. Apps send them to the first window of class Shell_TrayWnd,
//! so Harbor keeps one in front, takes note, and passes every message on to the real taskbar.
use crate::{core::on_main, sys, ui::*, gfx::*, View};
use std::{collections::BTreeSet, sync::{Mutex, atomic::{AtomicIsize, AtomicU32, Ordering::Relaxed}}};
use windows::{Win32::{Foundation::*, Graphics::Gdi::*, System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId}, UI::WindowsAndMessaging::*}, core::*};

struct Msg { action: u32, h: isize, id: u32, guid: u128, flags: u32, cb: u32, version: u32, state: u32, mask: u32, tip: String, icon: Option<(Pic, bool)> }
struct Entry { h: isize, id: u32, guid: u128, cb: u32, version: u32, tip: String, exe: String, hidden: bool, icon: Option<(Pic, bool)>, key: usize, moved: f32, twice: bool }
#[derive(Default)] pub struct Tray { all: Vec<Entry>, pub open: bool, next: usize }
static PLACES: Mutex<Vec<(isize, u32, u128, [i32; 4])>> = Mutex::new(vec![]); static MINE: AtomicIsize = AtomicIsize::new(0); static REAL: AtomicIsize = AtomicIsize::new(0); static THREAD: AtomicU32 = AtomicU32::new(0);
static ASIDE: Mutex<()> = Mutex::new(());
static DONE: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

pub fn start() {
    *DONE.lock().unwrap() = std::thread::Builder::new().name("tray".into()).spawn(|| unsafe {
        THREAD.store(GetCurrentThreadId(), Relaxed); REAL.store(sys::taskbar().0 as isize, Relaxed); let i = GetModuleHandleW(None).unwrap(); RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(handle), hInstance: i.into(), lpszClassName: w!("Shell_TrayWnd"), ..Default::default() });
        let Ok(h) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(i.into()), None) else { return }; MINE.store(h.0 as isize, Relaxed); let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None); lead();
        let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0)); SetTimer(None, 0, 150, None); let mut m = MSG::default(); while GetMessageW(&mut m, None, 0, 0).as_bool() { if m.message == WM_TIMER && let Ok(_g) = ASIDE.try_lock() { lead(); } DispatchMessageW(&m); } let _ = DestroyWindow(h);
    }).ok();
}
pub fn stop() { unsafe { let _ = PostThreadMessageW(THREAD.load(Relaxed), WM_QUIT, WPARAM(0), LPARAM(0)); } if let Some(t) = DONE.lock().unwrap().take() { let _ = t.join(); } }
/// Steps behind the real taskbar while Harbor asks it for space. Those requests carry memory only the window found first can open, so they can't be passed on.
pub fn aside<T>(f: impl FnOnce() -> T) -> T {
    let _g = ASIDE.lock().unwrap(); let m = MINE.load(Relaxed); if m == 0 { return f(); }
    unsafe { let _ = SetWindowPos(sys::h(m), Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } let r = f(); lead(); r
}
fn lead() { unsafe { let m = sys::h(MINE.load(Relaxed)); if FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default() != m { let _ = SetWindowPos(m, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } if !IsWindow(Some(sys::h(REAL.load(Relaxed)))).as_bool() { REAL.store(sys::taskbar().0 as isize, Relaxed); } } }
unsafe fn pass(m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { let r = REAL.load(Relaxed); let mut out = 0usize; if r != 0 { SendMessageTimeoutW(sys::h(r), m, w, l, SMTO_ABORTIFHUNG, 3000, Some(&mut out)); } LRESULT(out as isize) } }
unsafe extern "system" fn handle(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_COPYDATA { let c = &*(l.0 as *const COPYDATASTRUCT); let b = std::slice::from_raw_parts(c.lpData as *const u8, if c.lpData.is_null() { 0 } else { c.cbData as usize }); if c.dwData == 3 && b.len() >= 40 && let Some(r) = place(b) { return LRESULT(r); } let r = pass(m, w, l); if c.dwData == 1 && b.len() >= 296 && let Some(msg) = read(b) { let add = msg.action == 0; on_main(move |c| { if c.s.tray.take(msg) { c.touch(View::Bar); } }); if add { return LRESULT(1); } } return r; }
        if m == WM_COMMAND || m == WM_SYSCOMMAND || m >= WM_USER { return pass(m, w, l); } DefWindowProcW(h, m, w, l)
    }
}
fn num(b: &[u8], at: usize) -> u32 { u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) } fn guid(b: &[u8], at: usize) -> u128 { u128::from_le_bytes(b[at..at + 16].try_into().unwrap()) }
fn read(b: &[u8]) -> Option<Msg> {
    let (action, flags) = (num(b, 4), num(b, 20)); if action == 3 || action > 4 { return None; } let g = if b.len() >= 960 && flags & 0x20 != 0 { guid(b, 944) } else { 0 }; let hi = num(b, 28) as i32 as isize; let icon = if action < 2 && flags & 2 != 0 && hi != 0 { hicon(HICON(hi as _)) } else { None };
    let tip = if flags & 4 != 0 { let v: Vec<u16> = (0..128).map(|i| u16::from_le_bytes([b[32 + i * 2], b[33 + i * 2]])).take_while(|c| *c != 0).collect(); String::from_utf16_lossy(&v) } else { String::new() }; Some(Msg { action, h: num(b, 12) as i32 as isize, id: num(b, 16), guid: g, flags, cb: num(b, 24), version: if b.len() >= 812 { num(b, 808) } else { 0 }, state: num(b, 288), mask: num(b, 292), tip, icon })
}
/// Apps ask where their icon is, to open a panel next to it.
fn place(b: &[u8]) -> Option<isize> { let (h, i, g) = (num(b, 16) as i32 as isize, num(b, 20), guid(b, 24)); let l = PLACES.lock().unwrap(); let r = l.iter().find(|p| if g != 0 { p.2 == g } else { p.0 == h && p.1 == i })?.3; Some(if num(b, 4) == 1 { (r[1] << 16 | r[0] & 0xFFFF) as isize } else { (r[3] << 16 | r[2] & 0xFFFF) as isize }) }

pub fn hicon(i: HICON) -> Option<(Pic, bool)> {
    unsafe {
        let s = 32; let dc = CreateCompatibleDC(None); let mut p = std::ptr::null_mut(); let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: s, biHeight: -s, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() }; let b = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut p, None, 0).ok()?; let old = SelectObject(dc, b.into());
        let ok = DrawIconEx(dc, 0, 0, i, s, s, 0, None, DI_NORMAL).is_ok(); let _ = GdiFlush(); let mut v = std::slice::from_raw_parts(p as *const u8, (s * s * 4) as usize).to_vec(); SelectObject(dc, old); let _ = DeleteObject(b.into()); let _ = DeleteDC(dc); if !ok || v.iter().all(|x| *x == 0) { return None; }
        if v.chunks_exact(4).all(|q| q[3] == 0) { for q in v.chunks_exact_mut(4) { if q[0] | q[1] | q[2] != 0 { q[3] = 255; } } }
        let (mut clear, mut solid, mut lo, mut hi, mut grey) = (0, 0, 255u8, 0u8, true); for q in v.chunks_exact(4) { if q[3] < 40 { clear += 1; continue; } if q[3] < 200 { continue; } solid += 1; let (a, z) = (q[0].min(q[1]).min(q[2]), q[0].max(q[1]).max(q[2])); if z - a > 24 { grey = false; } lo = lo.min(a); hi = hi.max(z); }
        let mono = grey && solid > 0 && hi - lo < 50 && clear as f32 > (s * s) as f32 * 0.3; if mono { for q in v.chunks_exact_mut(4) { q[0] = q[3]; q[1] = q[3]; q[2] = q[3]; } } Some((Pic::new(s as u32, s as u32, v), mono))
    }
}

const OWN: [u32; 3] = [0x7820ae73, 0x7820ae74, 0x7820ae75];       // volume, network and battery: the bar already shows its own
impl Tray {
    fn take(&mut self, m: Msg) -> bool {
        if m.guid != 0 && OWN.contains(&(m.guid as u32)) { return false; } let at = self.all.iter().position(|e| if m.guid != 0 { e.guid == m.guid } else { e.h == m.h && e.id == m.id }); if m.action == 2 { if let Some(i) = at { self.all.remove(i); } return at.is_some(); } if m.action == 4 { if let Some(i) = at { self.all[i].version = m.version; } return false; }
        let real = unsafe { IsWindow(Some(sys::h(m.h))).as_bool() }; let i = match at { Some(i) => { if m.guid != 0 && real { self.all[i].h = m.h; self.all[i].id = m.id; } i } None => { if !real { return false; } self.next += 1; self.all.push(Entry { h: m.h, id: m.id, guid: m.guid, cb: 0, version: 0, tip: String::new(), exe: sys::exe_of(sys::pid_of(sys::h(m.h))), hidden: false, icon: None, key: self.next, moved: 0., twice: false }); self.all.len() - 1 } };
        let e = &mut self.all[i]; if m.flags & 1 != 0 { e.cb = m.cb; } if m.flags & 8 != 0 && m.mask & 1 != 0 { e.hidden = m.state & 1 != 0; } if m.flags & 4 != 0 { e.tip = m.tip; } if m.icon.is_some() { e.icon = m.icon; } true
    }
    /// Apps that crashed never say goodbye.
    pub fn pretend(&mut self, n: usize, pic: Pic) { for i in 0..n { self.next += 1; self.all.push(Entry { h: 0, id: i as u32, guid: 0, cb: 0, version: 0, tip: format!("Icon {i}"), exe: format!("icon{i}.exe"), hidden: false, icon: Some((pic.clone(), false)), key: self.next, moved: 0., twice: false }); } }
    pub fn tidy(&mut self) -> bool { let n = self.all.len(); self.all.retain(|e| unsafe { IsWindow(Some(sys::h(e.h))).as_bool() }); let l = self.all.len() != n; let mut p = PLACES.lock().unwrap(); p.retain(|p| self.all.iter().any(|e| e.h == p.0 && e.id == p.1)); l }
    fn file(e: &Entry) -> String { e.exe.rsplit('\\').next().unwrap_or("").to_lowercase() }
    pub fn split(&self, tucked: &BTreeSet<String>) -> (Vec<usize>, Vec<usize>, bool) { let (mut a, mut b) = (vec![], vec![]); for (i, e) in self.all.iter().enumerate() { if e.hidden || e.icon.is_none() { continue; } if tucked.contains(&Self::file(e)) { b.push(i) } else { a.push(i) } } (a, b, self.open) }
    pub fn name(&self, i: usize) -> String { let e = &self.all[i]; if e.tip.is_empty() { sys::name_of_exe(&e.exe) } else { e.tip.clone() } }
    pub fn key(&self, i: usize) -> usize { self.all[i].key }
    pub fn all(&self) -> Vec<(String, String)> { let mut v: Vec<(String, String)> = vec![]; for e in self.all.iter().filter(|e| !e.hidden && e.icon.is_some()) { let f = Self::file(e); if !v.iter().any(|x| x.0 == f) { v.push((f, sys::name_of_exe(&e.exe))); } } v.sort_by(|a, b| a.1.cmp(&b.1)); v }
}
impl Ui<'_> { pub fn tray_icon(&mut self, i: usize, r: Rect) { if let Some((p, mono)) = self.app.tray.all[i].icon.clone() { if mono { let p = tinted(&p, self.ink.ink); self.pic(&p, r, 1.) } else { self.pic(&p, r, 1.) } } } }
fn tinted(p: &Pic, c: Color) -> Pic { thread_local! { static T: std::cell::RefCell<Vec<((u64, [u8; 3]), Pic)>> = const { std::cell::RefCell::new(vec![]) }; } let k = (p.id, [(c[2] * 255.) as u8, (c[1] * 255.) as u8, (c[0] * 255.) as u8]); T.with(|t| { let mut t = t.borrow_mut(); if let Some(x) = t.iter().find(|x| x.0 == k) { return x.1.clone(); } let mut b = (*p.bits).clone(); for q in b.chunks_exact_mut(4) { for i in 0..3 { q[i] = (q[3] as u32 * k.1[i] as u32 / 255) as u8; } } let n = Pic::new(p.w, p.h, b); if t.len() > 80 { t.clear(); } t.push((k, n.clone())); n }) }

fn tell(e: &Entry, what: u32) { if e.cb == 0 { return; } let p = sys::cursor(); unsafe { let _ = if e.version == 4 { SendNotifyMessageW(sys::h(e.h), e.cb, WPARAM((p.y << 16 | p.x & 0xFFFF) as usize), LPARAM((e.id << 16 | what) as i32 as isize)) } else { SendNotifyMessageW(sys::h(e.h), e.cb, WPARAM(e.id as usize), LPARAM(what as isize)) }; } }
/// Clicks, passed on the way the taskbar would.
pub fn events(u: &mut Ui, i: usize, h: &Hit, r: Rect) {
    let k = u.app.scale; let t = u.t; let here = u.screen == 0 || h.over; let e = &mut u.app.tray.all[i]; if here { let q = [(r.x * k) as i32, (r.y * k) as i32, (r.right() * k) as i32, (r.bottom() * k) as i32]; let mut p = PLACES.lock().unwrap(); match p.iter_mut().find(|p| p.0 == e.h && p.1 == e.id && p.2 == e.guid) { Some(p) => p.3 = q, None => p.push((e.h, e.id, e.guid, q)) } }
    let front = |e: &Entry| unsafe { let _ = AllowSetForegroundWindow(sys::pid_of(sys::h(e.h))); }; if h.over && t - e.moved > 0.06 { e.moved = t; tell(e, 0x200); } if h.pressed { front(e); e.twice = h.double; tell(e, if h.double { 0x203 } else { 0x201 }); } if h.click { front(e); tell(e, 0x202); if e.version >= 3 && !e.twice { tell(e, 0x400); } e.twice = false; } if h.right { front(e); tell(e, 0x204); tell(e, 0x205); if e.version >= 3 { tell(e, 0x7B); } } if h.middle { tell(e, 0x207); tell(e, 0x208); }
}
