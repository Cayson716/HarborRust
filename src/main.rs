//! Harbor, in Rust: a desktop for Windows 11 with its own dock, bar, launcher, widgets and wallpaper.
#![windows_subsystem = "windows"]
#![allow(clippy::too_many_arguments)]
mod access; mod bar; mod core; mod desk; mod disp; mod dock; mod edit; mod gfx; mod launch; mod media; mod menu; mod net; mod opt; mod over; mod panel; mod scenes; mod set; mod setup; mod sound; mod spaces; mod sys; mod test; mod theme; mod tray; mod ui; mod update; mod wall; mod widgets;
pub use crate::core::{Act, Core, Shared, View, wake}; pub use set::data_dir;
use windows::{Win32::{Foundation::*, System::Threading::*, UI::HiDpi::*}, core::*};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect(); unsafe { let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); } sys::com();
    if let [g, exe, data] = &a[..] && g == "--apply" { set::use_dir(data); return update::apply(exe.as_ref()); }
    if a.first().is_none_or(|x| x != "--guard" && x != "--quit") && setup::begin(&a) { return; }
    // helper copy: waits for Harbor to end for any reason, then puts Windows back the way it was
    if let [g, id, auto, icons] = &a[..] && g == "--guard" {
        unsafe { if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, id.parse().unwrap_or(0)) { WaitForSingleObject(p, INFINITE); } } sys::set_auto_hide(auto == "true"); sys::show_taskbar(true); sys::show_others(true); if icons == "true" { sys::show_icons(true); } return;
    }
    if wall::quiet() { std::panic::set_hook(Box::new(|i| sys::log(format!("panic: {i}")))); if let Err(e) = core::run() { sys::log(format!("stopped: {e}")); } sys::end(0) }
    let stop = unsafe { CreateEventW(None, false, false, w!("HarborRustQuit")).unwrap() }; if a.first().is_some_and(|x| x == "--quit") { unsafe { let _ = SetEvent(stop); } return; }
    let test = std::env::var("HARBOR_TEST").is_ok_and(|v| v == "1"); let lock = || unsafe { let m = CreateMutexW(None, true, w!("HarborDesktop")); let busy = GetLastError() == ERROR_ALREADY_EXISTS; if busy && let Ok(m) = &m { let _ = CloseHandle(*m); } !busy };
    // two Harbors cannot share one desktop, so starting this one asks the other to close first
    if !lock() {
        if unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("HarborRustDesktop")) }.is_ok() || test { return; }
        if let Ok(e) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, w!("HarborQuit")) } { unsafe { let _ = SetEvent(e); let _ = CloseHandle(e); } }
        let mut ok = false; for _ in 0..80 { std::thread::sleep(std::time::Duration::from_millis(100)); if lock() { ok = true; break; } } if !ok { sys::log("the other Harbor did not close"); return; } std::thread::sleep(std::time::Duration::from_millis(1200));
    }
    let _mine = unsafe { CreateMutexW(None, true, w!("HarborRustDesktop")) }; unsafe { let _ = ResetEvent(stop); }
    std::panic::set_hook(Box::new(|i| sys::log(format!("panic: {i}"))));
    let s = stop.0 as isize; std::thread::spawn(move || { unsafe { WaitForSingleObject(HANDLE(s as _), INFINITE); } wake(Act::Do(Box::new(|c| c.quit = true))); });
    if let Err(e) = core::run() { sys::log(format!("stopped: {e}")); }
    sys::end(0)
}
