//! The wallpaper. It is drawn once into a picture that the desktop shows and that all of Harbor's glass bends.
use crate::{desk, gfx::*, scenes, sound::Sound, sys, theme::Paint};
use std::{collections::HashMap, mem::size_of, rc::Rc};
use windows::{Win32::{Foundation::*, Graphics::{Direct3D11::*, Dxgi::{Common::*, *}, Gdi::*}, UI::HiDpi::*}, core::*};

#[repr(C)] #[derive(Clone, Copy)] struct Data { w: f32, h: f32, time: f32, flow: f32, level: f32, bass: f32, mid: f32, treble: f32, beats: [f32; 4], glass: Color, ink: Color, accent: Color, high: Color, dusk: Color, lamp: Color, light: f32, p: [f32; 3], band: [f32; 64] }
struct Screen { rect: [i32; 4], h: isize, chain: IDXGISwapChain1, rtv: ID3D11RenderTargetView }
pub struct Wall { g: Rc<Gfx>, pub sheet: Sheet, cb: ID3D11Buffer, bv: ID3D11VertexShader, blit: ID3D11PixelShader, samp: ID3D11SamplerState, built: HashMap<String, Option<ID3D11PixelShader>>, screens: Vec<Screen>, pub sound: Option<Sound>, flow: f32, pub loud: f32, held: Option<(String, Paint)>, last: f32, look: [f32; 2], still: String, pub on: bool, shown: String, until: f32 }
const BLIT_V: &str = "void main(uint i:SV_VertexID,out float4 p:SV_Position,out float2 u:TEXCOORD0){ p=float4(i==1?3:-1,i==2?-3:1,0,1); u=float2(p.x*.5+.5,.5-p.y*.5); }";
const BLIT: &str = "Texture2D t:register(t0); SamplerState s:register(s0); float4 main(float4 p:SV_Position,float2 u:TEXCOORD0):SV_Target{ return float4(t.SampleLevel(s,u,0).rgb,1); }";

/// For tests: screens that don't exist, so that Harbor can be tried at any size without showing anything.
pub static FAKE: std::sync::Mutex<Vec<([i32; 4], f32)>> = std::sync::Mutex::new(vec![]);
pub fn quiet() -> bool { static Q: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *Q.get_or_init(|| { let Ok(v) = std::env::var("HARBOR_SCREENS") else { return false }; if std::env::var("HARBOR_TEST").is_err() { return false; } pretend(&v); true }) }
pub fn pretend(v: &str) { *FAKE.lock().unwrap() = v.split(';').filter_map(|s| { let n: Vec<f32> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect(); let [x, y, w, h, k] = n[..] else { return None }; Some(([x as i32, y as i32, (x + w) as i32, (y + h) as i32], k)) }).collect(); }
/// Every screen in real pixels with its own scaling, the main one first. Asked of the screen itself: the number Windows keeps for the whole session is the one from when you signed in.
pub fn displays() -> Vec<([i32; 4], f32)> {
    if quiet() { return FAKE.lock().unwrap().clone(); }
    let mut v: Vec<([i32; 4], f32)> = screens().into_iter().map(|r| unsafe { let m = MonitorFromPoint(POINT { x: (r[0] + r[2]) / 2, y: (r[1] + r[3]) / 2 }, MONITOR_DEFAULTTONEAREST); let (mut x, mut y) = (0, 0); let ok = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y).is_ok() && x > 0; (r, if ok { x } else { GetDpiForSystem() } as f32 / 96.) }).collect();
    if v.is_empty() { v.push(([0, 0, 1280, 720], 1.)); } v
}
/// What tells each monitor apart, in the order of `displays`. It stays the same when the monitor is unplugged and comes back.
pub fn ids() -> Vec<String> {
    screens().iter().enumerate().map(|(n, r)| unsafe {
        if quiet() { return format!("pretend {},{}", r[0], r[1]); }
        let m = MonitorFromPoint(POINT { x: (r[0] + r[2]) / 2, y: (r[1] + r[3]) / 2 }, MONITOR_DEFAULTTONEAREST); let mut i = MONITORINFOEXW::default(); i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32; if !GetMonitorInfoW(m, &mut i as *mut _ as *mut MONITORINFO).as_bool() { return format!("screen {n}"); }
        let text = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]); let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        if EnumDisplayDevicesW(PCWSTR(i.szDevice.as_ptr()), 0, &mut d, 1).as_bool() && d.DeviceID[0] != 0 { text(&d.DeviceID) } else { text(&i.szDevice) }
    }).collect()
}
pub fn screens() -> Vec<[i32; 4]> {
    if quiet() { return FAKE.lock().unwrap().iter().map(|s| s.0).collect(); }
    unsafe extern "system" fn each(_: HMONITOR, _: HDC, r: *mut RECT, l: LPARAM) -> BOOL { unsafe { let r = *r; (*(l.0 as *mut Vec<[i32; 4]>)).push([r.left, r.top, r.right, r.bottom]); true.into() } }
    let mut v: Vec<[i32; 4]> = vec![]; unsafe { let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize)); } v.sort_by_key(|r| (r[0] != 0 || r[1] != 0, r[0], r[1])); v
}

impl Wall {
    pub fn made(&mut self, n: String, c: std::result::Result<Vec<u8>, String>) { let p = c.and_then(|c| unsafe { let mut p = None; self.g.dev.CreatePixelShader(&c, None, Some(&mut p)).map_err(|e| e.message().to_string())?; p.ok_or("nothing made".into()) }); if let Err(e) = &p { sys::log(format!("scene {n}: {e}")); } self.built.insert(n, p.ok()); }

    pub fn new(g: &Rc<Gfx>, w: u32, h: u32) -> Result<Self> {
        unsafe {
            let (mut cb, mut blit, mut samp) = (None, None, None); g.dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: size_of::<Data>() as u32, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut cb))?;
            let mut bv = None; g.dev.CreateVertexShader(&compile(BLIT_V, s!("vs_5_0"))?, None, Some(&mut bv))?; g.dev.CreatePixelShader(&compile(BLIT, s!("ps_5_0"))?, None, Some(&mut blit))?;
            g.dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP, AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut samp))?;
            Ok(Self { g: g.clone(), sheet: Sheet::new(g, w, h, true)?, cb: cb.unwrap(), bv: bv.unwrap(), blit: blit.unwrap(), samp: samp.unwrap(), built: Default::default(), screens: vec![], sound: None, flow: 0., loud: -99., held: None, last: 0., look: [0.; 2], still: String::new(), on: false, shown: String::new(), until: 0. })
        }
    }
    /// Only the picture for the setup window: nothing on your screens, and no listening.
    pub fn alone(&mut self) { self.on = true; self.sound = Some(Sound::quiet()); }
    pub fn has(&self, scene: &str) -> bool { matches!(self.built.get(scene), Some(Some(_))) }
    pub fn apply(&mut self, scene: &str, all: bool, now: f32) {
        self.on = !scene.is_empty(); let l = screens(); *desk::WANT.lock().unwrap() = if !self.on { vec![] } else if all { l } else { l.into_iter().take(1).collect() }; desk::nudge(); self.until = now + 1.5; self.still.clear();
        if self.on { if self.sound.is_none() { self.sound = Some(Sound::new()); } } else { self.sound = None; self.screens.clear(); }
    }
    pub fn resize(&mut self, w: u32, h: u32) { if (w, h) != (self.sheet.w, self.sheet.h) && let Ok(s) = Sheet::new(&self.g, w, h, true) { self.sheet = s; self.held = None; self.still.clear(); } }

    fn attach(&mut self) {
        let have = desk::WALLS.lock().unwrap().clone(); if have.len() == self.screens.len() && have.iter().zip(&self.screens).all(|(a, b)| a.1 == b.h && a.0 == b.rect) { return; } self.screens.clear();
        for (r, h) in have { let s = (|| unsafe {
            let chain = self.g.dxgi.CreateSwapChainForHwnd(&self.g.dev, sys::h(h), &DXGI_SWAP_CHAIN_DESC1 { Width: (r[2] - r[0]) as u32, Height: (r[3] - r[1]) as u32, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 1, SwapEffect: DXGI_SWAP_EFFECT_DISCARD, ..Default::default() }, None, None)?;
            let t: ID3D11Texture2D = chain.GetBuffer(0)?; let mut v = None; self.g.dev.CreateRenderTargetView(&t, None, Some(&mut v))?; Ok::<_, Error>(Screen { rect: r, h, chain, rtv: v.unwrap() }) })(); match s { Ok(s) => self.screens.push(s), Err(e) => sys::log(format!("wallpaper screen: {e}")) } }
    }

    /// The Windows desktop picture, for the glass to bend when no scene is on.
    fn picture(&mut self) -> bool {
        let f = sys::wallpaper_file(); if f == self.still { return false; } self.still = f.clone(); let (w, h) = (self.sheet.w, self.sheet.h);
        let v = sys::load_cover(&f, w, h).and_then(|p| picture(&self.g.dev, &self.g.ctx, w, h, &p.bits).ok()); if let Some(v) = v { self.g.full(&self.sheet.rtv, w, h); self.pass(&v); } unsafe { self.g.ctx.GenerateMips(&self.sheet.srv); } true
    }
    fn pass(&self, v: &ID3D11ShaderResourceView) { let c = &self.g.ctx; unsafe { c.VSSetShader(&self.bv, None); c.PSSetShader(&self.blit, None); c.PSSetSamplers(0, Some(&[Some(self.samp.clone())])); c.PSSetShaderResources(0, Some(&[Some(v.clone())])); c.Draw(3, 0); c.PSSetShaderResources(0, Some(&[None])); c.OMSetRenderTargets(None, None); } }

    /// Draws a frame if one is due. Returns true when the picture changed.
    pub fn frame(&mut self, now: f32, scene: &str, paint: &Paint, hidden: &dyn Fn(&[i32; 4]) -> bool, glass_up: bool, quiet: bool, pointer: [f32; 2]) -> bool {
        if !self.on { self.held = None; return self.picture(); } self.attach(); let show: Vec<bool> = self.screens.iter().map(|s| now < self.until || !hidden(&s.rect)).collect(); if !glass_up && !show.iter().any(|s| *s) { self.last = now; return false; }
        let step = if quiet && !show.iter().any(|s| *s) { 1. / 16. } else if now - self.loud > 4. { 1. / 31. } else { 1. / 62. }; if now - self.last < step { return false; }
        let dt = (now - self.last).min(0.1); self.last = now; if self.shown != scene { self.shown = scene.into(); }
        if !self.built.contains_key(scene) { self.built.insert(scene.into(), None); let n = scene.to_string(); std::thread::spawn(move || { let t = std::time::Instant::now(); let c = compile(&scenes::code(&n), s!("ps_5_0")).map_err(|e| e.message().to_string()); if std::env::var("HARBOR_TEST").is_ok() { sys::log(format!("scene {n} took {} ms", t.elapsed().as_millis())); } crate::core::on_main(move |k| k.wall.made(n, c)); }); }
        let Some(Some(ps)) = self.built.get(scene).cloned() else { let new = self.picture(); for s in &self.screens { self.g.full(&s.rtv, (s.rect[2] - s.rect[0]) as u32, (s.rect[3] - s.rect[1]) as u32); self.pass(&self.sheet.srv); let _ = unsafe { s.chain.Present(0, DXGI_PRESENT(0)) }; } return new }; self.still.clear(); let ps = &ps; let s = self.sound.as_mut().unwrap(); s.update(now, dt); self.flow += dt * (0.3 + 1.5 * s.level); if s.level > 0.02 { self.loud = now; }
        // nothing but strips of glass can be seen: keep the last picture, and only follow the sound
        let same = self.held.as_ref().is_some_and(|h| h.0 == scene && h.1 == *paint); if quiet && same && !show.iter().any(|s| *s) { return now - self.loud < 4.; } self.held = Some((scene.into(), *paint));
        for i in 0..2 { self.look[i] += (pointer[i] - self.look[i]) * (1. - (-dt * 3.).exp()); }
        let d = Data { w: self.sheet.w as f32, h: self.sheet.h as f32, time: now, flow: self.flow, level: s.level, bass: s.bass, mid: s.mid, treble: s.treble, beats: s.beats, glass: paint.glass, ink: paint.ink, accent: paint.accent, high: paint.high, dusk: paint.dusk, lamp: paint.lamp, light: paint.light, p: [self.look[0], self.look[1], 0.], band: s.band };
        let c = &self.g.ctx; unsafe {
            c.UpdateSubresource(&self.cb, 0, None, &d as *const _ as _, 0, 0); self.g.full(&self.sheet.rtv, self.sheet.w, self.sheet.h); c.PSSetShader(ps, None); c.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())])); c.Draw(3, 0); c.OMSetRenderTargets(None, None); c.GenerateMips(&self.sheet.srv);
            let mut bad = false; for (s, on) in self.screens.iter().zip(show) { if !on { continue; } self.g.full(&s.rtv, (s.rect[2] - s.rect[0]) as u32, (s.rect[3] - s.rect[1]) as u32); self.pass(&self.sheet.srv); if s.chain.Present(0, DXGI_PRESENT(0)).is_err() { bad = true; } }
            if bad { self.screens.clear(); }
        }
        true
    }
    pub fn covered(r: &[i32; 4], big: &[RECT]) -> bool { big.iter().any(|b| b.left <= r[0] + 2 && b.right >= r[2] - 2 && b.top <= r[1] + 50 && b.bottom >= r[3] - 60) }
}
