//! A thread of its own for everything tied to Explorer: the Windows key, the empty desktop, and the windows the wallpaper is drawn in.
//! The key watcher only looks at the Windows key and what is pressed with it. Nothing is stored.
use crate::{Act, sys, wake};
use std::sync::{Mutex, atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed}};
use windows::{Win32::{Foundation::*, Graphics::Gdi::*, System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}, core::*};

pub const OURS: usize = 0x48524252;
pub static OWN_START: AtomicBool = AtomicBool::new(true); pub static HIDE_ICONS: AtomicBool = AtomicBool::new(true); pub static CLAUDE: AtomicBool = AtomicBool::new(true); pub static FULL: AtomicBool = AtomicBool::new(false);
static HOOK: AtomicIsize = AtomicIsize::new(0); static SHEET: AtomicIsize = AtomicIsize::new(0); static THREAD: AtomicU32 = AtomicU32::new(0); static DOWN: AtomicBool = AtomicBool::new(false); static ALONE: AtomicBool = AtomicBool::new(false);
/// Screens that should have a wallpaper window, and the windows made for them.
pub static WANT: Mutex<Vec<[i32; 4]>> = Mutex::new(vec![]); pub static WALLS: Mutex<Vec<([i32; 4], isize)>> = Mutex::new(vec![]);

pub fn start() -> std::thread::JoinHandle<()> {
    std::thread::Builder::new().name("desk".into()).spawn(|| unsafe {
        sys::com(); THREAD.store(GetCurrentThreadId(), Relaxed); let inst = GetModuleHandleW(None).unwrap();
        HOOK.store(SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(inst.into()), 0).map(|h| h.0 as isize).unwrap_or(0), Relaxed);
        for (n, p) in [(w!("HarborRustDesk"), on_desk as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT), (w!("HarborRustWall"), on_wall)] { RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(p), hInstance: inst.into(), lpszClassName: n, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() }); }
        tidy(); SetTimer(None, 0, 700, None); let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { if m.message == WM_TIMER || m.message == WM_APP { tidy(); } DispatchMessageW(&m); }
        let _ = UnhookWindowsHookEx(HHOOK(HOOK.load(Relaxed) as _)); let s = SHEET.swap(0, Relaxed); if s != 0 { let _ = DestroyWindow(sys::h(s)); } for w in WALLS.lock().unwrap().drain(..) { let _ = DestroyWindow(sys::h(w.1)); }
    }).unwrap()
}
pub fn nudge() { unsafe { let _ = PostThreadMessageW(THREAD.load(Relaxed), WM_APP, WPARAM(0), LPARAM(0)); } }
pub fn stop() { unsafe { let _ = PostThreadMessageW(THREAD.load(Relaxed), WM_QUIT, WPARAM(0), LPARAM(0)); } }

fn tap(k: u16, up: bool) { let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(k), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) } | if k == 0x5B || k == 0x5C { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) }, dwExtraInfo: OURS, ..Default::default() } } }; unsafe { SendInput(&[i], size_of::<INPUT>() as i32); } }
unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
        if code == 0 && k.dwExtraInfo != OURS && OWN_START.load(Relaxed) {
            let (win, press) = (k.vkCode == 0x5B || k.vkCode == 0x5C, w.0 == 0x100 || w.0 == 0x104);
            if win && press { if !DOWN.swap(true, Relaxed) { ALONE.store(true, Relaxed); } }
            else if win { let t = DOWN.swap(false, Relaxed) && ALONE.load(Relaxed) && !FULL.load(Relaxed); if t { tap(0xE8, false); tap(0xE8, true); tap(k.vkCode as u16, true); wake(Act::Launcher); return LRESULT(1); } }     // a do-nothing key first, so Windows does not open Start
            else if press && DOWN.load(Relaxed) {
                ALONE.store(false, Relaxed);
                let a = match k.vkCode { 0x53 | 0x51 => Some(Act::Launcher), 0x41 => Some(Act::Panel(false)), 0x4E => Some(Act::Panel(true)), 0x43 if CLAUDE.load(Relaxed) => Some(Act::Ask), 9 => Some(Act::Overview), _ => None };
                if let Some(a) = a && !FULL.load(Relaxed) && ![0x10, 0x11, 0x12].iter().any(|k| sys::held(*k)) { tap(0xE8, false); tap(0xE8, true); wake(a); return LRESULT(1); }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Where to sit: the parent window, and the window to go just beneath.
unsafe fn behind() -> (HWND, HWND) {
    unsafe extern "system" fn each(w: HWND, l: LPARAM) -> BOOL { unsafe { if FindWindowExW(Some(w), None, w!("SHELLDLL_DefView"), None).is_ok_and(|x| !x.is_invalid()) { *(l.0 as *mut HWND) = FindWindowExW(None, Some(w), w!("WorkerW"), None).unwrap_or_default(); } true.into() } }
    unsafe {
        let p = FindWindowW(w!("Progman"), None).unwrap_or_default(); let _ = SendMessageTimeoutW(p, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None); let i = FindWindowExW(Some(p), None, w!("SHELLDLL_DefView"), None).unwrap_or_default();
        if !i.is_invalid() && FindWindowExW(Some(p), None, w!("WorkerW"), None).is_ok_and(|x| !x.is_invalid()) { return (p, i); }
        let mut f = HWND::default(); let _ = EnumWindows(Some(each), LPARAM(&mut f as *mut _ as isize)); (f, HWND::default())
    }
}

fn tidy() {
    unsafe {
        let inst: Option<HINSTANCE> = GetModuleHandleW(None).ok().map(|m| m.into());
        // a see-through sheet over the empty desktop, only while the icons are hidden
        let mut s = SHEET.load(Relaxed); if s != 0 && !IsWindow(Some(sys::h(s))).as_bool() { s = 0; }
        if !HIDE_ICONS.load(Relaxed) { if s != 0 { let _ = DestroyWindow(sys::h(s)); s = 0; } }
        else { let (host, view) = sys::icon_host(); if let Some(r) = (!view.is_invalid()).then(|| sys::area(view)).flatten() { let (w, h) = (r.right - r.left, r.bottom - r.top);
            if s == 0 && let Ok(x) = CreateWindowExW(WS_EX_LAYERED | WS_EX_NOACTIVATE, w!("HarborRustDesk"), w!("Harbor desktop"), WS_CHILD, 0, 0, w, h, Some(host), None, inst, None) { let _ = SetLayeredWindowAttributes(x, COLORREF(0), 1, LWA_ALPHA); s = x.0 as isize; }
            if s != 0 { let _ = SetWindowPos(sys::h(s), Some(HWND_TOP), 0, 0, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW); } } }
        SHEET.store(s, Relaxed);
        let want = WANT.lock().unwrap().clone(); let mut have = WALLS.lock().unwrap(); if have.len() == want.len() && have.iter().zip(&want).all(|(a, b)| a.0 == *b && IsWindow(Some(sys::h(a.1))).as_bool()) { return; }
        for w in have.drain(..) { let _ = DestroyWindow(sys::h(w.1)); } let (p, below) = behind(); if p.is_invalid() { return; }
        for r in want {
            let (w, h) = (r[2] - r[0], r[3] - r[1]); let Ok(x) = CreateWindowExW(WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, w!("HarborRustWall"), w!("Harbor wallpaper"), WS_CHILD | WS_CLIPSIBLINGS, 0, 0, w, h, Some(p), None, inst, None) else { continue };
            let _ = SetLayeredWindowAttributes(x, COLORREF(0), 255, LWA_ALPHA); let mut o = POINT { x: r[0], y: r[1] }; let _ = ScreenToClient(p, &mut o); let _ = SetWindowPos(x, Some(below), o.x, o.y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW); have.push((r, x.0 as isize));
        }
    }
}

unsafe extern "system" fn on_desk(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { match m { WM_RBUTTONUP => { wake(Act::DeskMenu); LRESULT(0) } WM_CONTEXTMENU => LRESULT(0), WM_LBUTTONDOWN => { let _ = SetForegroundWindow(FindWindowW(w!("Progman"), None).unwrap_or_default()); LRESULT(0) } _ => DefWindowProcW(h, m, w, l) } }
}
unsafe extern "system" fn on_wall(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { DefWindowProcW(h, m, w, l) } }
