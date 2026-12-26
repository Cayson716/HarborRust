//! For tests only (HARBOR_TEST=1): follows orders from a file in the data folder and saves pictures of Harbor's own windows, never of yours.
use crate::{Core, View, data_dir, gfx::*, sys};
use windows::Win32::Graphics::{Direct3D11::*, Imaging::*};
use windows::{Win32::{Foundation::GENERIC_WRITE, System::Com::*}, core::*};

pub fn orders(c: &mut Core) {
    let f = data_dir().join("do.txt"); let Ok(t) = std::fs::read_to_string(&f) else { return }; let _ = std::fs::remove_file(&f);
    for l in t.lines() { let (a, b) = l.trim().split_once(' ').unwrap_or((l.trim(), "")); match a {
        "tray" => { let p = c.s.dock.apps().find_map(|a| a.icon.clone()); if let Some(p) = p { c.s.tray.pretend(b.parse().unwrap_or(0), p); } c.touch(View::Bar); } "screens" => { crate::wall::pretend(b); } "point" => { let v: Vec<i32> = b.split(' ').filter_map(|x| x.parse().ok()).collect(); if let [x, y] = v[..] { *sys::POINTER.lock().unwrap() = (x, y); c.s.cursor = (x as f32 / c.s.scale, y as f32 / c.s.scale); } } "theme" => c.use_theme(b), "look" => c.use_look(b), "scene" => { c.s.set.scene = b.into(); c.scene(); } "launcher" => c.launcher(), "panel" => c.panel(false), "calendar" => c.panel(true), "overview" => c.overview(), "menu" => { c.s.cursor = (700., 300.); crate::menu::desktop(c); } "close" => c.close_popups(), "quit" => c.quit = true,
        "mouse" => { let v: Vec<f32> = b.split(' ').skip(1).filter_map(|x| x.parse().ok()).collect(); let w = b.split(' ').next().unwrap_or(""); if let Some(p) = c.panes.iter_mut().find(|p| format!("{:?}", p.view).to_lowercase().starts_with(w)) { let at = (v[0] - p.at.x, v[1] - p.at.y); p.st.mouse = Some(at); p.st.light = Some(at); p.dirty = true; } }
        "press" => { let v = c.panes.iter().find_map(|p| p.st.regions.iter().find(|r| r.name == b).map(|r| (p.h.0 as isize, r.id))); match v { Some((h, k)) => c.push(h, k), None => sys::log(format!("test: no control '{b}'")) } }
        "snap" => if let Err(e) = snap(c, b) { sys::log(format!("snap: {e}")); }, "list" => { let mut s = String::new(); for p in &c.panes { s += &format!("[{:?}] {:?} px {:?} z {} shown {}\n", p.view, p.at, p.px, p.z, p.shown); for r in &p.st.regions { s += &format!("  {} {:?} {:.0},{:.0} {:.0}x{:.0}\n", r.name, r.on, r.rect.x, r.rect.y, r.rect.w, r.rect.h); } } let _ = std::fs::write(b, s); }
        "options" => c.options(b), "workspace" => c.workspace(b), "back" => crate::over::leave(c, None), "shut" => c.close(View::Options), "dockshow" => { c.s.set.always_show_dock = true; } "widget" => { let i: usize = b.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(0); crate::widgets::set(&mut c.s.set, i, b.ends_with("on")); c.widgets(); }
        "keys" => for p in c.panes.iter_mut().filter(|p| p.view != View::Bar) { if p.st.focus != 0 { for ch in b.chars() { p.st.events.push(crate::ui::Ev::Char(ch)); } p.dirty = true; } }, "key" => { let k: u16 = b.split(' ').nth(1).and_then(|x| x.parse().ok()).unwrap_or(0); let w = b.split(' ').next().unwrap_or(""); if let Some(p) = c.panes.iter_mut().find(|p| format!("{:?}", p.view).to_lowercase().starts_with(w)) { p.st.events.push(crate::ui::Ev::Key(k)); p.dirty = true; } }
        _ => sys::log(format!("test: unknown order {a}")) } }
}
pub fn read(g: &Gfx, t: &ID3D11Texture2D) -> Result<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut d = D3D11_TEXTURE2D_DESC::default(); t.GetDesc(&mut d); let (w, h) = (d.Width, d.Height); let q = D3D11_TEXTURE2D_DESC { MipLevels: 1, Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0, ..d }; let mut s = None; g.dev.CreateTexture2D(&q, None, Some(&mut s))?; let s = s.unwrap(); g.ctx.CopySubresourceRegion(&s, 0, 0, 0, 0, t, 0, None);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default(); g.ctx.Map(&s, 0, D3D11_MAP_READ, 0, Some(&mut m))?; let mut v = Vec::with_capacity((w * h * 4) as usize); for y in 0..h { v.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add((y * m.RowPitch) as usize), (w * 4) as usize)); } g.ctx.Unmap(&s, 0); Ok((w, h, v))
    }
}
fn snap(c: &mut Core, path: &str) -> Result<()> {
    // "1|file" is the second screen, over plain grey
    let (n, path) = path.split_once('|').map_or((0, path), |(n, p)| (n.parse().unwrap_or(0), p)); let d = crate::wall::displays()[n].0; let (w, h, mut v) = if n == 0 { read(&c.g, &c.wall.sheet.tex)? } else { let (w, h) = ((d[2] - d[0]) as u32, (d[3] - d[1]) as u32); (w, h, vec![90u8; (w * h * 4) as usize]) }; let mut l: Vec<&crate::core::Pane> = c.panes.iter().filter(|p| p.shown).collect(); l.sort_by_key(|p| match p.view { View::Bar => 1, View::Dock => 2, View::Tip | View::Menu => 9, v if v.on_desktop() => 0, View::Back => 3, View::Thumbs => 4, _ => 5 });
    for p in l { let Some((pw, ph, b)) = p.pixels(&c.g) else { continue }; let (ox, oy) = (p.px[0] - d[0], p.px[1] - d[1]); for y in 0..ph as i32 { for x in 0..pw as i32 { let (dx, dy) = (ox + x, oy + y); if dx < 0 || dy < 0 || dx >= w as i32 || dy >= h as i32 { continue; } let s = ((y * pw as i32 + x) * 4) as usize; let d = ((dy * w as i32 + dx) * 4) as usize; let a = 255 - b[s + 3] as u32; for i in 0..3 { v[d + i] = (b[s + i] as u32 + v[d + i] as u32 * a / 255).min(255) as u8; } } } }
    save_png(path, w, h, &mut v)
}
pub fn save_png(path: &str, w: u32, h: u32, v: &mut [u8]) -> Result<()> {
    unsafe { let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?; let s = f.CreateStream()?; s.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?; let e = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?; e.Initialize(&s, WICBitmapEncoderNoCache)?; let mut fr = None; e.CreateNewFrame(&mut fr, std::ptr::null_mut())?; let fr = fr.unwrap(); fr.Initialize(None)?; fr.SetSize(w, h)?; let mut pf = GUID_WICPixelFormat32bppBGR; fr.SetPixelFormat(&mut pf)?;
        let out: Vec<u8> = if pf == GUID_WICPixelFormat24bppBGR { v.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect() } else { v.to_vec() }; fr.WritePixels(h, out.len() as u32 / h, &out)?; fr.Commit()?; e.Commit() }
}
