//! Clicks and types for Claude. Everything goes through the checks here first, whatever Claude asked for:
//! only apps you allowed, never Harbor itself or a terminal, never a password box, and a yes from you before anything that sends, deletes or buys.
use crate::{ask, claude::{Run, Shot}, desk::OURS, launch, sys::{self, h}};
use serde_json::Value;
use std::{collections::HashSet, sync::{Mutex, atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, Ordering::SeqCst}, mpsc::channel}, time::Duration};
use windows::{Win32::{Foundation::*, System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64, Threading::GetCurrentThreadId}, UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}, core::*};

// ---- your own mouse and keyboard, watched only while Claude is at work ----

static THREAD: AtomicU32 = AtomicU32::new(0); static WAITING: AtomicI32 = AtomicI32::new(0); pub static PAUSED: AtomicBool = AtomicBool::new(false); static MOVED: AtomicI32 = AtomicI32::new(0); static SINCE: AtomicI64 = AtomicI64::new(0); static QUIET: AtomicI64 = AtomicI64::new(0); static KEYS_FROM: AtomicI64 = AtomicI64::new(0); static ESC: AtomicI64 = AtomicI64::new(-9999);
static JOIN: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None); static BUSY: Mutex<()> = Mutex::new(());
fn ms() -> i64 { unsafe { GetTickCount64() as i64 } } pub fn nap(n: u64) { std::thread::sleep(Duration::from_millis(n)); }
pub fn active() -> bool { THREAD.load(SeqCst) != 0 }

fn begin() -> std::result::Result<(), String> {
    if active() { return Ok(()); } QUIET.store(ms() + 500, SeqCst); KEYS_FROM.store(0, SeqCst); ESC.store(-9999, SeqCst); WAITING.store(0, SeqCst); PAUSED.store(false, SeqCst); let (tx, rx) = channel();
    let t = std::thread::Builder::new().name("claude-control".into()).spawn(move || unsafe { let inst = GetModuleHandleW(None).unwrap(); let m = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(inst.into()), 0); let k = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(inst.into()), 0); let ok = m.is_ok() && k.is_ok(); if ok { THREAD.store(GetCurrentThreadId(), SeqCst); } let _ = tx.send(ok); if ok { let mut q = MSG::default(); while GetMessageW(&mut q, None, 0, 0).as_bool() {} } if let Ok(m) = m { let _ = UnhookWindowsHookEx(m); } if let Ok(k) = k { let _ = UnhookWindowsHookEx(k); } }).map_err(|e| e.to_string())?;
    if rx.recv_timeout(Duration::from_secs(3)) != Ok(true) { return Err("Harbor couldn't watch for your mouse, so Claude wasn't given control.".into()); } *JOIN.lock().unwrap() = Some(t); Ok(())
}
pub fn end() { let t = THREAD.swap(0, SeqCst); if t != 0 { unsafe { let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0)); } if let Some(j) = JOIN.lock().unwrap().take() { let _ = j.join(); } } WAITING.store(0, SeqCst); PAUSED.store(false, SeqCst); ask::hand_rest(); }
/// While you're answering a card, your mouse is yours.
pub fn waiting(on: bool) { if on { WAITING.fetch_add(1, SeqCst); } else { QUIET.store(ms() + 1200, SeqCst); KEYS_FROM.store(ms() + 200, SeqCst); MOVED.store(0, SeqCst); let _ = WAITING.fetch_update(SeqCst, SeqCst, |v| Some((v - 1).max(0))); } }
fn pause() { if WAITING.load(SeqCst) == 0 && !PAUSED.swap(true, SeqCst) { waiting(true); ask::refresh(); } }
pub fn carry_on() { if PAUSED.swap(false, SeqCst) { waiting(false); } }
/// Waits while you have taken over. True if you had.
fn free(run: &Run) -> bool { if !PAUSED.load(SeqCst) { return false; } while PAUSED.load(SeqCst) && !run.stopped() { nap(30); } true }

unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { let m = &*(l.0 as *const MSLLHOOKSTRUCT); if code == 0 && m.dwExtraInfo != OURS && WAITING.load(SeqCst) == 0 && ms() > QUIET.load(SeqCst) { match w.0 { 0x200 => { let p = sys::cursor(); if ms() - SINCE.load(SeqCst) > 400 { SINCE.store(ms(), SeqCst); MOVED.store(0, SeqCst); } let d = (m.pt.x - p.x).abs() + (m.pt.y - p.y).abs(); if MOVED.fetch_add(d, SeqCst) + d > 30 { MOVED.store(0, SeqCst); pause(); } } 0x201 | 0x204 | 0x207 | 0x20A => pause(), _ => {} } } CallNextHookEx(None, code, w, l) }
}
unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let k = &*(l.0 as *const KBDLLHOOKSTRUCT); if code == 0 && k.dwExtraInfo != OURS && (w.0 == 0x100 || w.0 == 0x104) {
            if k.vkCode == 0x1B { if ms() - ESC.load(SeqCst) < 900 { ask::halt_soon(); } ESC.store(ms(), SeqCst); }                // twice always stops
            // your key pauses Claude and is dropped, so it can't land in the middle of what Claude is typing
            if WAITING.load(SeqCst) == 0 && ms() > KEYS_FROM.load(SeqCst) && k.vkCode != 0xE8 { pause(); if !matches!(k.vkCode, 0x1B | 0x10 | 0x11 | 0x12 | 0x14 | 0x90 | 0x91 | 0x5B | 0x5C | 0xA0..=0xB7) { return LRESULT(1); } }
        }
        CallNextHookEx(None, code, w, l)
    }
}

// ---- which apps ----

static ALLOWED: Mutex<Option<HashSet<String>>> = Mutex::new(None); static TARGET: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// Screens where you let it use an app, so it can keep looking there. Any other screen is asked about as usual.
static SHARED: Mutex<Option<HashSet<usize>>> = Mutex::new(None);
pub fn shared(n: usize) -> bool { SHARED.lock().unwrap().as_ref().is_some_and(|s| s.contains(&n)) } pub fn share(n: usize) { SHARED.lock().unwrap().get_or_insert_default().insert(n); }
pub fn forget() { *ALLOWED.lock().unwrap() = None; *SHARED.lock().unwrap() = None; TARGET.store(0, SeqCst); }

/// Places where a click could undo your protections, or where a line of text is a command.
const NEVER: [&str; 36] = ["cmd", "powershell", "powershell_ise", "pwsh", "windowsterminal", "wt", "conhost", "openconsole", "wsl", "bash", "mintty", "alacritty", "wezterm-gui", "ubuntu", "regedit", "mmc", "taskmgr", "msconfig", "gpedit", "sechealthui", "securityhealthhost", "consent", "credentialuibroker", "1password", "bitwarden", "keepass", "keepassxc", "lastpass", "dashlane", "protonpass", "nordpass", "claude", "harbor", "harborrust", "sh", "nu"];
const CHAT: [&str; 14] = ["discord", "slack", "teams", "ms-teams", "whatsapp", "whatsapp.root", "telegram", "signal", "messenger", "outlook", "olk", "thunderbird", "hxoutlook", "beeper"];
const WEB: [&str; 8] = ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc", "zen"]; const CODE: [&str; 8] = ["code", "cursor", "devenv", "windsurf", "zed", "rider64", "idea64", "pycharm64"];
/// Lower case, with everything that isn't a letter or number as a single space, so whole words can be looked for.
fn plain(s: &str) -> String { let t: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { ' ' }).collect(); format!(" {} ", t.split_whitespace().collect::<Vec<_>>().join(" ")) }
fn says(s: &str, words: &[&str]) -> bool { let p = plain(s); words.iter().any(|w| p.contains(&format!(" {w} "))) }
fn never_by_name(n: &str) -> bool { plain(n).contains(" keepass") || says(n, &["terminal", "powershell", "command prompt", "registry editor", "task manager", "windows security", "1password", "bitwarden", "lastpass", "dashlane", "claude", "harbor", "ubuntu", "wsl"]) }
const RISKY: [&str; 53] = ["send", "post", "publish", "submit", "delete", "remove", "erase", "wipe", "uninstall", "install", "buy", "purchase", "pay", "checkout", "check out", "place order", "place your order", "order now", "subscribe", "donate", "transfer", "withdraw", "confirm", "accept", "agree", "discard", "don t save", "dont save", "overwrite", "replace all", "clear all", "clear history", "clear data", "clear browsing", "empty", "reset", "sign out", "logout", "log out", "shutdown", "shut down", "restart", "format disk", "format drive", "reply", "share", "forward", "unsubscribe", "book now", "pay now", "delete all", "factory reset", "turn off"];
fn risky(n: &str) -> bool { says(n, &RISKY) }

#[derive(Clone)] struct Of { exe: String, name: String, file: String, mine: bool }
fn of(root: isize) -> Of {
    let mut pid = sys::pid_of(h(root)); if sys::class(h(root)) == "ApplicationFrameWindow" && let Ok(i) = unsafe { FindWindowExW(Some(h(root)), None, w!("Windows.UI.Core.CoreWindow"), None) } && !i.is_invalid() { pid = sys::pid_of(i); }
    let exe = sys::exe_of(pid); let file = std::path::Path::new(&exe).file_stem().unwrap_or_default().to_string_lossy().to_lowercase(); Of { name: if exe.is_empty() { String::new() } else { sys::name_of_exe(&exe) }, exe, file, mine: pid == std::process::id() }
}
type No = Option<String>;
/// Nothing when Claude may act in this window. Asks you the first time.
fn may(root: isize, run: &Run, screen: usize) -> No {
    if root == 0 { return Some("There is no window there.".into()); } let a = of(root); if a.mine { return Some("That is part of Harbor, which you can't use. To start an app, use mcp__harbor__open.".into()); } if a.exe.is_empty() { return Some("Windows won't say which app that is, so it can't be used.".into()); }
    if NEVER.contains(&a.file.as_str()) { return Some(format!("{} is off limits to you. The person has to do that part themselves.", a.name)); } let key = a.exe.to_lowercase(); if ALLOWED.lock().unwrap().as_ref().is_some_and(|s| s.contains(&key)) { return None; }
    let f = a.file.as_str(); let more = if WEB.contains(&f) { " That includes any site you're signed in to." } else if CODE.contains(&f) { " It can run code on your PC." } else if f == "explorer" { " It can move and change your files." } else if f == "systemsettings" { " It can change how Windows works." } else { "" };
    if !ask::allow(run, format!("Let Claude click and type in {}?{more} While it works, pictures of your screen go to Anthropic. This lasts until you start a new question.", a.name), "Allow") { return Some(format!("The person didn't allow you to use {}. Don't try again. Tell them how to do it themselves.", a.name)); }
    ALLOWED.lock().unwrap().get_or_insert_default().insert(key); if screen > 0 { share(screen); } None
}
fn sure(run: &Run, what: String) -> No { if ask::allow(run, what, "Go ahead") { None } else { Some("The person said no to that step. Don't try to do it another way. Stop and ask what they'd like.".into()) } }

/// Asks Windows about a control, but not for long. Some apps don't say, so Claude has to declare risky steps as well.
fn asking<T: Send + 'static>(f: impl FnOnce(&IUIAutomation) -> Option<T> + Send + 'static) -> Option<T> { let (tx, rx) = channel(); std::thread::spawn(move || unsafe { use windows::Win32::System::Com::*; let _ = CoInitializeEx(None, COINIT_MULTITHREADED); let r = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok().and_then(|u| f(&u)); let _ = tx.send(r); }); rx.recv_timeout(Duration::from_millis(900)).ok().flatten() }
fn name_at(x: i32, y: i32) -> Option<String> { asking(move |u| unsafe { let mut e = u.ElementFromPoint(POINT { x, y }).ok()?; let w = u.ControlViewWalker().ok()?; for _ in 0..3 { let t = e.CurrentControlType().ok()?; if t == UIA_EditControlTypeId || t == UIA_DocumentControlTypeId || t == UIA_WindowControlTypeId { return None; } let n = e.CurrentName().map(|b| String::from_utf16_lossy(&b)).unwrap_or_default(); if !n.trim().is_empty() { return Some(n.trim().to_string()); } e = w.GetParentElement(&e).ok()?; } None }) }
fn in_password() -> bool { asking(|u| unsafe { u.GetFocusedElement().ok()?.CurrentIsPassword().ok().map(|b| b.as_bool()) }).unwrap_or(false) }

// ---- the steps ----

pub const TOOK: &str = "The person took over for a moment and then told you to carry on. Nothing more was done. Things may have moved, so go by the new picture.";
fn str_(s: &Value, k: &str) -> String { s[k].as_str().unwrap_or("").to_string() } fn int(s: &Value, k: &str) -> Option<i32> { s[k].as_f64().map(|v| v.round() as i32) }
fn front() -> isize { unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT).0 as isize } } fn root_at(p: POINT) -> isize { ask::see_through(p); unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT).0 as isize } }
fn cut(s: &str, n: usize) -> String { if s.chars().count() > n { s.chars().take(n - 1).collect::<String>() + "…" } else { s.into() } }

/// Carries out a few steps in order and stops at the first that can't be done. Returns what to tell Claude.
pub fn act(on: &Shot, steps: &[Value], run: &Run) -> String {
    let _one = BUSY.lock().unwrap_or_else(|e| e.into_inner()); if let Err(e) = begin() { return e; } if free(run) { return TOOK.into(); }
    for (i, s) in steps.iter().enumerate() { if run.stopped() { return "Stopped.".into(); } if let Some(no) = if s.is_object() { step(on, s, run) } else { Some("That isn't a step.".into()) } { return if no == TOOK { no } else { format!("Stopped at step {} of {}, and nothing after it was done. {no}", i + 1, steps.len()) }; } nap(90); }
    if steps.len() == 1 { "Done.".into() } else { format!("Did all {} steps.", steps.len()) }
}
const HALTED: &str = "Stopped.";
fn step(on: &Shot, s: &Value, run: &Run) -> No {
    let act = str_(s, "act"); let risk = cut(str_(s, "risk").trim(), 160); if act == "wait" { let end = ms() + int(s, "amount").unwrap_or(500).clamp(100, 5000) as i64; while ms() < end && !run.stopped() { nap(25); } return free(run).then(|| TOOK.into()); }
    if act == "type" || act == "key" { return keys(&act, s, &risk, run); } if !["click", "double_click", "right_click", "hover", "drag", "scroll"].contains(&act.as_str()) { return Some("There is no step called that.".into()); }
    let a = on.area; let at = |x: i32, y: i32| POINT { x: a[0] + ((x as f64 + 0.5) * (a[2] - a[0]) as f64 / on.w as f64) as i32, y: a[1] + ((y as f64 + 0.5) * (a[3] - a[1]) as f64 / on.h as f64) as i32 }; let inside = |x: Option<i32>, y: Option<i32>| match (x, y) { (Some(x), Some(y)) if x >= 0 && y >= 0 && x < on.w as i32 && y < on.h as i32 => Some(at(x, y)), _ => None };
    let Some(p) = inside(int(s, "x"), int(s, "y")) else { return Some(format!("That point isn't inside the picture, which is {} by {}.", on.w, on.h)) }; let to = if act == "drag" { match inside(int(s, "x2"), int(s, "y2")) { Some(p) => p, None => return Some("A drag needs x2 and y2 inside the picture.".into()) } } else { p };
    ask::make_room(p); if act == "drag" { ask::make_room(to); } ask::hand_go(p); if free(run) { return Some(TOOK.into()); } if run.stopped() { return Some(HALTED.into()); }
    let root = root_at(p); if let Some(no) = may(root, run, on.screen) { return Some(no); } if act == "drag" { let r = root_at(to); if r != root && let Some(no) = may(r, run, 0) { return Some(no); } }
    if act == "click" || act == "double_click" || act == "drag" || act == "right_click" && !risk.is_empty() {
        let name = name_at(p.x, p.y).filter(|n| n.chars().count() <= 40 && risky(n)); let app = of(root).name; if !risk.is_empty() || name.is_some() { let mut q = if !risk.is_empty() { format!("Claude is about to do this in {app}: {risk}") } else { format!("Claude is about to press “{}” in {app}.", name.as_ref().unwrap()) }; if !risk.is_empty() && let Some(n) = &name { q += &format!(" The button says “{n}”."); } if let Some(no) = sure(run, q) { return Some(no); } }
    }
    if free(run) { return Some(TOOK.into()); } if run.stopped() { return Some(HALTED.into()); } if root_at(p) != root { return Some("The window there changed just before the click. Go by the new picture.".into()); }
    TARGET.store(root, SeqCst); let was = sys::cursor(); let swap = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0; let (l, r) = ((MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP), (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)); let (left, right) = if swap { (r, l) } else { (l, r) }; let press = |b: (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS)| { mouse(b.0, 0); mouse(b.1, 0); };
    go_to(p); nap(25);
    match act.as_str() {
        "click" => { ask::hand_tap(); press(left); } "double_click" => { ask::hand_tap(); press(left); nap(50); press(left); } "right_click" => { ask::hand_tap(); press(right); } "hover" => return None,       // the real pointer has to stay for a hover to last
        "scroll" => { let n = int(s, "amount").unwrap_or(-3).clamp(-30, 30); for _ in 0..n.abs() { if run.stopped() { break; } mouse(MOUSEEVENTF_WHEEL, if n > 0 { 120 } else { -120 }); nap(18); } }
        _ => { mouse(left.0, 0); for i in 1..=16 { if run.stopped() { break; } let q = POINT { x: p.x + (to.x - p.x) * i / 16, y: p.y + (to.y - p.y) * i / 16 }; go_to(q); ask::hand_jump(q); nap(16); } mouse(left.1, 0); }
    }
    nap(35); go_to(was); if run.stopped() { Some(HALTED.into()) } else { None }
}
fn mouse(f: MOUSE_EVENT_FLAGS, data: i32) { let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: f, mouseData: data as u32, dwExtraInfo: OURS, ..Default::default() } } }; unsafe { SendInput(&[i], size_of::<INPUT>() as i32); } }
fn go_to(p: POINT) { unsafe { let (l, t, w, hh) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)); let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: ((p.x - l) as f64 * 65536. / w as f64).ceil() as i32, dy: ((p.y - t) as f64 * 65536. / hh as f64).ceil() as i32, dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, dwExtraInfo: OURS, ..Default::default() } } }; SendInput(&[i], size_of::<INPUT>() as i32); } }

// ---- the keyboard ----

fn vk(k: &str) -> Option<u16> {
    let k = k.to_lowercase(); Some(match k.as_str() { "ctrl" | "control" => 0x11, "shift" => 0x10, "alt" => 0x12, "enter" | "return" => 13, "tab" => 9, "esc" | "escape" => 27, "space" => 32, "backspace" => 8, "delete" | "del" => 46, "insert" => 45, "home" => 36, "end" => 35, "pageup" => 33, "pagedown" => 34, "left" => 37, "up" => 38, "right" => 39, "down" => 40, "plus" | "=" => 0xBB, "minus" | "-" => 0xBD, "comma" | "," => 0xBC, "period" | "." => 0xBE, "/" => 0xBF, ";" => 0xBA, "[" => 0xDB, "]" => 0xDD, "'" => 0xDE, "`" => 0xC0, "\\" => 0xDC,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => s.as_bytes()[0].to_ascii_uppercase() as u16, s if s.starts_with('f') => { let n: u16 = s[1..].parse().ok().filter(|n| (1..=12).contains(n))?; 0x6F + n } _ => return None })
}
fn key(v: u16, up: bool) { let mut f = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }; if matches!(v, 33..=40 | 45 | 46) { f |= KEYEVENTF_EXTENDEDKEY; } let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(v), dwFlags: f, dwExtraInfo: OURS, ..Default::default() } } }; unsafe { SendInput(&[i], size_of::<INPUT>() as i32); } }
fn letter(c: u16) { for f in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] { let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: c, dwFlags: f, dwExtraInfo: OURS, ..Default::default() } } }; unsafe { SendInput(&[i], size_of::<INPUT>() as i32); } } }
/// Anything shaped like a card number: 13 to 19 digits, perhaps spaced, that pass the card checksum.
fn card(t: &str) -> bool {
    let ok = |d: &[u32]| (13..=19).contains(&d.len()) && d.iter().rev().enumerate().map(|(i, v)| if i % 2 == 1 { let v = v * 2; if v > 9 { v - 9 } else { v } } else { *v }).sum::<u32>() % 10 == 0; let mut run: Vec<u32> = vec![]; let mut gap = false;
    for c in t.chars().chain(['x']) { if let Some(d) = c.to_digit(10) { run.push(d); gap = false; } else if (c == ' ' || c == '-') && !gap && !run.is_empty() { gap = true; } else { if ok(&run) { return true; } run.clear(); gap = false; } } false
}
fn keys(act: &str, s: &Value, risk: &str, run: &Run) -> No {
    if free(run) { return Some(TOOK.into()); } let no = |s: &str| Some(s.to_string()); let text = str_(s, "text").replace("\r\n", "\n"); let mut combo: Vec<u16> = vec![]; let enter;
    if act == "type" { if text.is_empty() { return no("There was no text to type."); } if text.chars().count() > 4000 { return no("That is too much text for one step."); } if card(&text) { return no("That looks like a card number. The person has to type those themselves."); } enter = text.contains('\n'); }
    else { for k in str_(s, "keys").split('+').map(str::trim).filter(|k| !k.is_empty()) { match vk(k) { Some(v) => combo.push(v), None => return Some(format!("The key “{k}” can't be used here.")) } } if combo.is_empty() || combo.len() > 4 { return no("Give the keys as something like ctrl+s."); } let has = |v: u16| combo.contains(&v); if has(0x12) && (has(9) || has(27)) || has(0x11) && has(27) || has(0x11) && has(0x12) && has(46) { return no("Those keys belong to Windows. Use mcp__harbor__open to change app."); } enter = has(13); }
    // the bar has the keyboard after you press a button on it; give it back to the app being worked on
    let t = TARGET.load(SeqCst); let mut f = front(); if (f == 0 || of(f).mine) && t != 0 && unsafe { IsWindow(Some(h(t))).as_bool() } { ask::ui(move |_| sys::take_keyboard(h(t))); nap(120); f = front(); }
    if let Some(n) = may(f, run, 0) { return Some(n); } let app = of(f); if in_password() { return no("That is a password box. The person has to fill it in themselves."); }
    let sends = enter && (CHAT.contains(&app.file.as_str()) || combo.contains(&0x11)); let deletes = combo.contains(&46) && app.file == "explorer"; let closes = combo.contains(&0x12) && combo.contains(&0x73); let n = &app.name;
    if (!risk.is_empty() || sends || deletes || closes) && let Some(x) = sure(run, if !risk.is_empty() { format!("Claude is about to do this in {n}: {risk}") } else if sends { format!("Claude is about to press Enter in {n}, which may send what's written.") } else if deletes { "Claude is about to delete what's selected in File Explorer.".into() } else { format!("Claude is about to close {n}.") }) { return Some(x); }
    if front() != f { ask::ui(move |_| sys::take_keyboard(h(f))); nap(120); } TARGET.store(f, SeqCst); if run.stopped() { return no(HALTED); } if free(run) { return Some(TOOK.into()); } if front() != f { return no("Another window took the keyboard, so nothing was typed."); }
    if act == "key" { for k in &combo { key(*k, false); } nap(20); for k in combo.iter().rev() { key(*k, true); } return None; }
    for (i, c) in text.chars().enumerate() {
        if i % 6 == 0 { nap(12); if run.stopped() { return no(HALTED); } if free(run) { return Some(format!("{TOOK} Only the first {i} characters were typed.")); } if front() != f { return Some(format!("Another window took the keyboard after {i} characters.")); } }
        match c { '\n' => { key(13, false); key(13, true); } '\t' => { key(9, false); key(9, true); } c => for u in c.encode_utf16(&mut [0; 2]) { letter(*u); } }
    } None
}

// ---- opening an app ----

pub fn open(name: &str, run: &Run) -> (String, isize) {
    let _one = BUSY.lock().unwrap_or_else(|e| e.into_inner()); let name = name.trim().to_string(); if name.is_empty() { return ("Which app?".into(), 0); } if never_by_name(&name) { return (format!("{name} is off limits to you."), 0); } let low = name.to_lowercase();
    let open: Vec<(sys::Win, Of)> = sys::Tracker::default().scan().into_iter().map(|w| { let o = of(w.h); (w, o) }).filter(|x| !x.1.mine && !x.1.exe.is_empty()).collect(); let q = name.clone(); let hit = ask::ui(move |c| launch::named(c, &q)).flatten();
    let already = open.iter().find(|x| x.1.name.to_lowercase().contains(&low) || x.1.file == low).or_else(|| if hit.is_none() { open.iter().find(|x| x.0.title.to_lowercase().contains(&low)) } else { None }).map(|x| x.0.h);
    if let Some(v) = already { if let Err(e) = begin() { return (e, 0); } if free(run) { return (TOOK.into(), 0); } if let Some(no) = may(v, run, 0) { return (no, 0); } if run.stopped() { return (HALTED.into(), 0); } ask::ui(move |_| sys::activate(v)); TARGET.store(v, SeqCst); nap(450); return (format!("{} was already open and is now in front.", of(v).name), v); }
    let Some(app) = hit else { return ("No app with that name is open or installed.".into(), 0) }; if never_by_name(&app.name) { return (format!("{} is off limits to you.", app.name), 0); } if let Err(e) = begin() { return (e, 0); } if free(run) { return (TOOK.into(), 0); }
    if !ask::allow(run, format!("Let Claude open and use {}? While it works, pictures of your screen go to Anthropic. This lasts until you start a new question.", app.name), "Allow") { return (format!("The person didn't allow you to open {}.", app.name), 0); } if run.stopped() { return (HALTED.into(), 0); }
    ask::doing(format!("Opening {}", app.name)); let d = app.run.clone(); ask::ui(move |c| launch::run(c, d)); let words: Vec<String> = plain(&app.name).split_whitespace().filter(|w| w.len() >= 3).map(String::from).collect();
    for _ in 0..50 { nap(150); if run.stopped() { return (HALTED.into(), 0); } let f = front(); if f == 0 { continue; } let a = of(f); if a.mine || a.exe.is_empty() || NEVER.contains(&a.file.as_str()) { continue; } let about = format!("{} {} {}", sys::title(h(f)), a.name, a.file).to_lowercase(); if words.iter().any(|w| about.contains(w)) { ALLOWED.lock().unwrap().get_or_insert_default().insert(a.exe.to_lowercase()); TARGET.store(f, SeqCst); nap(500); return (format!("{} is open and in front.", app.name), f); } }
    (format!("Windows was asked to open {}, but it hasn't come to the front. It may still be starting.", app.name), 0)
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn cards() { for t in ["4242 4242 4242 4242", "pay 4111-1111-1111-1111 now", "378282246310005"] { assert!(card(t), "{t}"); } for t in ["4242 4242 4242 4241", "call 555 0100", "1234567890", "order 12345678901234567890123"] { assert!(!card(t), "{t}"); } }
    #[test] fn words() { for t in ["Send", "Don't save", "Don’t save", "Check out", "Place your order", "Clear history", "Pay $5.00", "Sign out"] { assert!(risky(t), "{t}"); } for t in ["Sender", "Dark", "Postcard", "Save", "Display", "+"] { assert!(!risky(t), "{t}"); } }
    #[test] fn names() { for t in ["Windows Terminal", "KeePassXC", "Registry Editor", "Claude", "Task Manager", "Ubuntu 22.04"] { assert!(never_by_name(t), "{t}"); } assert!(!never_by_name("Paint")); }
    #[test] fn keynames() { assert_eq!(vk("F5"), Some(0x74)); assert_eq!(vk("a"), Some(65)); assert_eq!(vk("win"), None); assert_eq!(vk("f13"), None); }
}
