//! Listens to what the PC is playing (never the microphone) and turns it into numbers to draw with.
//! Only the last few hundredths of a second are held, in memory.
use std::{f32::consts::PI, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}}, time::{Duration, Instant}};
use windows::{Win32::{Media::Audio::*, System::Com::*}, core::*};

const N: usize = 2048; pub const BANDS: usize = 64;
struct Ring { v: Vec<f32>, at: usize, heard: Instant }
pub struct Sound { ring: Arc<Mutex<Ring>>, rate: Arc<AtomicU32>, stop: Arc<AtomicBool>, pub band: [f32; BANDS], pub level: f32, pub bass: f32, pub mid: f32, pub treble: f32, pub beats: [f32; 4], peak: f32, slow: f32, beat: usize, last: f32 }
impl Drop for Sound { fn drop(&mut self) { self.stop.store(true, Relaxed); } }

impl Sound {
    pub fn new() -> Self { Self::with(true) }
    /// Hears nothing; for the setup window.
    pub fn quiet() -> Self { Self::with(false) }
    fn with(hear: bool) -> Self {
        let ring = Arc::new(Mutex::new(Ring { v: vec![0.; N], at: 0, heard: Instant::now() - Duration::from_secs(1) })); let (rate, stop) = (Arc::new(AtomicU32::new(48000)), Arc::new(AtomicBool::new(false)));
        let (r, a, s) = (ring.clone(), rate.clone(), stop.clone());
        if hear { std::thread::Builder::new().name("sound".into()).spawn(move || { unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); } while !s.load(Relaxed) { if let Err(e) = listen(&r, &a, &s) { crate::sys::log(format!("sound: {e}")); } for _ in 0..20 { if s.load(Relaxed) { break; } std::thread::sleep(Duration::from_millis(100)); } } }).unwrap(); }
        Self { ring, rate, stop, band: [0.; BANDS], level: 0., bass: 0., mid: 0., treble: 0., beats: [-99.; 4], peak: 0.01, slow: 0., beat: 0, last: 0. }
    }
    /// Called once a frame.
    pub fn update(&mut self, time: f32, dt: f32) {
        let (mut re, mut im) = ([0f32; N], [0f32; N]);
        { let r = self.ring.lock().unwrap(); if r.heard.elapsed() > Duration::from_millis(100) && self.level < 0.001 { self.level = 0.; self.band = [0.; BANDS]; self.bass = 0.; self.mid = 0.; self.treble = 0.; return; }
          if r.heard.elapsed() < Duration::from_millis(100) { for i in 0..N { re[i] = r.v[(r.at + i) % N] * (0.5 - 0.5 * (2. * PI * i as f32 / (N - 1) as f32).cos()); } } }
        fft(&mut re, &mut im); let rate = self.rate.load(Relaxed) as f32; let mag = |i: usize| (re[i] * re[i] + im[i] * im[i]).sqrt() * 4. / N as f32; let edge = |b: usize| 35. * (14000f32 / 35.).powf(b as f32 / BANDS as f32) * N as f32 / rate;
        let mut raw = [0f32; BANDS]; let mut top = 0f32;
        for b in 0..BANDS { let (lo, hi) = (edge(b), edge(b + 1)); let v = if hi - lo < 1.5 { let i = lo as usize; let t = lo - i as f32; mag(i) * (1. - t) + mag(i + 1) * t } else { (lo as usize..(hi.ceil() as usize).min(N / 2)).map(mag).fold(0., f32::max) }; raw[b] = v * (1. + b as f32 * 0.055); top = top.max(raw[b]); }
        self.peak = top.max(0.004).max(self.peak * 0.86f32.powf(dt)); let (up, down) = (1. - (-dt * 38.).exp(), 1. - (-dt * 6.5).exp());
        for b in 0..BANDS { let v = if raw[b] < 0.0004 { 0. } else { (raw[b] / self.peak).powf(0.7) }; self.band[b] += (v - self.band[b]) * if v > self.band[b] { up } else { down }; }
        let avg = |a: usize, z: usize| self.band[a..z].iter().sum::<f32>() / (z - a) as f32; (self.bass, self.mid, self.treble, self.level) = (avg(0, 12), avg(12, 38), avg(38, 64), avg(0, 64));
        if self.bass > 0.28 && self.bass > self.slow * 1.22 && time - self.last > 0.24 { self.last = time; self.beat = (self.beat + 1) % 4; self.beats[self.beat] = time; } self.slow += (self.bass - self.slow) * (1. - (-dt * 3.).exp());
    }
}

fn listen(ring: &Mutex<Ring>, rate: &AtomicU32, stop: &AtomicBool) -> Result<()> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?; let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eConsole) else { return Ok(()) }; let id = crate::sys::text(dev.GetId()?);
        let c: IAudioClient = dev.Activate(CLSCTX_ALL, None)?; let f = c.GetMixFormat()?; let (ch, rt, bits) = ((*f).nChannels as usize, (*f).nSamplesPerSec, (*f).wBitsPerSample); let r = c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, f, None); CoTaskMemFree(Some(f as _)); r?; if bits != 32 && bits != 16 { return Ok(()); }
        let cap: IAudioCaptureClient = c.GetService()?; rate.store(rt, Relaxed); c.Start()?; let mut check = Instant::now();
        while !stop.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(8));
            while cap.GetNextPacketSize()? > 0 {
                let (mut d, mut n, mut fl) = (std::ptr::null_mut(), 0u32, 0u32); cap.GetBuffer(&mut d, &mut n, &mut fl, None, None)?;
                { let mut r = ring.lock().unwrap(); for i in 0..n as usize { let mut s = 0.; if fl & 2 == 0 { for k in 0..ch.min(2) { s += if bits == 32 { *(d as *const f32).add(i * ch + k) } else { *(d as *const i16).add(i * ch + k) as f32 / 32768. }; } } let at = r.at; r.v[at] = if ch > 1 { s / 2. } else { s }; r.at = (at + 1) % N; } r.heard = Instant::now(); }
                cap.ReleaseBuffer(n)?;
            }
            if check.elapsed().as_secs() >= 2 { check = Instant::now(); let now = en.GetDefaultAudioEndpoint(eRender, eConsole)?; if crate::sys::text(now.GetId()?) != id { break; } }      // you switched speakers
        }
        let _ = c.Stop(); Ok(())
    }
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len(); let mut j = 0; for i in 1..n { let mut bit = n >> 1; while j & bit != 0 { j ^= bit; bit >>= 1; } j ^= bit; if i < j { re.swap(i, j); im.swap(i, j); } }
    let mut len = 2; while len <= n { let a = -2. * PI / len as f32; let (wi, wr) = a.sin_cos(); for i in (0..n).step_by(len) { let (mut cr, mut ci) = (1f32, 0f32); for k in 0..len / 2 { let (p, q) = (i + k, i + k + len / 2); let (tr, ti) = (re[q] * cr - im[q] * ci, re[q] * ci + im[q] * cr); re[q] = re[p] - tr; im[q] = im[p] - ti; re[p] += tr; im[p] += ti; (cr, ci) = (cr * wr - ci * wi, cr * wi + ci * wr); } } len <<= 1; }
}
