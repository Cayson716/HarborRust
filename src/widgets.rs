//! Cards on the desktop: clock, what is playing, weather, how busy the PC is, and notes. They sit on the wallpaper and bend it.
use crate::{Core, View, core::on_main, data_dir, gfx::*, media, set::City, sys, ui::*};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use windows::{Win32::{Foundation::*, Networking::WinHttp::*, System::{Performance::*, SystemInformation::*, Threading::GetSystemTimes}}, core::*};

pub const KINDS: [(&str, &str, f32); 5] = [("clock", "Clock", 172.), ("player", "Now playing", 158.), ("weather", "Weather", 192.), ("stats", "PC stats", 190.), ("notes", "Notes", 180.)];
pub const W: f32 = 330.; pub const M: f32 = 40.; static LIVE: AtomicBool = AtomicBool::new(true); static ASK: AtomicU32 = AtomicU32::new(0);
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Sky { Clear, Part, Cloud, Fog, Rain, Snow, Storm }
#[derive(Clone, Debug)] pub struct Report { now: f32, feels: f32, code: i64, night: bool, days: Vec<(String, i64, f32, f32)> }
#[derive(Default)] pub struct Widgets { grab: Option<(u8, f32, f32)>, pub report: Option<Report>, pub note: String, wfor: String, next: f32, got: f32, busy: bool, cpu: Vec<f32>, gpu: Vec<f32>, mem: Vec<f32>, words: [String; 5], notes_in: bool, notes_bad: bool, saved: String, changed: f32 }

pub fn on(s: &crate::set::Settings, i: usize) -> bool { [s.show_clock, s.show_player, s.show_weather, s.show_stats, s.show_notes][i] }
pub fn set(s: &mut crate::set::Settings, i: usize, v: bool) { *[&mut s.show_clock, &mut s.show_player, &mut s.show_weather, &mut s.show_stats, &mut s.show_notes][i] = v; }
/// Down the right side, unless you have moved one.
pub fn place(s: &crate::Shared, i: usize) -> Rect {
    let mut y = s.bar_h() + 22.; let mut x = s.w - W - 24.; for (k, (n, _, h)) in KINDS.iter().enumerate() { if !on(&s.set, k) || s.set.places.contains_key(*n) { continue; } if y + h > s.h - 88. { y = s.bar_h() + 22.; x -= W + 16.; } if k == i { break; } y += h + 16.; }
    if let Some(p) = s.set.places.get(KINDS[i].0) { x = (p[0] as f32).clamp(0., (s.w - W).max(0.)); y = (p[1] as f32).clamp(s.bar_h(), (s.h - KINDS[i].2).max(s.bar_h())); } rect(x - M, y - M, W + 2. * M, KINDS[i].2 + 2. * M)
}
impl Core { pub fn widgets(&mut self) { for i in 0..5u8 { let v = View::Widget(i); if on(&self.s.set, i as usize) { if self.is_open(v) { self.refit(v); } else { self.open(v); } } else if self.is_open(v) { self.close(v); } } } }

pub fn draw(u: &mut Ui, i: u8) {
    let r = rect(M, M, W, KINDS[i as usize].2); let o = u.open; let th = u.th; let q = 24.; let k = 0.9 + 0.1 * o; let g = rect(r.mid().0 - r.w * k / 2., r.mid().1 - r.h * k / 2., r.w * k, r.h * k); u.alpha = (o * 1.4).clamp(0., 1.); u.glass(g, q, true, |_| {}); if th.stuff.tint >= 1. { crate::bar::bevel(u, g, true); } u.alpha = 1.;
    let h = u.hit("card", r, KINDS[i as usize].1); if h.pressed { let c = u.app.cursor; u.app.widgets.grab = Some((i, c.0 - u.org.0, c.1 - u.org.1)); if i == 4 { u.st.focus = 0; } }
    if let Some((n, gx, gy)) = u.app.widgets.grab && n == i { if h.held { let c = u.app.cursor; let at = rect(c.0 - gx, c.1 - gy, W + 2. * M, r.h + 2. * M); if (at.x - u.org.0).abs() + (at.y - u.org.1).abs() > if u.app.widgets.wfor == "\u{1}" { 0. } else { 1.5 } { u.app.later(move |c| c.move_to(View::Widget(i), at)); } u.busy = true; } else { u.app.widgets.grab = None; let at = [(u.org.0 + M) as f64, (u.org.1 + M) as f64]; let was = place(u.app, i as usize); if (was.x - u.org.0).abs() + (was.y - u.org.1).abs() > 4. { let all: Vec<_> = (0..KINDS.len()).filter(|k| on(&u.app.set, *k)).map(|k| (KINDS[k].0, place(u.app, k))).collect(); for (n, p) in all { u.app.set.places.insert(n.into(), [(p.x + M) as f64, (p.y + M) as f64]); } u.app.set.places.insert(KINDS[i as usize].0.into(), at); u.app.set.save(); } } }
    if h.right { u.app.later(move |c| { let at = c.s.cursor; crate::menu::open(c, vec![crate::menu::item(format!("Hide {}", KINDS[i as usize].1.to_lowercase()), move |c| { set(&mut c.s.set, i as usize, false); c.s.set.save(); c.widgets(); }).icon("\u{ED1A}"), crate::menu::item("Reset positions", |c| { c.s.set.places.clear(); c.s.set.save(); c.widgets(); }).icon("\u{E777}"), crate::menu::item("Widget settings", |c| c.options("Desktop")).icon("\u{E713}")], at); }); }
    u.with_move(0., 0., k, r.mid(), (o * 1.4).clamp(0., 1.), |u| match i { 0 => clock(u, r), 1 => media::card(u, r.inset(18., 18.), "w"), 2 => weather(u, r), 3 => stats(u, r), _ => notes(u, r) });
}

fn clock(u: &mut Ui, r: Rect) {
    let t = unsafe { GetLocalTime() }; let ink = u.ink; let time = u.app.time.clone(); let (num, half) = match time.split_once(|c: char| c == ' ' || c == '\u{202f}') { Some((a, b)) => (a.to_string(), b.to_string()), None => (time, String::new()) }; let x = r.x + 24.; let y = r.y + 12.;
    // digits roll over one by one
    let mut cx = x - 3.; for (i, ch) in num.chars().enumerate() { let s = ch.to_string(); let w = u.measure(&s, 5, 72.) - 1.; let k = id(("dg", i, ch)); let a = u.go_from((k, u.app.motion), 0., 1., 170., 19.); let q = rect(cx, y, w + 14., 88.); u.with_clip(rect(cx - 2., y, w + 16., 90.), |u| u.with_move(0., (1. - a) * 46., 1., q.mid(), a, |u| u.text(&s, q, 5, 72., ink.ink, LEFT))); cx += w; } if !half.is_empty() { u.text(&half, rect(cx + 8., y + 48., 60., 24.), 1, 16., ink.dim, LEFT); }
    u.text(&format!("{}, {} {}", crate::panel::DAYS[t.wDayOfWeek as usize], t.wDay, crate::panel::MONTHS[t.wMonth as usize - 1]), rect(x, y + 90., 280., 26.), 1, 16., ink.ink, LEFT);
    // the day so far, with a small sun or moon riding on it
    let f = (t.wHour as f32 * 60. + t.wMinute as f32 + t.wSecond as f32 / 60.) / 1440.; let l = rect(x, y + 130., r.w - 48., 4.); u.fill(l, 2., u.wash(0.15)); u.fill(rect(l.x, l.y, l.w * f, 4.), 2., fade(ink.accent, 0.85)); let day = t.wHour >= 6 && t.wHour < 20; let p = (l.x + l.w * f, l.y + 2.); u.glow(p.0, p.1, 26., 26., fade(ink.accent, 0.6)); u.disc(p.0, p.1, 6., mix(ink.accent, [1.; 4], 0.75)); if !day { u.disc(p.0 + 2.6, p.1 - 1.6, 4.6, mix(ink.glass, ink.accent, 0.4)); } for h in [6., 12., 18.] { u.disc(l.x + l.w * h / 24., l.y + 11., 1.2, ink.dim); }
}

// ---- weather ----

fn read(code: i64) -> (Sky, &'static str) { match code { 0 => (Sky::Clear, "Clear"), 1 => (Sky::Clear, "Mostly clear"), 2 => (Sky::Part, "Partly cloudy"), 45 | 48 => (Sky::Fog, "Fog"), 51..=55 => (Sky::Rain, "Drizzle"), 56 | 57 | 66 | 67 => (Sky::Rain, "Freezing rain"), 61 => (Sky::Rain, "Light rain"), 63 => (Sky::Rain, "Rain"), 65 => (Sky::Rain, "Heavy rain"), 80..=82 => (Sky::Rain, "Showers"), 71 => (Sky::Snow, "Light snow"), 75 => (Sky::Snow, "Heavy snow"), 73 | 77 => (Sky::Snow, "Snow"), 85 | 86 => (Sky::Snow, "Snow showers"), 95.. => (Sky::Storm, "Thunderstorm"), _ => (Sky::Cloud, "Cloudy") } }
fn sky(u: &Ui, k: Sky, night: bool, x: f32, y: f32, s: f32, alive: bool) {
    let z = s / 32.; let ink = u.ink; let t = if alive { u.t } else { 0. }; let a = ink.accent; let at = |px: f32, py: f32| (x + px * z, y + py * z);
    let cloud = |dy: f32, dx: f32| { let c = if ink.light > 0.5 { mix(ink.dim, [1.; 4], 0.25) } else { ink.ink }; let p = |cx: f32, cy: f32, r: f32| { let q = at(cx + dx, cy + dy); u.disc(q.0, q.1, r * z, c); }; p(10., 20., 5.); p(17., 15.8, 7.2); p(23.5, 19.4, 5.6); let b = at(9. + dx, 18. + dy); u.fill(rect(b.0, b.1, 15. * z, 7. * z), 3. * z, c); };
    let sun = |cx: f32, cy: f32, q: f32| { let c = at(cx, cy); u.glow(c.0, c.1, 17. * q * z, 17. * q * z, fade(a, 0.4)); u.disc(c.0, c.1, 6.2 * q * z, a); if night { u.disc(c.0 + 2.8 * q * z, c.1 - 2. * q * z, 5. * q * z, mix(ink.glass, a, 0.12)); } else { for i in 0..8 { let (s, k) = (i as f32 * std::f32::consts::FRAC_PI_4 + t * 0.18).sin_cos(); u.line((c.0 + k * 9.8 * q * z, c.1 + s * 9.8 * q * z), (c.0 + k * 12.8 * q * z, c.1 + s * 12.8 * q * z), a, 2.1 * q * z); } } };
    let drift = (t * 0.6).sin() * 0.7; match k { Sky::Clear => sun(16., 16., 1.), Sky::Part => { sun(21.5, 10.5, 0.74); cloud(3., drift); } Sky::Cloud => cloud(0., drift), Sky::Fog => { cloud(-5., 0.); for (i, w) in [(0, 20.), (1, 14.)] { let p = at(16. - w / 2. + drift * if i == 0 { 1. } else { -1. }, 24. + i as f32 * 4.6); u.fill(rect(p.0, p.1, w * z, 2.1 * z), z, a); } }
        Sky::Rain => { cloud(-5., 0.); for i in 0..3 { let f = (t * 1.5 + i as f32 * 0.37).fract(); let (p, q) = (at(12. + i as f32 * 5.2 - f * 1.6, 22.5 + f * 4.), at(10.8 + i as f32 * 5.2 - f * 1.6, 25.8 + f * 4.)); u.line(p, q, fade(a, if alive { 1. - f * 0.7 } else { 1. }), 2. * z); } } Sky::Snow => { cloud(-5., 0.); for i in 0..4 { let f = (t * 0.45 + i as f32 * 0.29).fract(); let p = at(10. + i as f32 * 4.6 + (t + i as f32).sin() * 0.8, 23. + f * 7.); u.disc(p.0, p.1, 1.4 * z, fade(a, if alive { 1. - f * 0.8 } else { 1. })); } }
        Sky::Storm => { cloud(-5., 0.); let f = (t * 0.7).fract(); u.shape("M17 19 L12 26 L15.5 26 L14 31 L20 23.5 L16.5 23.5 L18.5 19 Z", x, y, z, fade(a, if alive && f < 0.1 { 0.35 } else { 1. }), 0.); } }
}
fn deg(v: f32) -> String { format!("{}°", { let r = v.round(); if r == 0. { 0. } else { r } }) }
fn weather(u: &mut Ui, r: Rect) {
    let ink = u.ink; let Some(w) = u.app.widgets.report.clone() else { let c = u.app.set.city.is_none(); sky(u, Sky::Part, false, r.mid().0 - 24., r.y + 24., 48., false); let s = if c { "Pick your city to see the weather here.".to_string() } else { u.app.widgets.note.clone() }; u.words(&s, rect(r.x + 24., r.y + 84., r.w - 48., 40.), 0, 14., ink.dim, MID); if c && u.pill("city", rect(r.mid().0 - 58., r.y + 128., 116., 36.), "Choose city") { u.app.later(|c| { c.s.opt.finding = true; c.options("Desktop"); }); } return; };
    let (k, words) = read(w.code); let x = r.x + 22.; let y = r.y + 14.; let t = deg(w.now); u.text(&t, rect(x - 2., y, 120., 60.), 5, 50., ink.ink, LEFT); let tw = u.measure(&t, 5, 50.); let sx = x + tw + 12.; let sw = r.right() - 86. - sx; u.text(words, rect(sx, y + 4., sw, 20.), 1, 14.5, ink.ink, LEFT); u.text(&format!("Feels like {}", deg(w.feels)), rect(sx, y + 23., sw, 18.), 0, 12.5, ink.dim, LEFT); let city = u.app.set.city.as_ref().map(|c| c.name.split(',').next().unwrap_or("").to_string()).unwrap_or_default(); u.text(&city, rect(sx, y + 40., sw, 18.), 0, 12.5, ink.dim, LEFT); sky(u, k, w.night, r.right() - 80., y + 1., 58., true); if u.app.motion && u.app.fulls.first() != Some(&true) && k != Sky::Clear { u.slow = true; }
    // each day's low to high, on one shared scale
    let (lo, hi) = w.days.iter().fold((99f32, -99f32), |a, d| (a.0.min(d.3), a.1.max(d.2))); let span = (hi - lo).max(1.); let cw = (r.w - 28.) / 5.; for (i, d) in w.days.iter().take(5).enumerate() { let cx = r.x + 14. + i as f32 * cw; let y = r.y + 82.; let a = u.enter(("wd", i), i as f32 * 0.05); u.text(if i == 0 { "Today" } else { &d.0 }, rect(cx, y, cw, 18.), 0, 12., ink.dim, MID); sky(u, read(d.1).0, false, cx + cw / 2. - 13., y + 18., 26., false); let bh = 26.; let by = y + 50.; u.fill(rect(cx + 7., by, 4., bh), 2., u.wash(0.12)); let t0 = by + bh * (1. - (d.2 - lo) / span); let hh = (bh * (d.2 - d.3) / span).max(4.) * a.clamp(0., 1.1); u.fill(rect(cx + 7., t0, 4., hh), 2., ink.accent); u.text(&deg(d.2), rect(cx + 16., by - 3., cw - 14., 17.), 1, 13., ink.ink, LEFT); u.text(&deg(d.3), rect(cx + 16., by + 13., cw - 14., 16.), 0, 12., ink.dim, LEFT); }
}

pub fn get(host: &str, path: &str) -> Result<Vec<u8>> { let mut out = vec![]; fetch(host, 443, true, path, 2_000_000, &mut |b, _| { out.extend_from_slice(b); Ok(()) })?; Ok(out) }
/// Hands each piece over as it arrives, with the full size if the server gave one. Stops with an error past `max` bytes.
pub fn fetch(host: &str, port: u16, secure: bool, path: &str, max: usize, on: &mut dyn FnMut(&[u8], u64) -> Result<()>) -> Result<()> {
    unsafe {
        struct H(*mut std::ffi::c_void); impl Drop for H { fn drop(&mut self) { unsafe { let _ = WinHttpCloseHandle(self.0); } } } let ok = |p: *mut std::ffi::c_void| if p.is_null() { Err(Error::from_thread()) } else { Ok(H(p)) };
        let s = ok(WinHttpOpen(w!("Harbor"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?; WinHttpSetTimeouts(s.0, 8000, 8000, 10000, 15000)?; let c = ok(WinHttpConnect(s.0, &HSTRING::from(host), port, 0))?; let r = ok(WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from(path), None, None, std::ptr::null(), if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) }))?; WinHttpSendRequest(r.0, None, None, 0, 0, 0)?; WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let num = |what: u32| { let (mut v, mut n) = (0u32, 4u32); WinHttpQueryHeaders(r.0, what | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut v as *mut _ as _), &mut n, std::ptr::null_mut()).map(|_| v) }; let code = num(WINHTTP_QUERY_STATUS_CODE)?; if code != 200 { return Err(Error::new(E_FAIL, format!("HTTP {code}"))); }
        let all = num(WINHTTP_QUERY_CONTENT_LENGTH).unwrap_or(0) as u64; let mut had = 0; let mut b = vec![0u8; 65536]; loop { let mut n = 0; WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?; if n == 0 { return Ok(()); } had += n as usize; if had > max { return Err(Error::new(E_FAIL, "too much data")); } on(&b[..n as usize], all)?; }
    }
}
fn enc(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
/// Forecasts from open-meteo.com. It is asked only once you have picked a city, and is told only where that city is.
fn forecast(c: &City, f: bool) -> Option<Report> {
    let b = get("api.open-meteo.com", &format!("/v1/forecast?latitude={}&longitude={}&current=temperature_2m,apparent_temperature,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days=5&timezone=auto{}", c.lat, c.lon, if f { "&temperature_unit=fahrenheit" } else { "" })).map_err(|e| sys::log(format!("weather: {e}"))).ok()?; let j: serde_json::Value = serde_json::from_slice(&b).ok()?; let (n, d) = (&j["current"], &j["daily"]); let num = |v: &serde_json::Value| v.as_f64().map(|x| x as f32);
    let mut days = vec![]; for i in 0..d["time"].as_array()?.len() { let t = d["time"][i].as_str()?; let p: Vec<i32> = t.split('-').filter_map(|x| x.parse().ok()).collect(); if p.len() != 3 { return None; } let m = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4]; let y = if p[1] < 3 { p[0] - 1 } else { p[0] }; let wd = (y + y / 4 - y / 100 + y / 400 + m[(p[1] - 1).clamp(0, 11) as usize] + p[2]) % 7; days.push((crate::panel::DAYS[wd as usize][..3].to_string(), d["weather_code"][i].as_i64()?, num(&d["temperature_2m_max"][i])?, num(&d["temperature_2m_min"][i])?)); }
    Some(Report { now: num(&n["temperature_2m"])?, feels: num(&n["apparent_temperature"])?, code: n["weather_code"].as_i64()?, night: n["is_day"].as_i64() == Some(0), days })
}
pub fn fahrenheit(s: &crate::set::Settings) -> bool { s.fahrenheit.unwrap_or_else(|| { use windows::Win32::Globalization::*; unsafe { let mut b = [0u16; 16]; GetUserDefaultLocaleName(&mut b); String::from_utf16_lossy(&b).trim_end_matches('\0').ends_with("-US") } }) }
/// Looks for a city by name while you type.
pub fn find(text: String) { let n = ASK.fetch_add(1, Relaxed) + 1; if text.trim().chars().count() < 2 { on_main(|c| { c.s.opt.cities.clear(); c.s.opt.city_note = "Type a city or a postcode.".into(); c.touch(View::Options); }); return; }
    std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(350)); if ASK.load(Relaxed) != n { return; } let r = get("geocoding-api.open-meteo.com", &format!("/v1/search?count=5&format=json&language=en&name={}", enc(text.trim()))).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()); if ASK.load(Relaxed) != n { return; }
        let l: Option<Vec<City>> = r.map(|j| j["results"].as_array().map(|a| a.iter().filter_map(|x| { let mut p: Vec<&str> = vec![]; for k in ["name", "admin1", "country"] { if let Some(s) = x[k].as_str() && !s.is_empty() && !p.contains(&s) { p.push(s); } } let near = |v: &serde_json::Value| v.as_f64().map(|v| (v * 100.).round() / 100.); Some(City { name: p.join(", "), lat: near(&x["latitude"])?, lon: near(&x["longitude"])? }) }).collect()).unwrap_or_default());
        on_main(move |c| { c.s.opt.city_note = match &l { None => "Can't reach the weather service. Check your connection.", Some(l) if l.is_empty() => "No place found with that name.", _ => "" }.into(); c.s.opt.cities = l.unwrap_or_default(); c.touch(View::Options); }); }); }

/// Once a second.
pub fn tick(c: &mut Core) {
    LIVE.store(c.s.set.show_stats && c.s.fulls.first() != Some(&true), Relaxed); if c.s.set.show_clock { c.touch(View::Widget(0)); } if c.s.set.show_player && c.s.media.on { c.touch(View::Widget(1)); } let now = c.s.now; let w = &mut c.s.widgets; if w.changed > 0. && now - w.changed > 1. { save(c); }
    let f = fahrenheit(&c.s.set); let Some(city) = c.s.set.city.clone().filter(|_| c.s.set.show_weather) else { if c.s.widgets.report.is_some() { c.s.widgets.report = None; c.s.widgets.wfor.clear(); c.touch(View::Widget(2)); } return }; let want = format!("{} {} {f}", city.lat, city.lon); let w = &mut c.s.widgets; if w.wfor != want { w.wfor = want.clone(); w.report = None; w.next = 0.; w.note = "Getting the forecast".into(); c.touch(View::Widget(2)); } let w = &mut c.s.widgets; if w.busy || now < w.next { return; } w.busy = true;
    std::thread::spawn(move || { let r = forecast(&city, f); on_main(move |c| { let now = c.s.now; let w = &mut c.s.widgets; w.busy = false; if w.wfor != want { return; } match r { Some(r) => { w.report = Some(r); w.got = now; w.next = now + 1800.; } None => { w.next = now + 180.; if now - w.got > 10800. { w.report = None; } w.note = "Can't reach the weather service. Trying again soon.".into(); } } c.touch(View::Widget(2)); }); });
}

// ---- how busy the PC is ----

struct Gpu(PDH_HQUERY, PDH_HCOUNTER);
impl Gpu {
    fn new() -> Option<Self> { unsafe { let (mut q, mut c) = (PDH_HQUERY::default(), PDH_HCOUNTER::default()); if PdhOpenQueryW(None, 0, &mut q) != 0 || PdhAddEnglishCounterW(q, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut c) != 0 { return None; } Some(Self(q, c)) } }
    /// The busiest part of the busiest graphics card, the same number Task Manager shows.
    fn read(&self) -> Option<f32> { unsafe { if PdhCollectQueryData(self.0) != 0 { return None; } let (mut size, mut n) = (0, 0); PdhGetFormattedCounterArrayW(self.1, PDH_FMT_DOUBLE, &mut size, &mut n, None); if size == 0 { return None; } let mut b = vec![0u64; size as usize / 8 + 1]; let p = b.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W; if PdhGetFormattedCounterArrayW(self.1, PDH_FMT_DOUBLE, &mut size, &mut n, Some(p)) != 0 { return None; } let mut m = std::collections::HashMap::<String, f64>::new(); for i in std::slice::from_raw_parts(p, n as usize) { if i.FmtValue.CStatus > 1 { continue; } let s = i.szName.to_string().unwrap_or_default(); if let Some(a) = s.find("luid_") { *m.entry(s[a..].to_string()).or_default() += i.FmtValue.Anonymous.doubleValue; } } m.values().copied().reduce(f64::max).map(|v| (v as f32 / 100.).clamp(0., 1.)) } }
}
fn speed(b: f64) -> String { if b >= 1e6 { format!("{:.1} MB/s", b / 1e6) } else { format!("{:.0} KB/s", b / 1e3) } }
pub fn start() {
    std::thread::Builder::new().name("stats".into()).spawn(|| unsafe {
        let num = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64; let times = || { let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default()); let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)); (num(i), num(k) + num(u)) }; let gpu = Gpu::new(); let mut was = times(); let mut net = crate::core::traffic(); let mut at = std::time::Instant::now(); if let Some(g) = &gpu { g.read(); }
        loop {
            std::thread::sleep(std::time::Duration::from_secs(2)); if !LIVE.load(Relaxed) { continue; } let t = times(); let cpu = 1. - (t.0 - was.0) as f32 / (t.1 - was.1).max(1) as f32; was = t; let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() }; let _ = GlobalMemoryStatusEx(&mut m); let g = gpu.as_ref().and_then(|g| g.read()); let n = crate::core::traffic(); let s = at.elapsed().as_secs_f64().max(0.1); at = std::time::Instant::now(); let (d, up) = (n.0.saturating_sub(net.0) as f64 / s, n.1.saturating_sub(net.1) as f64 / s); net = n;
            let gb = |v: u64| v as f64 / (1u64 << 30) as f64; let (all, used) = (gb(m.ullTotalPhys), gb(m.ullTotalPhys - m.ullAvailPhys)); on_main(move |c| { let w = &mut c.s.widgets; for (l, v) in [(&mut w.cpu, cpu), (&mut w.gpu, g.unwrap_or(0.)), (&mut w.mem, (used / all) as f32)] { l.push(v.clamp(0., 1.)); if l.len() > 45 { l.remove(0); } } w.words = [format!("{:.0}%", cpu.clamp(0., 1.) * 100.), g.map_or("Not available".into(), |g| format!("{:.0}%", g * 100.)), format!("{used:.1} of {all:.0} GB"), speed(d), speed(up)]; c.touch(View::Widget(3)); });
        }
    }).unwrap();
}
fn stats(u: &mut Ui, r: Rect) {
    let ink = u.ink; let w = &u.app.widgets; let sets = [("Processor", w.cpu.clone(), w.words[0].clone()), ("Graphics", w.gpu.clone(), w.words[1].clone()), ("Memory", w.mem.clone(), w.words[2].clone())]; let (d, up) = (w.words[3].clone(), w.words[4].clone()); let mut y = r.y + 14.;
    for (i, (n, l, s)) in sets.iter().enumerate() {
        let x = r.x + 24.; u.text(n, rect(x, y, 110., 18.), 0, 12.5, ink.dim, LEFT); u.text(s, rect(x, y + 17., 118., 20.), 1, 14.5, ink.ink, LEFT); let gx = r.x + 146.; let gw = r.w - 170.; let gh = 34.; let base = y + 36.; let st = gw / 44.; let off = 45 - l.len(); let mut last = None;
        for (k, v) in l.iter().enumerate() { let p = (gx + (k + off) as f32 * st, base - 2. - v * (gh - 4.)); u.fill(rect(p.0 - st / 2., p.1, st + 0.5, base - p.1), 0., fade(ink.accent, 0.05 + 0.14 * (k + off) as f32 / 45.)); if let Some(q) = last { u.line(q, p, fade(ink.accent, 0.35 + 0.65 * (k + off) as f32 / 45.), 1.8); } last = Some(p); }
        if let Some(p) = last { let v = *l.last().unwrap(); let q = u.go(("tipy", i), p.1, 120., 18.); u.glow(p.0, q, 14. + v * 20., 14. + v * 20., fade(ink.accent, 0.7)); u.disc(p.0, q, 3.2, mix(ink.accent, [1.; 4], 0.7)); } u.fill(rect(gx, base, gw, 1.), 0., u.wash(0.13)); y += 45.;
    }
    u.icon("\u{E896}", rect(r.x + 22., y + 6., 16., 18.), 11., ink.dim); u.text(&d, rect(r.x + 42., y + 6., 100., 18.), 0, 12.5, ink.dim, LEFT); u.icon("\u{E898}", rect(r.x + 146., y + 6., 16., 18.), 11., ink.dim); u.text(&up, rect(r.x + 166., y + 6., 100., 18.), 0, 12.5, ink.dim, LEFT);
}

// ---- notes ----

fn file() -> std::path::PathBuf { data_dir().join("notes.txt") }
fn save(c: &mut Core) { let w = &mut c.s.widgets; w.changed = 0.; if w.notes_bad { return; } let t = file().with_extension("new"); if std::fs::write(&t, w.saved.replace('\n', "\r\n")).and_then(|_| std::fs::rename(&t, file())).is_err() { sys::log("notes could not be saved"); } }
pub fn flush(c: &mut Core) { if c.s.widgets.changed > 0. { save(c); } }
fn notes(u: &mut Ui, r: Rect) {
    let ink = u.ink; if !u.app.widgets.notes_in { u.app.widgets.notes_in = true; match std::fs::read_to_string(file()) { Ok(s) => { let s = s.replace("\r\n", "\n"); u.set_text("Notes", &s); u.app.widgets.saved = s; } Err(e) if e.kind() == std::io::ErrorKind::NotFound => {} Err(e) => { sys::log(format!("notes: {e}")); u.app.widgets.notes_bad = true; } } }      // never write over what could not be read
    u.text("Notes", rect(r.x + 24., r.y + 13., 100., 20.), 1, 12.5, ink.dim, LEFT); if u.app.widgets.notes_bad { u.text("Your notes couldn't be opened", rect(r.x + 24., r.y + 40., r.w - 48., 24.), 0, 14., ink.dim, LEFT); return; } for e in u.st.events.clone() { if matches!(e, Ev::Key(27)) { u.st.focus = 0; } }
    let t = u.input("Notes", rect(r.x + 24., r.y + 38., r.w - 42., r.h - 52.), "Click to write something", 14.5, true, false); if t.changed { u.app.widgets.saved = u.text_of("Notes"); u.app.widgets.changed = u.t.max(0.01); }
}
