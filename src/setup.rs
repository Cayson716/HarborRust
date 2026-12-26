//! The installer and its opposite. The setup file is Harbor itself under another name: it copies itself into place, for this Windows account only.
use crate::{Core, View, core::on_main, data_dir, gfx::*, sys::{self, log}, ui::*, update::{self, VERSION}};
use std::{fs, os::windows::process::CommandExt, path::{Path, PathBuf}, process::Command, time::{Duration, Instant}};
use windows::{Win32::{Foundation::*, System::{Com::*, Registry::*, Threading::*}, UI::{Shell::*, WindowsAndMessaging::*}}, core::*};

#[derive(Clone, Copy, PartialEq, Debug, Default)] pub enum Kind { #[default] Install, Remove }
#[derive(Clone, PartialEq, Debug, Default)] enum Step { #[default] Ask, Work, Opening, Done, Failed(String) }
#[derive(Default)] pub struct Setup { pub on: bool, pub kind: Kind, step: Step, login: bool, keep: bool, had: Option<String>, brings: bool, pub lit: bool, at: Option<(f32, f32)> }
pub const W: f32 = 760.; pub const H: f32 = 468.; pub const M: f32 = 44.;
const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Harbor"); const KEY_S: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Harbor";

// ---- where things are ----

fn home() -> PathBuf { PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Programs").join("Harbor") }
fn exe(d: &Path) -> PathBuf { d.join("HarborRust.exe") }
fn link() -> PathBuf { PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Microsoft\\Windows\\Start Menu\\Programs\\Harbor.lnk") }
fn installed() -> Option<(PathBuf, String)> { let d = PathBuf::from(sys::reg_str(KEY_S, "InstallLocation")?); exe(&d).exists().then(|| (d, sys::reg_str(KEY_S, "DisplayVersion").unwrap_or_default())) }
/// The Rust Harbor that is running now, wherever it runs from.
fn running() -> Option<PathBuf> { unsafe { let h = FindWindowW(w!("HarborRust"), w!("Harbor bar")).ok()?; let mut id = 0; GetWindowThreadProcessId(h, Some(&mut id)); let e = sys::exe_of(id); (!e.is_empty()).then(|| e.into()) } }
fn same(a: &Path, b: &Path) -> bool { a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()) }
/// Asks a running Harbor to quit, and waits until it has and Windows has its taskbar back.
fn quit(e: &Path) -> bool {
    unsafe { if let Ok(s) = OpenEventW(EVENT_MODIFY_STATE, false, w!("HarborRustQuit")) { let _ = SetEvent(s); let _ = CloseHandle(s); } }
    let t = Instant::now(); while running().is_some() { if t.elapsed().as_secs() > 20 { return false; } std::thread::sleep(Duration::from_millis(100)); } !e.exists() || update::free(e, 20)
}

// ---- starting ----

/// Setup and removal both run from a temporary folder of their own, which also holds their shader cache and log.
fn temp() -> PathBuf { std::env::temp_dir().join(format!("HarborSetup-{}", std::process::id())) }

/// Returns true when this start was about installing or removing, so there is no desktop to run.
pub fn begin(a: &[String]) -> bool {
    let has = |s: &str| a.iter().any(|x| x == s); let quiet = has("--quiet"); let me = std::env::current_exe().unwrap_or_default();
    if has("--uninstall") {
        // a program cannot delete itself, so a copy outside the folder does the work once this one has ended
        let t = temp(); let to = exe(&t); let ok = fs::create_dir_all(&t).and_then(|_| fs::read(&me)).and_then(|b| fs::write(&to, b)).and_then(|_| { let mut c = Command::new(&to); c.arg("--remove").current_dir(&t); if quiet { c.arg("--quiet"); } c.spawn() });
        match ok { Ok(_) => {} Err(e) => tell(&format!("Harbor couldn't be removed: {e}")) } return true;
    }
    let remove = has("--remove"); if !remove && !has("--setup") && !me.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup")) { return false; }
    let t = if remove { me.parent().map(Path::to_path_buf).unwrap_or_default() } else { temp() }; crate::set::use_dir(&t.join("work").to_string_lossy()); let _ = data_dir(); if let Some((d, _)) = installed() { copy_all(&d.join("data\\shaders"), &data_dir().join("shaders")); }
    let r = if quiet { if remove { take_away(true) } else { put(has("--login")) } } else { crate::core::run_setup(if remove { Kind::Remove } else { Kind::Install }).map_err(|e| { let s = format!("Harbor's setup window couldn't open: {e}"); tell(&s); s }) };
    if remove && t.file_name().is_some_and(|n| n.to_string_lossy().starts_with("HarborSetup-")) { let _ = Command::new("cmd").raw_arg(format!("/d /c ping -n 3 127.0.0.1 >nul & rd /s /q \"{}\"", t.display())).current_dir(std::env::temp_dir()).creation_flags(0x08000000).spawn(); } else if !remove { let _ = fs::remove_dir_all(&t); }
    std::process::exit(r.is_err() as i32)
}
fn tell(s: &str) { unsafe { MessageBoxW(None, &HSTRING::from(s), w!("Harbor"), MB_OK | MB_ICONERROR); } }

pub fn new(kind: Kind) -> Setup {
    let had = installed(); let there = had.as_ref().map_or_else(home, |x| x.0.clone()); let e = exe(&there); let login = sys::autostart_of(&e).0;
    Setup { on: true, kind, login, keep: true, brings: !there.join("data\\harbor.json").exists() && running().is_some(), had: had.map(|x| x.1), ..Default::default() }
}

// ---- the work ----

fn set(name: PCWSTR, v: &str) -> Result<()> { let b: Vec<u16> = v.encode_utf16().chain([0]).collect(); unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, KEY, name, REG_SZ.0, Some(b.as_ptr() as _), b.len() as u32 * 2).ok() } }
fn num(name: PCWSTR, v: u32) -> Result<()> { unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, KEY, name, REG_DWORD.0, Some(&v as *const _ as _), 4).ok() } }
/// Keeps the version Windows lists right after Harbor has updated itself.
pub fn note_version() { if let (Some((d, v)), Ok(me)) = (installed(), std::env::current_exe()) && same(&exe(&d), &me) && v != VERSION { let _ = set(w!("DisplayVersion"), VERSION); } }

fn copy_all(from: &Path, to: &Path) { let _ = fs::create_dir_all(to); if let Ok(l) = fs::read_dir(from) { for f in l.flatten().filter(|f| f.path().is_file()) { if let Ok(b) = fs::read(f.path()) { let _ = fs::write(to.join(f.file_name()), b); } } } }
fn put(login: bool) -> std::result::Result<(), String> {
    let d = installed().map_or_else(home, |x| x.0); let e = exe(&d); let me = std::env::current_exe().map_err(|x| x.to_string())?; let bytes = fs::read(&me).map_err(|x| x.to_string())?; let no = |x: std::io::Error| { log(format!("install: {x}")); format!("Harbor couldn't write to its folder. {x}") };
    let was = running(); if was.as_ref().is_some_and(|r| same(r, &e)) && !quit(&e) { return Err("Harbor is still running. Quit it from the anchor menu and try again.".into()); }
    fs::create_dir_all(&d).map_err(no)?;
    // first time here: bring the settings of the copy you are using
    let data = d.join("data"); if !data.join("harbor.json").exists() && let Some(r) = &was && let Some(old) = r.parent().map(|p| p.join("data")) && old.join("harbor.json").exists() { let _ = fs::create_dir_all(&data); for f in ["harbor.json", "notes.txt"] { if let Ok(b) = fs::read(old.join(f)) { let _ = fs::write(data.join(f), b); } } copy_all(&old.join("pins"), &data.join("pins")); }
    copy_all(&data_dir().join("shaders"), &data.join("shaders"));
    // written next to the old one and then swapped, so a full disk cannot leave half a program. A plain write also leaves behind the "from the internet" mark on the setup file.
    let n = d.join("HarborRust.new"); fs::write(&n, &bytes).map_err(no)?; if e.exists() && !update::free(&e, 10) { let _ = fs::remove_file(&n); return Err("Harbor is still running. Quit it from the anchor menu and try again.".into()); } fs::rename(&n, &e).map_err(no)?; let _ = fs::write(d.join("LICENSE.txt"), include_str!("../LICENSE"));
    let win = |x: Error| { log(format!("install: {x}")); format!("Windows wouldn't finish the installation. {x}") }; shortcut(&e, &link()).map_err(win)?;
    let q = format!("\"{}\"", e.display()); (|| { set(w!("DisplayName"), "Harbor")?; set(w!("DisplayVersion"), VERSION)?; set(w!("Publisher"), "Harbor")?; set(w!("DisplayIcon"), &q)?; set(w!("InstallLocation"), &d.to_string_lossy())?; set(w!("UninstallString"), &format!("{q} --uninstall"))?; set(w!("QuietUninstallString"), &format!("{q} --uninstall --quiet"))?; num(w!("NoModify"), 1)?; num(w!("NoRepair"), 1)?; num(w!("EstimatedSize"), bytes.len() as u32 / 1024) })().map_err(win)?;
    let on = sys::autostart_of(&e).0; if login != on { sys::set_autostart_of(&e, login); } Ok(())
}
fn shortcut(to: &Path, at: &Path) -> Result<()> { sys::com(); unsafe { let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?; l.SetPath(&HSTRING::from(to))?; l.SetWorkingDirectory(&HSTRING::from(to.parent().unwrap_or(to)))?; l.SetDescription(w!("Your desktop, with its own dock and top bar"))?; l.cast::<IPersistFile>()?.Save(&HSTRING::from(at), true) } }

/// Removes only what Harbor put there; anything else in the folder stays.
fn take_away(keep: bool) -> std::result::Result<(), String> {
    let Some((d, _)) = installed() else { return Err("Harbor isn't installed for this account.".into()) }; let e = exe(&d);
    if running().is_some_and(|r| same(&r, &e)) && !quit(&e) || !update::free(&e, 20) { return Err("Harbor is still running. Quit it from the anchor menu and try again.".into()); }
    if let Err(x) = fs::remove_file(&e) { log(format!("remove: {x}")); return Err(format!("Harbor's program couldn't be deleted. {x}")); }
    for f in ["HarborRust.old.exe", "HarborRust.new", "LICENSE.txt", "write.test"] { let _ = fs::remove_file(d.join(f)); }
    let data = d.join("data"); for f in ["updates", "shaders"] { let _ = fs::remove_dir_all(data.join(f)); } if !keep { let _ = fs::remove_dir_all(&data); } let _ = fs::remove_dir(&d);     // only goes if it is empty
    if same(Path::new(&sys::shortcut(&link().to_string_lossy()).0), &e) { let _ = fs::remove_file(link()); } if sys::autostart_named(&e) { sys::set_autostart_of(&e, false); }
    let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, KEY) }; if r.is_err() { log(format!("remove: {r:?}")); } Ok(())
}
fn open() { std::thread::spawn(|| { if let Some((d, _)) = installed() { let e = exe(&d); if !running().is_some_and(|r| same(&r, &e)) { quit(&e); let _ = Command::new(&e).current_dir(&d).spawn(); } } on_main(|c| c.close(View::Setup)); }); }

// ---- the window ----

fn go(u: &mut Ui) {
    let (k, login, keep) = (u.app.setup.kind, u.app.setup.login, u.app.setup.keep); u.app.setup.step = Step::Work; u.busy = true; std::thread::spawn(move || { sys::com(); let t = Instant::now(); let r = if k == Kind::Install { put(login) } else { take_away(keep) };
        std::thread::sleep(Duration::from_millis(700).saturating_sub(t.elapsed())); on_main(move |c: &mut Core| { c.s.setup.step = match r { Ok(()) => Step::Done, Err(e) => Step::Failed(e) }; c.touch(View::Setup); }); });
}
pub fn draw(u: &mut Ui) {
    let r = rect(M, M, W, H); let ink = u.ink; let (k, step) = (u.app.setup.kind, u.app.setup.step.clone()); let add = k == Kind::Install; let had = u.app.setup.had.clone(); let busy = matches!(step, Step::Work | Step::Opening);
    let bg = u.hit("setup-bg", r, "Harbor setup"); if bg.pressed { let c = u.app.cursor; u.app.setup.at = Some((c.0 - u.org.0, c.1 - u.org.1)); } if let Some(g) = u.app.setup.at { if bg.held { let c = u.app.cursor; let at = rect(c.0 - g.0, c.1 - g.1, W + 2. * M, H + 2. * M); if (at.x - u.org.0).abs() + (at.y - u.org.1).abs() > 0.5 { u.app.later(move |c| c.move_to(View::Setup, at)); } u.busy = true; } else { u.app.setup.at = None; } }
    let a = (u.open * 1.5).clamp(0., 1.); let up = (1. - u.open) * 18.; let r = r.shift(0., up); u.alpha = a;
    u.glass(r, 26., true, |p| { p.blur = 0.; p.tint[3] = 0.; p.grain = 0.; p.bend *= 0.6; }); let card = rect(r.x + 18., r.y + 18., 384., r.h - 36.); u.glass(card, 18., true, |p| { p.tint[3] = 0.66; p.shadow *= 0.5; p.lens = 0.; });
    // the scene takes a few seconds to prepare the first time: a plain night sky until then
    let lit = u.app.setup.lit; let dark = 1. - u.go("lit", lit as u8 as f32, 14., 7.6).clamp(0., 1.); if dark > 0.004 { let c = |a: Color| fade(a, dark); u.blend(r, 26., c([0.035, 0.065, 0.15, 1.]), c([0.10, 0.12, 0.24, 1.]), 90.); u.line_box(r, 26., fade(ink.edge, dark), 1.); u.fill(card, 18., fade([0.06, 0.08, 0.13, 1.], dark)); u.line_box(card, 18., fade(ink.edge, dark), 1.); }
    let (x, w) = (card.x + 26., card.w - 52.); let mut y = card.y + 28.; let page = u.go_from(("page", format!("{step:?}")), 0., 1., 300., 28.).clamp(0., 1.); if u.th.stuff.shadow > 0. { u.glow(x + 16., y + 16., 44., 44., fade(ink.accent, 0.35)); } u.shape(crate::dock::ANCHOR, x + 1., y, 2.1, ink.accent, 1.7);
    let title = match (&step, add) { (Step::Ask, true) => if had.is_some() { "Update Harbor" } else { "Install Harbor" }, (Step::Work, true) => "Installing", (Step::Done, true) => "Harbor is ready", (Step::Ask, false) => "Remove Harbor?", (Step::Work, false) => "Removing", (Step::Opening, _) => "Opening", (Step::Done, false) => "Harbor is gone", (Step::Failed(_), true) => "Not installed", (Step::Failed(_), false) => "Not removed" };
    y += 48.; let foot = card.bottom() - 26. - 40.; let mut press = 0;
    u.with_move(0., (1. - page) * 14., 1., card.mid(), page, |u| {
        u.text(title, rect(x, y, w, 36.), 2, 25., ink.ink, LEFT); y += 44.; let say = |u: &Ui, s: &str, y: &mut f32| { let h = u.block(s, 0, 13.5, w, true).1; u.words(s, rect(x, *y, w, h + 4.), 0, 13.5, ink.dim, LEFT); *y += h + 14.; };
        match (&step, add) {
            (Step::Ask, true) => {
                say(u, &match &had { Some(v) if v == VERSION => format!("Version {VERSION} is already here. This puts a fresh copy in place."), Some(v) => format!("This replaces version {v} with {VERSION}."), None => format!("A desktop of its own, with a dock, a top bar and a living wallpaper. Version {VERSION}.") }, &mut y);
                say(u, "While it runs, Harbor covers your taskbar and desktop icons. Quit it and they come back.", &mut y);
                if had.is_some() { say(u, "Your settings and notes stay.", &mut y); } else if u.app.setup.brings { say(u, "Settings from the Harbor you're using now come along.", &mut y); }
                let q = foot - 54.; u.text("Start with Windows", rect(x, q, w - 60., 26.), 0, 14.5, ink.ink, LEFT); let on = u.app.setup.login; if u.switch("login", x + w - 46., q, on, "Start with Windows") { u.app.setup.login = !on; }
            }
            (Step::Ask, false) => { say(u, "This takes the program, its Start menu entry and its startup setting off this PC.", &mut y); let q = foot - 70.; let on = u.app.setup.keep; u.text("Keep my settings and notes", rect(x, q, w - 60., 26.), 0, 14.5, ink.ink, LEFT); if u.switch("keep", x + w - 46., q, on, "Keep my settings and notes") { u.app.setup.keep = !on; } u.text(if on { "They'll be there if you install again." } else { "They'll be deleted for good." }, rect(x, q + 27., w - 60., 20.), 0, 12.5, ink.dim, LEFT); }
            (Step::Work | Step::Opening, _) => { say(u, if step == Step::Opening { "Harbor is taking over from here." } else if add { "This takes a few seconds." } else { "Harbor is closing and giving Windows its taskbar back." }, &mut y); let q = rect(x, foot + 14., w, 5.); u.fill(q, 2.5, u.wash(0.14)); let t = (u.t * 0.9).fract(); let (a, b) = ((t * 1.4 - 0.4).max(0.), (t * 1.4).min(1.)); u.fill(rect(q.x + a * q.w, q.y, (b - a) * q.w, q.h), 2.5, ink.accent); u.busy = true; }
            (Step::Done, true) => { say(u, "Find it any time by searching for Harbor in the Start menu.", &mut y); say(u, "To take it off again, use Installed apps in Windows Settings.", &mut y); }
            (Step::Done, false) => say(u, if u.app.setup.keep { "Your settings and notes are still on this PC." } else { "Your settings and notes went with it." }, &mut y),
            (Step::Failed(e), _) => say(u, e, &mut y),
        }
        let (main, side) = match (&step, add) { (Step::Ask, true) => (if had.is_some() { "Update" } else { "Install" }, "Cancel"), (Step::Ask, false) => ("Remove", "Cancel"), (Step::Work | Step::Opening, _) => ("", ""), (Step::Done, true) => ("Open Harbor", "Not now"), (Step::Done, false) => ("Close", ""), (Step::Failed(_), _) => ("Try again", "Close") };
        if !main.is_empty() && u.strong(("main", main), rect(x, foot, if side.is_empty() { w } else { w - 122. }, 40.), main) { press = 1; } if !side.is_empty() && u.pill(("side", side), rect(x + w - 110., foot, 110., 40.), side) { press = 2; }
    });
    if !busy && u.glyph("shut", rect(r.right() - 46., r.y + 12., 34., 34.), "\u{E711}", 12., "Close setup", false) { press = 2; }
    for e in u.st.events.clone() { if !busy && !u.st.fresh { match e { Ev::Key(27) => press = 2, Ev::Key(13) => press = 1, _ => {} } } }
    match (press, &step) { (2, _) | (1, Step::Done) if press == 2 || !add => u.app.later(|c| c.close(View::Setup)), (1, Step::Done) => { u.app.setup.step = Step::Opening; u.busy = true; open(); } (1, _) if !busy => go(u), _ => {} } u.alpha = 1.;
}
