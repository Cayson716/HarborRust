//! Your Windows wallpaper, as a picture that all of Harbor's glass bends, and the ear for the music bars.
use crate::{gfx::*, sound::Sound, sys};
use std::{mem::size_of, rc::Rc};
use windows::{Win32::{Foundation::*, Graphics::{Direct3D11::*, Gdi::*}, UI::HiDpi::*}, core::*};

pub struct Wall { g: Rc<Gfx>, pub sheet: Sheet, bv: ID3D11VertexShader, blit: ID3D11PixelShader, samp: ID3D11SamplerState, still: String, asked: f32, pub sound: Option<Sound>, pub loud: f32, last: f32 }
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
    pub fn new(g: &Rc<Gfx>, w: u32, h: u32) -> Result<Self> {
        unsafe {
            let (mut blit, mut samp) = (None, None);
            let mut bv = None; g.dev.CreateVertexShader(&compile(BLIT_V, s!("vs_5_0"))?, None, Some(&mut bv))?; g.dev.CreatePixelShader(&compile(BLIT, s!("ps_5_0"))?, None, Some(&mut blit))?;
            g.dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP, AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut samp))?;
            Ok(Self { g: g.clone(), sheet: Sheet::new(g, w, h, true)?, bv: bv.unwrap(), blit: blit.unwrap(), samp: samp.unwrap(), still: String::new(), asked: -9., sound: None, loud: -99., last: 0. })
        }
    }
    pub fn resize(&mut self, w: u32, h: u32) { if (w, h) != (self.sheet.w, self.sheet.h) && let Ok(s) = Sheet::new(&self.g, w, h, true) { self.sheet = s; self.still.clear(); } }

    /// Looks once a second whether your wallpaper changed. Returns true when there is a new picture. Without one, it is the plain colour Windows shows.
    pub fn frame(&mut self, now: f32) -> bool {
        if !self.still.is_empty() && now - self.asked < 1. { return false; } self.asked = now;
        let f = sys::wallpaper_file(); let c = unsafe { GetSysColor(COLOR_BACKGROUND) }; let when = std::fs::metadata(&f).and_then(|m| m.modified()).ok(); let key = format!("{f} {when:?} {c}"); if key == self.still { return false; } self.still = key; let (w, h) = (self.sheet.w, self.sheet.h);
        let part = |n: u32| (c >> n & 255) as f32 / 255.; unsafe { self.g.ctx.ClearRenderTargetView(&self.sheet.rtv, &[part(0), part(8), part(16), 1.]); }
        if let Some(v) = sys::load_cover(&f, w, h).and_then(|p| picture(&self.g.dev, &self.g.ctx, w, h, &p.bits).ok()) { self.g.full(&self.sheet.rtv, w, h); self.pass(&v); } unsafe { self.g.ctx.GenerateMips(&self.sheet.srv); } true
    }
    fn pass(&self, v: &ID3D11ShaderResourceView) { let c = &self.g.ctx; unsafe { c.VSSetShader(&self.bv, None); c.PSSetShader(&self.blit, None); c.PSSetSamplers(0, Some(&[Some(self.samp.clone())])); c.PSSetShaderResources(0, Some(&[Some(v.clone())])); c.Draw(3, 0); c.PSSetShaderResources(0, Some(&[None])); c.OMSetRenderTargets(None, None); } }

    /// Follows the music, but only while something is playing: otherwise Harbor doesn't listen at all. Returns true when the music bars have moved.
    pub fn hear(&mut self, now: f32, playing: bool) -> bool {
        if !playing && now - self.loud > 4. { return self.sound.take().is_some(); } if playing && self.sound.is_none() { self.sound = Some(if quiet() { Sound::quiet() } else { Sound::new() }); }
        let Some(s) = &mut self.sound else { return false }; if now - self.last < if now - self.loud > 4. { 1. / 31. } else { 1. / 62. } { return false; }
        let dt = (now - self.last).min(0.1); self.last = now; s.update(now, dt); if s.level > 0.02 { self.loud = now; } now - self.loud < 4.
    }
    pub fn covered(r: &[i32; 4], big: &[RECT]) -> bool { big.iter().any(|b| b.left <= r[0] + 2 && b.right >= r[2] - 2 && b.top <= r[1] + 50 && b.bottom >= r[3] - 60) }
}
