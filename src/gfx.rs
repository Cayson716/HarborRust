//! The GPU side: one device, one glass program, and a surface for each window.
//! Each window is drawn in two passes: glass that bends the wallpaper behind it, then crisp text and icons on top.
use std::{cell::RefCell, collections::HashMap, mem::size_of, rc::Rc};
use windows::{
    Foundation::Size, System::DispatcherQueueController, UI::Composition::{Compositor, ContainerVisual, Desktop::DesktopWindowTarget, SpriteVisual, CompositionRoundedRectangleGeometry},
    Win32::{Foundation::*, Graphics::{Direct2D::{Common::*, *}, Direct3D::{Fxc::*, *}, Direct3D11::*, DirectWrite::*, Dwm::*, Dxgi::{Common::*, *}}, System::WinRT::{Composition::*, *}},
    core::*,
};
use windows_numerics::{Vector2, Vector3};

pub type Color = [f32; 4];
pub fn rgba(hex: u32) -> Color { [(hex >> 16 & 255) as f32 / 255., (hex >> 8 & 255) as f32 / 255., (hex & 255) as f32 / 255., (hex >> 24 & 255) as f32 / 255.] }
pub fn fade(c: Color, a: f32) -> Color { [c[0], c[1], c[2], c[3] * a] }
pub fn mix(a: Color, b: Color, t: f32) -> Color { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) }

/// One sheet of glass. Sizes are in real pixels.
#[repr(C)] #[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Panel {
    pub rect: [f32; 4],          // left, top, right, bottom
    pub tint: Color,
    pub radius: f32, pub bend: f32, pub blur: f32, pub edge: f32,        // corner, how far it bends light, how frosted, how bright its rim is
    pub light: [f32; 2], pub glow: f32, pub shadow: f32,                 // where the pointer is, how strongly the rim answers it
    pub accent: Color, pub accent2: Color,
    pub alpha: f32, pub lens: f32, pub live: f32, pub grain: f32,        // live: 1 when it can see the wallpaper, 0 when Windows blurs what's behind
}
pub const MOST: usize = 24;
#[repr(C)] struct GlassData { size: [f32; 2], origin: [f32; 2], screen: [f32; 2], count: f32, time: f32, panels: [Panel; MOST] }

pub struct Gfx {
    pub dev: ID3D11Device, pub ctx: ID3D11DeviceContext, pub d2d: ID2D1Device, pub dw: IDWriteFactory3, pub dxgi: IDXGIFactory2, pub comp: Compositor,
    pub vs: ID3D11VertexShader, glass: ID3D11PixelShader, copy: ID3D11PixelShader, cb: ID3D11Buffer, samp: ID3D11SamplerState, blend: ID3D11BlendState,
    blank: ID3D11ShaderResourceView, formats: RefCell<HashMap<(u8, i32, i32), IDWriteTextFormat>>, _queue: DispatcherQueueController,
}

pub const VERTEX: &str = "float4 main(uint i:SV_VertexID):SV_Position{return float4(i==1?3:-1,i==2?-3:1,0,1);}";
const COPY: &str = "Texture2D t:register(t0); float4 main(float4 p:SV_Position):SV_Target{ return t.Load(int3(p.xy,0)); }";

/// Turns one of Harbor's GPU programs into what the graphics card takes. That is slow, so the result is kept for next time.
pub fn compile(src: &str, target: PCSTR) -> Result<Vec<u8>> {
    use std::hash::{Hash, Hasher}; let mut h = std::hash::DefaultHasher::new(); (src, unsafe { target.as_bytes() }).hash(&mut h); let d = crate::data_dir().join("shaders"); let f = d.join(format!("{:016x}.bin", h.finish())); if let Ok(b) = std::fs::read(&f) && b.starts_with(b"DXBC") { return Ok(b); }
    let b = build(src, target)?; let _ = std::fs::create_dir_all(&d); let t = f.with_extension("tmp"); if std::fs::write(&t, &b).is_ok() { let _ = std::fs::rename(&t, &f); } Ok(b)
}
fn build(src: &str, target: PCSTR) -> Result<Vec<u8>> {
    unsafe {
        let (mut code, mut err) = (None, None);
        let r = D3DCompile(src.as_ptr() as _, src.len(), None, None, None, s!("main"), target, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut code, Some(&mut err));
        let take = |b: &ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec();
        if r.is_err() { return Err(Error::new(E_FAIL, String::from_utf8_lossy(&err.as_ref().map(take).unwrap_or_default()).to_string())); }
        Ok(take(code.as_ref().unwrap()))
    }
}

impl Gfx {
    pub fn new() -> Result<Self> {
        unsafe {
            let queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
            let (mut dev, mut ctx) = (None, None);
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))
                .or_else(|_| D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx)))?;
            let (dev, ctx) = (dev.unwrap(), ctx.unwrap());
            let xd: IDXGIDevice1 = dev.cast()?; xd.SetMaximumFrameLatency(1)?;
            let d2d = D2D1CreateDevice(&xd, None)?; let dxgi: IDXGIFactory2 = xd.GetAdapter()?.GetParent()?;
            let dw: IDWriteFactory3 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let (mut vs, mut glass, mut copy, mut cb, mut samp, mut blend) = (None, None, None, None, None, None);
            dev.CreateVertexShader(&compile(VERTEX, s!("vs_5_0"))?, None, Some(&mut vs))?;
            dev.CreatePixelShader(&compile(include_str!("glass.hlsl"), s!("ps_5_0"))?, None, Some(&mut glass))?; dev.CreatePixelShader(&compile(COPY, s!("ps_5_0"))?, None, Some(&mut copy))?;
            dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: size_of::<GlassData>() as u32, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut cb))?;
            dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_MIRROR, AddressV: D3D11_TEXTURE_ADDRESS_MIRROR, AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut samp))?;
            let mut bd = D3D11_BLEND_DESC::default();
            bd.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC { BlendEnable: true.into(), SrcBlend: D3D11_BLEND_ONE, DestBlend: D3D11_BLEND_INV_SRC_ALPHA, BlendOp: D3D11_BLEND_OP_ADD, SrcBlendAlpha: D3D11_BLEND_ONE, DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA, BlendOpAlpha: D3D11_BLEND_OP_ADD, RenderTargetWriteMask: 15 };
            dev.CreateBlendState(&bd, Some(&mut blend))?;
            let blank = picture(&dev, &ctx, 1, 1, &[40, 34, 30, 255])?;
            Ok(Self { comp: Compositor::new()?, dev, ctx, d2d, dw, dxgi, vs: vs.unwrap(), glass: glass.unwrap(), copy: copy.unwrap(), cb: cb.unwrap(), samp: samp.unwrap(), blend: blend.unwrap(), blank, formats: Default::default(), _queue: queue })
        }
    }

    /// Fonts by role: 0 text, 1 semibold text, 2 display, 3 icons, 4 bold display, 5 light display, 6 fixed width.
    pub fn format(&self, face: u8, size: f32, wrap: bool) -> IDWriteTextFormat {
        self.formats.borrow_mut().entry((face, (size * 10.) as i32, wrap as i32)).or_insert_with(|| unsafe {
            let (name, weight) = match face { 1 => (w!("Segoe UI Variable Text"), 600), 2 => (w!("Segoe UI Variable Display"), 600), 3 => (w!("Segoe Fluent Icons"), 400), 4 => (w!("Segoe UI Variable Display"), 700), 5 => (w!("Segoe UI Variable Display"), 300), 6 => (w!("Cascadia Mono"), 400), _ => (w!("Segoe UI Variable Text"), 400) };
            let f = self.dw.CreateTextFormat(name, None, DWRITE_FONT_WEIGHT(weight), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us")).unwrap();
            let _ = f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            if let Ok(dots) = self.dw.CreateEllipsisTrimmingSign(&f) { let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots); }
            f
        }).clone()
    }

    pub fn full(&self, rtv: &ID3D11RenderTargetView, w: u32, h: u32) {
        unsafe {
            self.ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None); self.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1., ..Default::default() }]));
            self.ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST); self.ctx.VSSetShader(&self.vs, None);
        }
    }
}

/// A still picture on the GPU, from premultiplied BGRA bytes.
pub fn picture(dev: &ID3D11Device, _ctx: &ID3D11DeviceContext, w: u32, h: u32, bits: &[u8]) -> Result<ID3D11ShaderResourceView> {
    unsafe {
        let d = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
        let (mut t, mut v) = (None, None); dev.CreateTexture2D(&d, Some(&D3D11_SUBRESOURCE_DATA { pSysMem: bits.as_ptr() as _, SysMemPitch: w * 4, SysMemSlicePitch: 0 }), Some(&mut t))?;
        dev.CreateShaderResourceView(&t.unwrap(), None, Some(&mut v))?; Ok(v.unwrap())
    }
}

/// A texture that can be drawn into and then read, with smaller copies of itself for frosted glass.
pub struct Sheet { pub tex: ID3D11Texture2D, pub rtv: ID3D11RenderTargetView, pub srv: ID3D11ShaderResourceView, pub w: u32, pub h: u32 }
impl Sheet {
    pub fn new(g: &Gfx, w: u32, h: u32, mips: bool) -> Result<Self> {
        unsafe {
            let d = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: if mips { 0 } else { 1 }, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32, MiscFlags: if mips { D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32 } else { 0 }, ..Default::default() };
            let (mut t, mut r, mut s) = (None, None, None); g.dev.CreateTexture2D(&d, None, Some(&mut t))?; let tex = t.unwrap();
            g.dev.CreateRenderTargetView(&tex, None, Some(&mut r))?; g.dev.CreateShaderResourceView(&tex, None, Some(&mut s))?;
            Ok(Self { tex, rtv: r.unwrap(), srv: s.unwrap(), w, h })
        }
    }
}

/// What one window draws on.
pub struct Surface {
    g: Rc<Gfx>, chain: IDXGISwapChain1, rtv: Option<ID3D11RenderTargetView>, content: Sheet, pub dc: ID2D1DeviceContext, bmp: ID2D1Bitmap1, pub w: u32, pub h: u32,
    _target: DesktopWindowTarget, root: ContainerVisual, body: SpriteVisual, blurs: Vec<(SpriteVisual, CompositionRoundedRectangleGeometry)>, last: Vec<Panel>,
}

impl Surface {
    pub fn new(g: &Rc<Gfx>, hwnd: HWND, w: u32, h: u32, topmost: bool) -> Result<Self> {
        unsafe {
            let on = BOOL::from(true); let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);
            let chain = g.dxgi.CreateSwapChainForComposition(&g.dev, &DXGI_SWAP_CHAIN_DESC1 { Width: w, Height: h, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, Scaling: DXGI_SCALING_STRETCH, SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED, ..Default::default() }, None)?;
            let target = g.comp.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, topmost)?;
            let root = g.comp.CreateContainerVisual()?; root.SetRelativeSizeAdjustment(Vector2 { x: 1., y: 1. })?; target.SetRoot(&root)?;
            let s = g.comp.cast::<ICompositorInterop>()?.CreateCompositionSurfaceForSwapChain(&chain)?; let brush = g.comp.CreateSurfaceBrushWithSurface(&s)?;
            let body = g.comp.CreateSpriteVisual()?; body.SetBrush(&brush)?; body.SetSize(Vector2 { x: w as f32, y: h as f32 })?; root.Children()?.InsertAtTop(&body)?;
            let dc = g.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?; dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let content = Sheet::new(g, w, h, false)?; let bmp = Self::target(&dc, &content)?;
            let mut me = Self { g: g.clone(), chain, rtv: None, content, dc, bmp, w, h, _target: target, root, body, blurs: vec![], last: vec![] }; me.back()?; Ok(me)
        }
    }
    unsafe fn target(dc: &ID2D1DeviceContext, s: &Sheet) -> Result<ID2D1Bitmap1> {
        unsafe {
            let b = dc.CreateBitmapFromDxgiSurface(&s.tex.cast::<IDXGISurface>()?, Some(&D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96., bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default() }))?;
            dc.SetTarget(&b); Ok(b)
        }
    }
    fn back(&mut self) -> Result<()> { unsafe { let t: ID3D11Texture2D = self.chain.GetBuffer(0)?; let mut r = None; self.g.dev.CreateRenderTargetView(&t, None, Some(&mut r))?; self.rtv = r; Ok(()) } }

    pub fn resize(&mut self, w: u32, h: u32) -> Result<()> {
        if (w, h) == (self.w, self.h) || w == 0 || h == 0 { return Ok(()); }
        unsafe {
            self.rtv = None; self.dc.SetTarget(None); self.g.ctx.OMSetRenderTargets(None, None); self.g.ctx.ClearState();
            self.chain.ResizeBuffers(2, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SWAP_CHAIN_FLAG(0))?; self.back()?;
            self.content = Sheet::new(&self.g, w, h, false)?; self.bmp = Self::target(&self.dc, &self.content)?; (self.w, self.h) = (w, h); self.body.SetSize(Vector2 { x: w as f32, y: h as f32 })?; Ok(())
        }
    }

    pub fn begin(&self) { unsafe { self.dc.SetTarget(&self.bmp); self.dc.BeginDraw(); self.dc.Clear(Some(&D2D1_COLOR_F::default())); } }
    pub fn end(&self) -> Result<()> { unsafe { self.dc.EndDraw(None, None) } }

    /// Where Windows should blur whatever is behind us, for panels that open over other apps.
    fn frost(&mut self, panels: &[Panel]) -> Result<()> {
        let want: Vec<&Panel> = panels.iter().filter(|p| p.live < 0.5 && p.blur > 0.).collect();
        while self.blurs.len() < want.len() {
            let v = self.g.comp.CreateSpriteVisual()?; v.SetBrush(&self.g.comp.CreateHostBackdropBrush()?)?; let geo = self.g.comp.CreateRoundedRectangleGeometry()?;
            v.SetClip(&self.g.comp.CreateGeometricClipWithGeometry(&geo)?)?; self.root.Children()?.InsertAtBottom(&v)?; self.blurs.push((v, geo));
        }
        for (i, (v, geo)) in self.blurs.iter().enumerate() {
            let Some(p) = want.get(i) else { v.SetOpacity(0.)?; continue }; let (w, h) = ((p.rect[2] - p.rect[0]).max(0.), (p.rect[3] - p.rect[1]).max(0.)); let r = p.radius.min(w / 2.).min(h / 2.);
            v.SetOffset(Vector3 { x: p.rect[0], y: p.rect[1], z: 0. })?; v.SetSize(Vector2 { x: w, y: h })?; geo.SetSize(Vector2 { x: w, y: h })?; geo.SetCornerRadius(Vector2 { x: r, y: r })?; v.SetOpacity(p.alpha.clamp(0., 1.))?;
        }
        Ok(())
    }

    /// Lays the glass down, puts the drawn content on it and shows the result. `origin` is where this window sits on its screen.
    pub fn show(&mut self, panels: &[Panel], wall: Option<&Sheet>, origin: (f32, f32), screen: (f32, f32), time: f32) -> Result<()> {
        if self.last != panels { self.frost(panels)?; self.last = panels.to_vec(); }
        let g = self.g.clone(); let rtv = self.rtv.as_ref().unwrap();
        unsafe {
            let mut d = GlassData { size: [self.w as f32, self.h as f32], origin: [origin.0, origin.1], screen: [screen.0, screen.1], count: panels.len().min(MOST) as f32, time, panels: [Panel::default(); MOST] };
            for (i, p) in panels.iter().take(MOST).enumerate() { d.panels[i] = *p; }
            g.ctx.UpdateSubresource(&g.cb, 0, None, &d as *const _ as _, 0, 0); g.ctx.ClearRenderTargetView(rtv, &[0.; 4]);
            g.full(rtv, self.w, self.h); g.ctx.OMSetBlendState(&g.blend, None, u32::MAX); g.ctx.PSSetConstantBuffers(0, Some(&[Some(g.cb.clone())])); g.ctx.PSSetSamplers(0, Some(&[Some(g.samp.clone())]));
            g.ctx.PSSetShaderResources(0, Some(&[Some(wall.map(|w| w.srv.clone()).unwrap_or(g.blank.clone()))]));
            if !panels.is_empty() { g.ctx.PSSetShader(&g.glass, None); g.ctx.Draw(3, 0); }
            g.ctx.PSSetShaderResources(0, Some(&[Some(self.content.srv.clone())])); g.ctx.PSSetShader(&g.copy, None); g.ctx.Draw(3, 0);
            g.ctx.PSSetShaderResources(0, Some(&[None])); g.ctx.OMSetBlendState(None, None, u32::MAX); g.ctx.OMSetRenderTargets(None, None);
            self.chain.Present(0, DXGI_PRESENT(0)).ok()
        }
    }
    pub fn backbuffer(&self) -> Option<ID3D11Texture2D> { unsafe { self.chain.GetBuffer(1).or_else(|_| self.chain.GetBuffer(0)).ok() } }
    pub fn size_hint(&self) -> Size { Size { Width: self.w as f32, Height: self.h as f32 } }
}
