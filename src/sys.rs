//! Talking to Windows: open windows, apps and their icons, the taskbar, sound and files.
use crate::ui::Pic;
use std::{collections::HashMap, ffi::c_void, mem::size_of, path::Path};
use windows::{Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, Media::Audio::{Endpoints::*, *}, Storage::{EnhancedStorage::*, FileSystem::*, Packaging::Appx::*}, System::{Com::{StructuredStorage::*, *}, Power::*, Registry::*, Threading::*}, UI::{Input::KeyboardAndMouse::*, Shell::{PropertiesSystem::*, *}, WindowsAndMessaging::*}}, core::*};

pub fn log(s: impl std::fmt::Display) {
    use std::io::Write; if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(crate::data_dir().join("harbor.log")) { let _ = writeln!(f, "{} {s}", stamp()); }
}
pub fn stamp() -> String { let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }; format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond) }
pub fn com() { unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); } }
pub fn text(p: PWSTR) -> String { unsafe { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s } }

pub fn h(v: isize) -> HWND { HWND(v as *mut c_void) }
pub fn class(w: HWND) -> String { let mut b = [0u16; 256]; let n = unsafe { GetClassNameW(w, &mut b) }; String::from_utf16_lossy(&b[..n.max(0) as usize]) }
pub fn title(w: HWND) -> String { let mut b = [0u16; 512]; let n = unsafe { GetWindowTextW(w, &mut b) }; String::from_utf16_lossy(&b[..n.max(0) as usize]) }
pub fn area(w: HWND) -> Option<RECT> { let mut r = RECT::default(); unsafe { GetWindowRect(w, &mut r) }.ok().map(|_| r) }
pub fn pid_of(w: HWND) -> u32 { let mut p = 0; unsafe { GetWindowThreadProcessId(w, Some(&mut p)); } p }
pub static POINTER: std::sync::Mutex<(i32, i32)> = std::sync::Mutex::new((-9999, -9999));
pub fn cursor() -> POINT { if crate::wall::quiet() { let p = POINTER.lock().unwrap(); return POINT { x: p.0, y: p.1 }; } let mut p = POINT::default(); unsafe { let _ = GetCursorPos(&mut p); } p }
pub fn held(k: i32) -> bool { unsafe { GetAsyncKeyState(k) < 0 } }
fn cloaked(w: HWND) -> bool { let mut v = 0u32; unsafe { DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut v as *mut _ as _, 4) }.is_ok() && v != 0 }

pub fn exe_of(pid: u32) -> String { unsafe { let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() }; let mut b = [0u16; 1024]; let mut n = 1024; let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok(); let _ = CloseHandle(p); if ok { String::from_utf16_lossy(&b[..n as usize]) } else { String::new() } } }
pub fn store_id(pid: u32) -> String { unsafe { let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() }; let mut b = [0u16; 512]; let mut n = 512; let ok = GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr()))) == ERROR_SUCCESS; let _ = CloseHandle(p); if ok && n > 0 { String::from_utf16_lossy(&b[..n as usize - 1]) } else { String::new() } } }
fn read(s: &IPropertyStore, k: &PROPERTYKEY) -> String { unsafe { s.GetValue(k).ok().and_then(|v| PropVariantToStringAlloc(&v).ok()).map(text).unwrap_or_default() } }
fn id_of_window(w: HWND) -> String { unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(w).map(|s| read(&s, &PKEY_AppUserModel_ID)).unwrap_or_default() } }
fn file_prop(f: &str, k: &PROPERTYKEY) -> String { unsafe { SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(&HSTRING::from(f), None, GPS_DEFAULT).map(|s| read(&s, k)).unwrap_or_default() } }
const TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25), pid: 2 };
pub fn shell_name(p: &str) -> String { unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p), None).and_then(|i| i.GetDisplayName(SIGDN_NORMALDISPLAY)).map(text).unwrap_or_default() } }
fn stem(p: &str) -> String { Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() }

pub fn name_of_exe(exe: &str) -> String {
    let n = (|| unsafe {
        let f = HSTRING::from(exe); let size = GetFileVersionInfoSizeW(&f, None); if size == 0 { return None; } let mut b = vec![0u8; size as usize]; GetFileVersionInfoW(&f, None, size, b.as_mut_ptr() as _).ok()?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0u32); if !VerQueryValueW(b.as_ptr() as _, w!("\\VarFileInfo\\Translation"), &mut p, &mut n).as_bool() || n < 4 { return None; } let l = *(p as *const [u16; 2]);
        let k = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", l[0], l[1])); if !VerQueryValueW(b.as_ptr() as _, &k, &mut p, &mut n).as_bool() || n < 2 { return None; }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, n as usize)).trim_end_matches('\0').trim().to_string())
    })(); n.filter(|s| !s.is_empty()).unwrap_or_else(|| stem(exe))
}

// ---- open windows ----

#[derive(Clone, PartialEq, Debug)] pub struct Win { pub h: isize, pub title: String, pub exe: String, pub id: String }
impl Win {
    pub fn store(&self) -> bool { let e = self.exe.to_lowercase(); e.ends_with("applicationframehost.exe") || e.contains("\\windowsapps\\") && self.id.contains('!') }
    pub fn path(&self) -> String { if self.store() && !self.id.is_empty() { format!("shell:AppsFolder\\{}", self.id) } else { self.exe.clone() } }
}
#[derive(Default)] pub struct Tracker { cache: HashMap<(isize, u32), (String, String)> }
impl Tracker {
    /// The windows Alt+Tab would show.
    pub fn scan(&mut self) -> Vec<Win> {
        unsafe extern "system" fn each(w: HWND, l: LPARAM) -> BOOL { unsafe { (*(l.0 as *mut Vec<isize>)).push(w.0 as isize); } true.into() }
        let mut all: Vec<isize> = vec![]; unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)); }
        let me = std::process::id(); let mut out = vec![]; let mut seen = vec![];
        for v in all {
            let w = h(v); unsafe {
                if !IsWindowVisible(w).as_bool() { continue; } let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
                if ex & WS_EX_APPWINDOW.0 == 0 && (ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 || GetWindow(w, GW_OWNER).is_ok_and(|o| !o.is_invalid())) { continue; }
            }
            let t = title(w); if t.is_empty() || cloaked(w) || matches!(class(w).as_str(), "Progman" | "WorkerW") { continue; } let pid = pid_of(w); if pid == me { continue; }
            seen.push((v, pid)); let c = self.cache.entry((v, pid)).or_insert_with(|| { let e = exe_of(pid); let mut i = id_of_window(w); if e.to_lowercase().contains("\\windowsapps\\") { let s = store_id(pid); if !s.is_empty() { i = s; } } (e, i) });
            if !c.0.is_empty() { out.push(Win { h: v, title: t, exe: c.0.clone(), id: c.1.clone() }); }
        }
        self.cache.retain(|k, _| seen.contains(k)); out
    }
}

// ---- apps ----

#[derive(Clone, Default)] pub struct AppEntry { pub path: String, pub name: String, pub exe: String, pub id: String, pub proc_: String, pub pinned: bool, pub icon: Option<Pic>, pub wins: Vec<Win> }
fn same(a: &str, b: &str) -> bool { !a.is_empty() && a.to_lowercase() == b.to_lowercase() }
fn file(p: &str) -> &str { p.rsplit('\\').next().unwrap_or(p) }
impl AppEntry {
    pub fn from(path: &str, pinned: bool) -> Self {
        let mut e = AppEntry { path: path.into(), pinned, ..Default::default() }; let low = path.to_lowercase();
        if low.starts_with("shell:") { e.id = path.split_once('\\').map(|x| x.1.to_string()).unwrap_or_default(); e.name = shell_name(path); if !e.id.contains('!') { e.exe = file_prop(path, &TARGET); } }
        else if low.ends_with(".lnk") {
            e.name = stem(path); e.id = file_prop(path, &PKEY_AppUserModel_ID); let (target, args) = shortcut(path);
            if let Some((_, a)) = args.split_once("--processStart") { e.proc_ = a.trim().split(' ').next().unwrap_or("").trim_matches('"').into(); } else if !(target.to_lowercase().ends_with("explorer.exe") && !args.is_empty()) { e.exe = target; }
            if e.id == "Microsoft.Windows.Explorer" { e.exe = format!("{}\\explorer.exe", std::env::var("WINDIR").unwrap_or("C:\\Windows".into())); }
        } else { e.exe = path.into(); e.name = name_of_exe(path); }
        if e.name.is_empty() { e.name = stem(path); } e.icon = icon(path, 160); e
    }
    pub fn owns(&self, w: &Win) -> bool {
        same(&self.id, &w.id) || same(&self.exe, &w.exe) || same(&self.proc_, file(&w.exe))
            || !self.exe.is_empty() && same(file(&self.exe), file(&w.exe)) && w.exe.to_lowercase().starts_with(&(self.exe[..self.exe.len() - file(&self.exe).len()].to_lowercase()))
    }
    pub fn launch(&self) { opened(); let p = self.path.clone(); std::thread::spawn(move || { com(); if p.starts_with("shell:") { run("explorer.exe", &p, ""); } else { let d = if p.to_lowercase().ends_with(".exe") { Path::new(&p).parent().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default() } else { String::new() }; run(&p, "", &d); } }); }
}
pub fn shortcut(p: &str) -> (String, String) {
    (|| -> Result<(String, String)> { unsafe { let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?; l.cast::<IPersistFile>()?.Load(&HSTRING::from(p), STGM_READ)?; let (mut a, mut b) = ([0u16; 1024], [0u16; 1024]); let _ = l.GetPath(&mut a, std::ptr::null_mut(), 0); let _ = l.GetArguments(&mut b); let s = |x: &[u16]| String::from_utf16_lossy(&x[..x.iter().position(|c| *c == 0).unwrap_or(0)]); Ok((s(&a), s(&b))) } })().unwrap_or_default()
}
/// Ends the program once everything is saved and given back. A normal exit unloads DirectX while threads still hold parts of it, which Windows logs as a crash.
pub fn end(code: u32) -> ! { unsafe { let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), code); } std::process::exit(code as i32) }
/// Set when something was opened, so that closing Harbor's launcher does not put a game back in front of it.
pub static OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn opened() { OPENED.store(true, std::sync::atomic::Ordering::Relaxed); }
pub fn run(f: &str, args: &str, dir: &str) -> bool { unsafe { let r = ShellExecuteW(None, None, &HSTRING::from(f), &HSTRING::from(args), &HSTRING::from(dir), SW_SHOWNORMAL); if (r.0 as isize) <= 32 { log(format!("could not start {f}: {}", r.0 as isize)); false } else { true } } }
/// Starts something without making the interface wait for it.
pub fn go(f: impl Into<String>, args: impl Into<String>) { opened(); let (f, a) = (f.into(), args.into()); std::thread::spawn(move || { com(); run(&f, &a, ""); }); }

/// The shell's own icon for a file, shortcut or Store app, transparency kept.
pub fn icon(path: &str, px: i32) -> Option<Pic> {
    unsafe { let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?; let b = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_ICONONLY).ok()?; let p = bits(b); let _ = DeleteObject(b.into()); p }
}
unsafe fn bits(b: HBITMAP) -> Option<Pic> {
    unsafe {
        let mut m = BITMAP::default(); if GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut m as *mut _ as _)) == 0 { return None; } let (w, hh) = (m.bmWidth, m.bmHeight.abs()); let mut v = vec![0u8; (w * hh * 4) as usize];
        let mut i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -hh, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let dc = GetDC(None); let n = GetDIBits(dc, b, 0, hh as u32, Some(v.as_mut_ptr() as _), &mut i, DIB_RGB_COLORS); ReleaseDC(None, dc); if n == 0 { return None; }
        if v.chunks_exact(4).all(|p| p[3] == 0) { for p in v.chunks_exact_mut(4) { p[3] = 255; } } Some(Pic::new(w as u32, hh as u32, v))
    }
}
/// A picture file, decoded and scaled to cover a size.
pub fn load_cover(path: &str, w: u32, hh: u32) -> Option<Pic> {
    use windows::Win32::Graphics::Imaging::*;
    (|| -> Result<Pic> { unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?; let d = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?; decode(&f, &d, w, hh)
    } })().ok()
}
pub fn load_bytes(b: &[u8], w: u32, hh: u32) -> Option<Pic> {
    use windows::Win32::Graphics::Imaging::*;
    (|| -> Result<Pic> { unsafe { let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?; let s = f.CreateStream()?; s.InitializeFromMemory(b)?; let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?; decode(&f, &d, w, hh) } })().ok()
}
unsafe fn decode(f: &windows::Win32::Graphics::Imaging::IWICImagingFactory, d: &windows::Win32::Graphics::Imaging::IWICBitmapDecoder, w: u32, hh: u32) -> Result<Pic> {
    use windows::Win32::Graphics::Imaging::*;
    unsafe {
        let fr = d.GetFrame(0)?; let (mut iw, mut ih) = (0, 0); fr.GetSize(&mut iw, &mut ih)?; let k = (w as f64 / iw as f64).max(hh as f64 / ih as f64); let (sw, sh) = (((iw as f64 * k).round() as u32).max(w), ((ih as f64 * k).round() as u32).max(hh));
        let s = f.CreateBitmapScaler()?; s.Initialize(&fr, sw, sh, WICBitmapInterpolationModeFant)?; let c = f.CreateFormatConverter()?; c.Initialize(&s, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        let mut v = vec![0u8; (w * hh * 4) as usize]; c.CopyPixels(&WICRect { X: ((sw - w) / 2) as i32, Y: ((sh - hh) / 2) as i32, Width: w as i32, Height: hh as i32 }, w * 4, &mut v)?; Ok(Pic::new(w, hh, v))
    }
}
pub fn wallpaper_file() -> String { if crate::wall::quiet() && let Ok(f) = std::env::var("HARBOR_WALL") { return f; } let mut b = [0u16; 1024]; unsafe { let _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, 1024, Some(b.as_mut_ptr() as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); } String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]) }

pub fn activate(v: isize) { opened(); unsafe { let w = h(v); if IsIconic(w).as_bool() { let _ = ShowWindowAsync(w, SW_RESTORE); } if !SetForegroundWindow(w).as_bool() { SwitchToThisWindow(w, true); } } }
/// Gives one of our own windows the keyboard after you asked for it. Windows sometimes refuses the plain way.
pub fn take_keyboard(w: HWND) {
    if crate::wall::quiet() { return; }
    unsafe {
        if GetForegroundWindow() == w || SetForegroundWindow(w).as_bool() && GetForegroundWindow() == w { let _ = SetFocus(Some(w)); return; }
        let f = GetForegroundWindow(); let (me, it) = (GetCurrentThreadId(), GetWindowThreadProcessId(f, None)); if f.is_invalid() || it == me || IsHungAppWindow(f).as_bool() || !AttachThreadInput(me, it, true).as_bool() { SwitchToThisWindow(w, true); return; }
        let _ = SetForegroundWindow(w); let _ = AttachThreadInput(me, it, false); let _ = SetFocus(Some(w));
    }
}

// ---- the parts of Windows that Harbor stands in for ----

pub fn taskbar() -> HWND { unsafe { let mut w = FindWindowExW(None, None, w!("Shell_TrayWnd"), None).unwrap_or_default(); while !w.is_invalid() { if exe_of(pid_of(w)).to_lowercase().ends_with("\\explorer.exe") { return w; } w = FindWindowExW(None, Some(w), w!("Shell_TrayWnd"), None).unwrap_or_default(); } w } }
pub fn auto_hide() -> bool { unsafe { let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() }; SHAppBarMessage(ABM_GETSTATE, &mut d) as u32 & ABS_AUTOHIDE != 0 } }
pub fn set_auto_hide(on: bool) { unsafe { let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: taskbar(), lParam: LPARAM(if on { 1 } else { 2 }), ..Default::default() }; SHAppBarMessage(ABM_SETSTATE, &mut d); } }
pub fn show_taskbar(on: bool) { let w = taskbar(); unsafe { if !w.is_invalid() && IsWindowVisible(w).as_bool() != on { let _ = ShowWindow(w, if on { SW_SHOW } else { SW_HIDE }); } } }
/// Maximised the normal way, which is not fullscreen even where nothing else takes up space.
pub fn maximised(w: HWND) -> bool { unsafe { IsZoomed(w).as_bool() && GetWindowLongPtrW(w, GWL_STYLE) as u32 & (WS_CAPTION.0 | WS_THICKFRAME.0) != 0 } }
/// Where the space for windows starts on the screen at a point.
pub fn work_top(x: i32, y: i32) -> Option<i32> { unsafe { let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST); let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }; GetMonitorInfoW(m, &mut i).as_bool().then_some(i.rcWork.top) } }
/// The Windows taskbars on your other screens.
pub fn show_others(on: bool) { unsafe { let mut w = HWND::default(); while let Ok(n) = FindWindowExW(None, (!w.is_invalid()).then_some(w), w!("Shell_SecondaryTrayWnd"), None) { if n.is_invalid() { break; } w = n; if IsWindowVisible(w).as_bool() != on { let _ = ShowWindow(w, if on { SW_SHOWNA } else { SW_HIDE }); } } } }
pub fn icon_host() -> (HWND, HWND) {
    unsafe extern "system" fn each(w: HWND, l: LPARAM) -> BOOL { unsafe { let v = FindWindowExW(Some(w), None, w!("SHELLDLL_DefView"), None).unwrap_or_default(); if !v.is_invalid() { *(l.0 as *mut HWND) = v; return false.into(); } true.into() } }
    unsafe { let mut v = FindWindowExW(FindWindowW(w!("Progman"), None).ok(), None, w!("SHELLDLL_DefView"), None).unwrap_or_default(); if v.is_invalid() { let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize)); } (if v.is_invalid() { v } else { GetParent(v).unwrap_or_default() }, v) }
}
fn icon_list() -> HWND { let v = icon_host().1; if v.is_invalid() { v } else { unsafe { FindWindowExW(Some(v), None, w!("SysListView32"), None).unwrap_or_default() } } }
pub fn icons_shown() -> bool { let w = icon_list(); !w.is_invalid() && unsafe { GetWindowLongPtrW(w, GWL_STYLE) } as u32 & WS_VISIBLE.0 != 0 }
pub fn show_icons(on: bool) { let w = icon_list(); if !w.is_invalid() { unsafe { let _ = ShowWindowAsync(w, if on { SW_SHOWNA } else { SW_HIDE }); } } }

pub fn accent() -> u32 { unsafe { let (mut c, mut o) = (0u32, BOOL::default()); if DwmGetColorizationColor(&mut c, &mut o).is_ok() { c | 0xFF000000 } else { 0xFF4C9BE8 } } }
pub fn motion() -> bool { unsafe { let mut b = BOOL::from(true); let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut b as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); b.as_bool() } }
pub fn battery() -> Option<(u8, bool)> { unsafe { let mut p = SYSTEM_POWER_STATUS::default(); GetSystemPowerStatus(&mut p).ok()?; (p.BatteryLifePercent <= 100 && p.BatteryFlag & 128 == 0).then_some((p.BatteryLifePercent, p.ACLineStatus == 1)) } }
pub fn reg_str(key: &str, name: &str) -> Option<String> { unsafe { let mut b = [0u16; 512]; let mut n = 1024u32; RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).ok().ok()?; Some(String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)])) } }
pub fn reg_num(key: &str, name: &str) -> Option<u32> { unsafe { let (mut v, mut n) = (0u32, 4u32); RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)).ok().ok()?; Some(v) } }

pub fn press(keys: &[u16]) { let one = |k: u16, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(k), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, dwExtraInfo: crate::desk::OURS, ..Default::default() } } }; let v: Vec<INPUT> = keys.iter().map(|k| one(*k, false)).chain(keys.iter().rev().map(|k| one(*k, true))).collect(); unsafe { SendInput(&v, size_of::<INPUT>() as i32); } }

// ---- volume ----

fn endpoint() -> Result<IAudioEndpointVolume> { unsafe { let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?; e.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None) } }
pub fn volume() -> Option<(i32, bool)> { unsafe { let e = endpoint().ok()?; Some(((e.GetMasterVolumeLevelScalar().ok()? * 100.).round() as i32, e.GetMute().ok()?.as_bool())) } }
pub fn set_volume(v: i32) { unsafe { if let Ok(e) = endpoint() { let _ = e.SetMasterVolumeLevelScalar(v.clamp(0, 100) as f32 / 100., std::ptr::null()); if v > 0 { let _ = e.SetMute(false, std::ptr::null()); } } } }
pub fn set_mute(m: bool) { unsafe { if let Ok(e) = endpoint() { let _ = e.SetMute(m, std::ptr::null()); } } }

// ---- starting with Windows ----
// Both Harbors share one entry, because only one of them can run.

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"); const ALLOWED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
/// (this copy starts, another copy starts). Switched off in Task Manager counts as off.
pub fn autostart() -> (bool, bool) { autostart_of(&std::env::current_exe().unwrap_or_default()) }
pub fn set_autostart(on: bool) { set_autostart_of(&std::env::current_exe().unwrap_or_default(), on) }
/// Is this copy the one the entry names, even if Task Manager has switched it off?
pub fn autostart_named(exe: &Path) -> bool { reg_str("Software\\Microsoft\\Windows\\CurrentVersion\\Run", "Harbor").is_some_and(|v| v.trim_matches('"').eq_ignore_ascii_case(&exe.to_string_lossy())) }
pub fn autostart_of(exe: &Path) -> (bool, bool) {
    if reg_str("Software\\Microsoft\\Windows\\CurrentVersion\\Run", "Harbor").is_none() { return (false, false); } let mut b = [0u8; 16]; let mut n = 16u32;
    if unsafe { RegGetValueW(HKEY_CURRENT_USER, ALLOWED, w!("Harbor"), RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr() as _), Some(&mut n)) }.is_ok() && b[0] & 1 == 1 { return (false, false); }
    let me = autostart_named(exe); (me, !me)
}
pub fn set_autostart_of(exe: &Path, on: bool) {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, ALLOWED, w!("Harbor")); if !on { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Harbor")); return; }
        let v: Vec<u16> = format!("\"{}\"\0", exe.display()).encode_utf16().collect(); if let Err(e) = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("Harbor"), REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2).ok() { log(format!("start with Windows: {e}")); }
    }
}
