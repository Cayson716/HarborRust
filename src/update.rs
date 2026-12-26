//! New versions come from this project's GitHub releases. Harbor looks, you decide; nothing installs by itself.
//! The download is checked against the fingerprint GitHub lists for it, and the old version comes back if the new one does not start.
use crate::{View, core::on_main, data_dir, sys::log};
use std::{fs, path::{Path, PathBuf}, process::{Child, Command}, sync::Mutex, time::{Duration, Instant}};
use windows::Win32::Security::Cryptography::*;

#[derive(Clone, Copy, PartialEq, Debug)] pub enum Stage { Idle, Looking, Ready, Fetching, Failed }
#[derive(Clone)] pub struct State { pub stage: Stage, pub next: String, pub note: String, url: String, hash: String }
static NOW: Mutex<State> = Mutex::new(State { stage: Stage::Idle, next: String::new(), note: String::new(), url: String::new(), hash: String::new() });

pub const PACKAGE: &str = "HarborRust-win-x64.exe";
pub const VERSION: &str = match option_env!("HARBOR_VERSION") { Some(v) => v, None => env!("CARGO_PKG_VERSION") };
/// "owner/name", filled in when a release is built. Empty in a copy you built yourself, which then never looks.
pub const REPO: &str = match option_env!("HARBOR_REPO") { Some(v) => v, None => "" };

type Ver = (u32, u32, u32);
fn ver(s: &str) -> Option<Ver> { let s = s.trim().trim_start_matches(['v', 'V']); let p: Vec<u32> = s.split(['-', '+']).next()?.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?; if let [a, b, c] = p[..] { Some((a, b, c)) } else { None } }
/// http address on this very PC, as (port, path)
fn here(u: &str) -> Option<(u16, String)> { let r = u.strip_prefix("http://")?; let (h, p) = r.split_once('/').unwrap_or((r, "")); let (n, port) = h.split_once(':')?; (n == "127.0.0.1").then_some(())?; Some((port.parse().ok()?, format!("/{p}"))) }
/// Only for trying updates out on one PC: a stand-in for GitHub, accepted from this computer alone.
fn fake() -> Option<String> { std::env::var("HARBOR_FEED").ok().filter(|u| here(u).is_some()) }
pub fn can() -> bool { !REPO.is_empty() || fake().is_some() }
pub fn now() -> State { NOW.lock().unwrap().clone() }
fn say(stage: Stage, note: impl Into<String>) { { let mut s = NOW.lock().unwrap(); s.stage = stage; s.note = note.into(); } on_main(|c| { c.touch(View::Bar); c.touch(View::Options); }); }
fn root() -> PathBuf { data_dir().join("updates") }
fn old(exe: &Path) -> PathBuf { exe.with_extension("old.exe") }

fn fetch(url: &str, max: usize, on: &mut dyn FnMut(&[u8], u64) -> windows::core::Result<()>) -> windows::core::Result<()> {
    if let Some((port, path)) = here(url) && fake().is_some() { return crate::widgets::fetch("127.0.0.1", port, false, &path, max, on); }
    let (h, p) = url.strip_prefix("https://").and_then(|r| r.split_once('/')).ok_or_else(windows::core::Error::empty)?; crate::widgets::fetch(h, 443, true, &format!("/{p}"), max, on)
}

pub fn start() {
    std::thread::spawn(|| {
        crate::setup::note_version();
        // said from the drawing thread, so it is only true once Harbor is really up
        std::thread::sleep(Duration::from_millis(1500)); on_main(|_| if root().exists() { let _ = fs::write(root().join("started.txt"), VERSION); });
        std::thread::sleep(Duration::from_secs(if fake().is_some() { 2 } else { 30 })); let t = Instant::now(); let mut tidied = false;
        loop {
            if can() { on_main(|c| if c.s.set.check_updates && matches!(now().stage, Stage::Idle | Stage::Failed) { look(false); }); }
            if !tidied { tidied = true; std::thread::sleep(Duration::from_secs(40).saturating_sub(t.elapsed())); if now().stage != Stage::Fetching { let _ = fs::remove_dir_all(root().join("new")); if let Ok(e) = std::env::current_exe() { let _ = fs::remove_file(old(&e)); } } }
            if !can() { return; } std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

/// asked: you pressed the button, so say what went wrong too.
pub fn look(asked: bool) {
    if !can() || matches!(now().stage, Stage::Looking | Stage::Fetching) { return; } say(Stage::Looking, "Looking for a new version");
    std::thread::spawn(move || {
        let mut b = vec![]; let url = fake().unwrap_or_else(|| format!("https://api.github.com/repos/{REPO}/releases/latest"));
        if let Err(e) = fetch(&url, 4_000_000, &mut |p, _| { b.extend_from_slice(p); Ok(()) }) {
            if e.message().contains("HTTP 404") { return say(Stage::Idle, "No releases yet"); } log(format!("update check: {e}"));
            return if asked { say(Stage::Failed, "Couldn't reach GitHub. Check your connection and try again.") } else { say(Stage::Idle, "") };
        }
        let bad = fs::read_to_string(root().join("failed.txt")).unwrap_or_default();
        let (stage, note, found) = read(&b, REPO, VERSION, if asked { "" } else { &bad }, fake().is_some());
        if let Some((n, u, h)) = found { let mut s = NOW.lock().unwrap(); s.next = n; s.url = u; s.hash = h; } say(stage, note);
    });
}
/// What GitHub's answer means for this copy.
fn read(b: &[u8], repo: &str, mine: &str, bad: &str, local: bool) -> (Stage, String, Option<(String, String, String)>) {
    let j: serde_json::Value = serde_json::from_slice(b).unwrap_or_default(); let (Some(got), Some(me)) = (ver(j["tag_name"].as_str().unwrap_or("")), ver(mine)) else { return (Stage::Failed, "GitHub's answer didn't make sense. Try again later.".into(), None) };
    if got <= me { return (Stage::Idle, "You have the newest version".into(), None); } let next = format!("{}.{}.{}", got.0, got.1, got.2);
    if bad.trim() == next { return (Stage::Idle, format!("Harbor {next} didn't work here, so it's skipped. Check now to try it again."), None); }
    let Some(a) = j["assets"].as_array().and_then(|l| l.iter().find(|a| a["name"] == PACKAGE)) else { return (Stage::Idle, "The new version isn't ready to download yet".into(), None) };
    let (url, hash) = (a["browser_download_url"].as_str().unwrap_or("").to_string(), a["digest"].as_str().unwrap_or("").to_lowercase());
    let safe = if local { here(&url).is_some() } else { !repo.is_empty() && url.to_lowercase().starts_with(&format!("https://github.com/{repo}/releases/download/").to_lowercase()) };
    if !safe || hash.strip_prefix("sha256:").is_none_or(|h| h.len() != 64) { return (Stage::Failed, "The new version can't be checked, so Harbor won't install it".into(), None); }
    (Stage::Ready, format!("Harbor {next} is ready to install"), Some((next, url, hash)))
}
fn sha256(b: &[u8]) -> Option<String> { let mut o = [0u8; 32]; unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut o) }.is_ok().then(|| o.iter().map(|x| format!("{x:02x}")).collect()) }

enum No { Folder, Refused(String), Broken(String) }
pub fn install() {
    if now().stage != Stage::Ready { return; } say(Stage::Fetching, "Downloading");
    std::thread::spawn(|| match get_ready() {
        Ok(()) => on_main(|c| c.quit = true),
        Err(No::Folder) => say(Stage::Failed, "Harbor isn't allowed to change its own folder. Move it somewhere like Documents and try again."),
        Err(No::Refused(e)) => { log(format!("update refused: {e}")); let _ = fs::write(root().join("failed.txt"), now().next); say(Stage::Failed, "The new version didn't pass its checks, so nothing was installed."); }
        Err(No::Broken(e)) => { log(format!("update: {e}")); say(Stage::Failed, "The download didn't finish. Nothing was changed."); }
    });
}
fn get_ready() -> Result<(), No> {
    let broken = |e: std::io::Error| No::Broken(e.to_string()); let s = now(); let exe = std::env::current_exe().map_err(broken)?;
    let probe = exe.with_file_name("write.test"); fs::write(&probe, "").map_err(|_| No::Folder)?; let _ = fs::remove_file(&probe);      // find out now, not halfway
    let (r, dir) = (root(), root().join("new")); let _ = fs::remove_dir_all(&dir); fs::create_dir_all(&dir).map_err(broken)?;
    let mut b: Vec<u8> = vec![]; let mut shown = 0; let mut total = 0;
    fetch(&s.url, 100_000_000, &mut |p, all| { b.extend_from_slice(p); total = all; if all > 0 { let n = b.len() as u64 * 100 / all; if n != shown { shown = n; say(Stage::Fetching, format!("Downloading, {n}%")); } } Ok(()) }).map_err(|e| No::Broken(e.to_string()))?;
    if total > 0 && (b.len() as u64) < total { return Err(No::Broken("the connection ended early".into())); }
    say(Stage::Fetching, "Checking the download"); if sha256(&b).map(|h| format!("sha256:{h}")) != Some(s.hash) { return Err(No::Refused("fingerprint does not match".into())); }
    let new = dir.join("HarborRust.exe"); fs::write(&new, &b).map_err(broken)?; let hello = r.join("helper.txt"); let _ = fs::remove_file(&hello); let _ = fs::remove_file(r.join("started.txt"));
    let mut helper = Command::new(&new).arg("--apply").arg(&exe).arg(data_dir()).current_dir(&r).spawn().map_err(|e| No::Refused(format!("the new version does not run on this PC: {e}")))?;
    // do not leave until the new version proves it runs, and is the version it says it is
    for _ in 0..100 { if let Ok(v) = fs::read_to_string(&hello) && !v.is_empty() { if ver(&v) == ver(&s.next) { return Ok(()); } let _ = helper.kill(); return Err(No::Refused(format!("the download is version {v}"))); } if helper.try_wait().is_ok_and(|x| x.is_some()) { break; } std::thread::sleep(Duration::from_millis(200)); }
    let _ = helper.kill(); Err(No::Refused("the new version does not run on this PC".into()))
}

// ---- the swap, done by the new version from its temporary folder ----

/// Windows lets nobody write to a program while any copy of it runs, so this also waits for the helper that puts the taskbar back.
pub fn free(exe: &Path, seconds: u64) -> bool { let t = Instant::now(); loop { if fs::OpenOptions::new().write(true).open(exe).is_ok() { return true; } if t.elapsed().as_secs() >= seconds { return false; } std::thread::sleep(Duration::from_millis(200)); } }
fn run(exe: &Path) -> std::io::Result<Child> { Command::new(exe).current_dir(exe.parent().unwrap_or(exe)).spawn() }

pub fn apply(exe: &Path) {
    let (r, Ok(me)) = (root(), std::env::current_exe()) else { return }; if !exe.exists() || me.parent().map(Path::to_path_buf) != Some(r.join("new")) { return; }
    if fs::write(r.join("helper.txt"), VERSION).is_err() { return; } if !free(exe, 40) { return log("update stopped: the old Harbor did not close"); }
    let was = old(exe); let _ = fs::remove_file(&was); let back = || { let _ = fs::remove_file(exe); if let Err(e) = fs::rename(&was, exe) { log(format!("update: could not put the old version back: {e}")); } if let Err(e) = run(exe) { log(format!("update: {e}")); } };
    if let Err(e) = fs::rename(exe, &was) { log(format!("update stopped: {e}")); let _ = run(exe); return; } if let Err(e) = fs::copy(&me, exe) { log(format!("update stopped: {e}")); return back(); }
    let mut c = run(exe).map_err(|e| log(format!("update: {e}"))).ok(); let t = Instant::now();
    while let Some(p) = &mut c && t.elapsed().as_secs() < 30 { if r.join("started.txt").exists() { let _ = fs::remove_file(r.join("failed.txt")); return log(format!("updated to {VERSION}")); } if p.try_wait().is_ok_and(|x| x.is_some()) { break; } std::thread::sleep(Duration::from_millis(200)); }
    log(format!("update undone: {VERSION} did not start")); let _ = fs::write(r.join("failed.txt"), VERSION); if let Some(p) = &mut c { let _ = p.kill(); let _ = p.wait(); } free(exe, 15); back();
}

#[cfg(test)] mod tests {
    use super::*;
    fn answer(tag: &str, name: &str, url: &str, hash: &str) -> Vec<u8> { serde_json::json!({ "tag_name": tag, "assets": [{ "name": "Harbor-win-x64.zip" }, { "name": name, "browser_download_url": url, "digest": hash }] }).to_string().into_bytes() }
    #[test] fn only_newer_checked_versions() {
        let h = format!("sha256:{}", "a".repeat(64)); let good = "https://github.com/Me/Harbor/releases/download/v0.2.0/HarborRust-win-x64.exe"; let go = |tag: &str, name: &str, url: &str, hash: &str, bad: &str| read(&answer(tag, name, url, hash), "me/harbor", "0.1.9", bad, false).0;
        assert_eq!(go("v0.1.10", PACKAGE, good, &h, ""), Stage::Ready); assert_eq!(go("v0.1.9", PACKAGE, good, &h, ""), Stage::Idle); assert_eq!(go("v0.1.8", PACKAGE, good, &h, ""), Stage::Idle);
        assert_eq!(go("v0.2.0", "other.exe", good, &h, ""), Stage::Idle); assert_eq!(go("v0.2.0", PACKAGE, good, &h, "0.2.0"), Stage::Idle); assert_eq!(go("v0.2.0", PACKAGE, good, "", ""), Stage::Failed); assert_eq!(go("nonsense", PACKAGE, good, &h, ""), Stage::Failed);
        for u in ["https://github.com/someone/else/releases/download/v0.2.0/x.exe", "https://github.com.evil.example/me/harbor/releases/download/x", "http://github.com/me/harbor/releases/download/x", "http://127.0.0.1:80/x"] { assert_eq!(go("v0.2.0", PACKAGE, u, &h, ""), Stage::Failed); }
    }
    #[test] fn stand_in_is_this_pc_only() { assert!(here("http://127.0.0.1:8000/a").is_some()); for u in ["http://127.0.0.1:80@evil.example/a", "http://127.0.0.1.evil.example:80/a", "https://127.0.0.1:80/a", "http://evil.example:80/a"] { assert!(here(u).is_none(), "{u}"); } }
    #[test] fn fingerprint() { assert_eq!(sha256(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"); }
}
