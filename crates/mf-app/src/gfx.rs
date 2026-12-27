//! The interface's graphics (plans/02-ui.md §3): its own D3D11 device, Direct2D, DirectWrite and a
//! DirectComposition tree on the window. Layers are composition surfaces redrawn only when dirty.
//! All coordinates are physical pixels; the Direct2D context always runs at 96 DPI.
//!
//! Start-up order matters (DEC-017): D3D11 device creations serialise in the driver, so the composition
//! device is created without a rendering device (cheap: the window can be shown at once) and the interface's
//! D3D11 device and Direct2D are attached later, after the video path's own GPU set-up.

use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HMODULE, HWND, POINT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_NONE,
    D2D1_BITMAP_PROPERTIES1, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
    D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice3, IDCompositionDesktopDevice, IDCompositionSurface, IDCompositionSurfaceFactory,
    IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::core::{Interface, Result, w};

pub type Rect = D2D_RECT_F;

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

pub fn contains(r: &Rect, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// sRGB colour with straight alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: 1.0,
        }
    }
    pub const fn white(a: f32) -> Color {
        Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a,
        }
    }
    pub const fn black(a: f32) -> Color {
        Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a,
        }
    }
    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
    pub fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

/// High-contrast colours (PLAN M5.5). While set, every colour the interface draws is mapped onto them, so no
/// translucent surface is left and text uses the system's colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contrast {
    pub back: Color,
    pub text: Color,
    pub hot: Color,
    pub gray: Color,
}

thread_local! {
    static CONTRAST: std::cell::Cell<Option<Contrast>> = const { std::cell::Cell::new(None) };
}

pub fn set_contrast(c: Option<Contrast>) {
    CONTRAST.with(|x| x.set(c));
}

pub fn contrast() -> Option<Contrast> {
    CONTRAST.with(|x| x.get())
}

/// The colour actually drawn: unchanged normally; in high contrast, dark fills become the window colour, light
/// opaque marks the text colour, faint light marks grey text, and coloured marks the highlight.
pub fn mapped(c: Color) -> Color {
    let Some(k) = contrast() else { return c };
    if c.a < 0.01 {
        return c;
    }
    let hi = c.r.max(c.g).max(c.b);
    let lo = c.r.min(c.g).min(c.b);
    let lum = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    if hi - lo > 0.25 {
        k.hot
    } else if lum > 0.5 && c.a >= 0.5 {
        k.text
    } else if lum > 0.5 && c.a > 0.14 {
        // Faint marks such as an empty track or disabled text.
        k.gray
    } else {
        // Dark fills, scrims and the faintest light fills become the window colour.
        k.back
    }
}

pub const TRANSPARENT: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.0,
};

pub struct Gfx {
    pub dcomp: IDCompositionDesktopDevice,
    // Held so that the tree stays on the window.
    _target: IDCompositionTarget,
    pub root: IDCompositionVisual2,
    pub dwrite: IDWriteFactory,
    renderer: Option<Renderer>,
}

/// The interface's rendering device and what is made from it; every object is held for the window's life.
struct Renderer {
    _parts: RendererParts,
    surfaces: IDCompositionSurfaceFactory,
    warp: bool,
}

/// The interface's D3D11 device and Direct2D on it, made on a worker thread (creating a device takes tens of
/// milliseconds) and handed to the UI thread whole.
pub struct RendererParts {
    _d3d: ID3D11Device,
    _d2d_factory: ID2D1Factory1,
    d2d: ID2D1Device,
    warp: bool,
}

// SAFETY: D3D11 devices are free-threaded. The Direct2D objects come from a single-threaded factory, which
// needs only that one thread at a time uses them: the worker drops all access when it hands them over.
unsafe impl Send for RendererParts {}

/// Creates the interface's D3D11 device and Direct2D on it. Any thread. The interface draws with WARP, Windows' own
/// software device (DEC-034): its few small surfaces draw well within B10 on the CPU, and a second hardware device
/// costs about 17 MB of private memory and 29 driver threads (B8, DEC-022). The video keeps the GPU. Hardware is the
/// fallback, and `MEDIAFORM_DEV_UI_HARDWARE` asks for it in a development instance (for comparisons).
pub fn create_renderer_parts() -> Result<RendererParts> {
    let (d3d, warp) = create_ui_device()?;
    // SAFETY: COM calls on freshly created objects.
    unsafe {
        let dxgi: IDXGIDevice = d3d.cast()?;
        let d2d_factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let d2d = d2d_factory.CreateDevice(&dxgi)?;
        Ok(RendererParts {
            _d3d: d3d,
            _d2d_factory: d2d_factory,
            d2d,
            warp,
        })
    }
}

fn create_ui_device() -> Result<(ID3D11Device, bool)> {
    let mut last = None;
    let hardware_first = !mf_win::d3d::force_warp()
        && std::env::var_os("MEDIAFORM_DEV").is_some()
        && std::env::var_os("MEDIAFORM_DEV_UI_HARDWARE").is_some();
    let drivers: &[(_, bool)] = if hardware_first {
        &[(D3D_DRIVER_TYPE_HARDWARE, false), (D3D_DRIVER_TYPE_WARP, true)]
    } else {
        &[(D3D_DRIVER_TYPE_WARP, true), (D3D_DRIVER_TYPE_HARDWARE, false)]
    };
    for &(driver, warp) in drivers {
        let mut device = None;
        // SAFETY: out-pointer to a local.
        let r = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                // No driver worker threads for this small device: about 1 MB and two threads less (DEC-022).
                D3D11_CREATE_DEVICE_BGRA_SUPPORT
                    | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
        };
        match (r, device) {
            (Ok(()), Some(d)) => return Ok((d, warp)),
            (Err(e), _) => last = Some(e),
            _ => {}
        }
    }
    Err(last.unwrap_or_else(windows::core::Error::empty))
}

impl Gfx {
    /// The composition tree and DirectWrite only; surfaces can be created once `attach_renderer` ran.
    pub fn new(hwnd: HWND) -> Result<Gfx> {
        // SAFETY: COM calls on freshly created objects, on the UI thread.
        unsafe {
            let dcomp: IDCompositionDesktopDevice =
                DCompositionCreateDevice3(None::<&windows::core::IUnknown>)?;
            let target = dcomp.CreateTargetForHwnd(hwnd, true)?;
            let root = dcomp.CreateVisual()?;
            target.SetRoot(&root)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Gfx {
                dcomp,
                _target: target,
                root,
                dwrite,
                renderer: None,
            })
        }
    }

    /// Takes the renderer made by `create_renderer_parts`; layers get surfaces at their next `set_size`.
    pub fn attach_renderer(&mut self, parts: RendererParts) -> Result<()> {
        // SAFETY: COM call on the UI thread.
        let surfaces = unsafe { self.dcomp.CreateSurfaceFactory(&parts.d2d)? };
        let warp = parts.warp;
        self.renderer = Some(Renderer {
            _parts: parts,
            surfaces,
            warp,
        });
        Ok(())
    }

    pub fn has_renderer(&self) -> bool {
        self.renderer.is_some()
    }

    /// The interface draws with WARP (no usable hardware device).
    pub fn warp(&self) -> bool {
        self.renderer.as_ref().map(|r| r.warp).unwrap_or(false)
    }

    pub fn visual(&self) -> Result<IDCompositionVisual2> {
        // SAFETY: COM call on the UI thread.
        unsafe { self.dcomp.CreateVisual() }
    }

    pub fn commit(&self) {
        // SAFETY: COM call on the UI thread.
        let _ = unsafe { self.dcomp.Commit() };
    }

    /// Animates `visual`'s opacity from `from` to `to` in `ms` with an ease-out cubic, in the compositor
    /// (plans/02-ui.md §3.4). `ms == 0` sets it at once.
    pub fn fade(&self, visual: &IDCompositionVisual2, from: f32, to: f32, ms: u32) {
        use windows::Win32::Graphics::DirectComposition::IDCompositionVisual3;
        // SAFETY: composition calls on the UI thread.
        unsafe {
            let Ok(v3) = visual.cast::<IDCompositionVisual3>() else {
                return;
            };
            if ms == 0 {
                let _ = v3.SetOpacity2(to);
                return;
            }
            let Ok(anim) = self.dcomp.CreateAnimation() else {
                let _ = v3.SetOpacity2(to);
                return;
            };
            let d = ms as f32 / 1000.0;
            let dv = to - from;
            // value(t) = from + dv·(3u − 3u² + u³), u = t / d
            let _ = anim.AddCubic(0.0, from, 3.0 * dv / d, -3.0 * dv / (d * d), dv / (d * d * d));
            let _ = anim.End(d as f64, to);
            let _ = v3.SetOpacity(&anim);
        }
    }

    /// An ease-out cubic animation from `from` to `to` over `ms`, or None when `ms` is 0.
    fn ease_out(
        &self,
        from: f32,
        to: f32,
        ms: u32,
    ) -> Option<windows::Win32::Graphics::DirectComposition::IDCompositionAnimation> {
        if ms == 0 {
            return None;
        }
        // SAFETY: composition calls on the UI thread.
        unsafe {
            let anim = self.dcomp.CreateAnimation().ok()?;
            let d = ms as f32 / 1000.0;
            let dv = to - from;
            let _ = anim.AddCubic(0.0, from, 3.0 * dv / d, -3.0 * dv / (d * d), dv / (d * d * d));
            let _ = anim.End(d as f64, to);
            Some(anim)
        }
    }

    /// Moves `visual` along one axis from `from` to `to` (plans/02-ui.md §3.4). `ms == 0` sets it at once.
    pub fn slide(&self, visual: &IDCompositionVisual2, x_axis: bool, from: f32, to: f32, ms: u32) {
        // SAFETY: composition calls on the UI thread.
        unsafe {
            match (self.ease_out(from, to, ms), x_axis) {
                (Some(a), true) => {
                    let _ = visual.SetOffsetX(&a);
                }
                (Some(a), false) => {
                    let _ = visual.SetOffsetY(&a);
                }
                (None, true) => {
                    let _ = visual.SetOffsetX2(to);
                }
                (None, false) => {
                    let _ = visual.SetOffsetY2(to);
                }
            }
        }
    }

    /// Scales `visual` about (`cx`, `cy`) from `from` to `to`.
    pub fn scale(&self, visual: &IDCompositionVisual2, cx: f32, cy: f32, from: f32, to: f32, ms: u32) {
        // SAFETY: composition calls on the UI thread.
        unsafe {
            let Ok(t) = self.dcomp.CreateScaleTransform() else {
                return;
            };
            let _ = t.SetCenterX2(cx);
            let _ = t.SetCenterY2(cy);
            match self.ease_out(from, to, ms) {
                Some(a) => {
                    let _ = t.SetScaleX(&a);
                    let _ = t.SetScaleY(&a);
                }
                None => {
                    let _ = t.SetScaleX2(to);
                    let _ = t.SetScaleY2(to);
                }
            }
            let _ = visual.SetTransform(&t);
        }
    }

    pub fn set_opacity(&self, visual: &IDCompositionVisual2, v: f32) {
        self.fade(visual, v, v, 0);
    }

    pub fn text_format(
        &self,
        family: &str,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
    ) -> Result<IDWriteTextFormat> {
        let fam = mf_win::to_wide(family);
        // SAFETY: NUL-terminated strings alive for the call.
        unsafe {
            let f = self.dwrite.CreateTextFormat(
                windows::core::PCWSTR(fam.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size.max(1.0),
                w!("en-us"),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let sign = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            f.SetTrimming(&trimming, &sign)?;
            Ok(f)
        }
    }

    /// Width of `text` in `format`, in pixels.
    pub fn measure(&self, text: &str, format: &IDWriteTextFormat) -> f32 {
        let w: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: the slice lives for the call.
        unsafe {
            match self.dwrite.CreateTextLayout(&w, format, 100_000.0, 1000.0) {
                Ok(layout) => {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    if layout.GetMetrics(&mut m).is_ok() {
                        m.widthIncludingTrailingWhitespace
                    } else {
                        0.0
                    }
                }
                Err(_) => 0.0,
            }
        }
    }
}

impl Gfx {
    /// Height of `text` in a `format` that wraps, in lines at most `width` wide, in pixels.
    pub fn measure_lines(&self, text: &str, format: &IDWriteTextFormat, width: f32) -> f32 {
        let w: Vec<u16> = text.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: the slice lives for the call; the metrics are a local.
        let measured = unsafe {
            self.dwrite
                .CreateTextLayout(&w, format, width, 10_000.0)
                .and_then(|l| l.GetMetrics(&mut m))
        };
        if measured.is_ok() { m.height } else { 0.0 }
    }
}

/// The root's children in a fixed z-order. Every insertion names a neighbour, so DirectComposition's
/// rule for a null reference (`insertAbove = TRUE` puts the visual at the *bottom*) never applies.
#[derive(Default)]
pub struct Stack {
    children: Vec<(u32, IDCompositionVisual2)>,
}

impl Stack {
    pub fn is_attached(&self, v: &IDCompositionVisual2) -> bool {
        self.children.iter().any(|(_, c)| c == v)
    }

    /// Shows or hides `v` at depth `z` (higher is nearer the viewer).
    pub fn set(&mut self, parent: &IDCompositionVisual2, v: &IDCompositionVisual2, z: u32, on: bool) {
        let present = self.is_attached(v);
        if on == present {
            return;
        }
        // SAFETY: composition calls on the UI thread.
        unsafe {
            if !on {
                let _ = parent.RemoveVisual(v);
                self.children.retain(|(_, c)| c != v);
                return;
            }
            let below = self
                .children
                .iter()
                .filter(|(cz, _)| *cz <= z)
                .max_by_key(|(cz, _)| *cz)
                .map(|(_, c)| c.clone());
            let above = self
                .children
                .iter()
                .filter(|(cz, _)| *cz > z)
                .min_by_key(|(cz, _)| *cz)
                .map(|(_, c)| c.clone());
            let r = match (below, above) {
                (Some(b), _) => parent.AddVisual(v, true, &b),
                (None, Some(a)) => parent.AddVisual(v, false, &a),
                (None, None) => parent.AddVisual(v, true, None),
            };
            if r.is_ok() {
                self.children.push((z, v.clone()));
            }
        }
    }
}

/// A composition visual with one surface of its own size.
pub struct Layer {
    pub visual: IDCompositionVisual2,
    surface: Option<IDCompositionSurface>,
    pub w: u32,
    pub h: u32,
    pub dirty: bool,
    /// The last static offset given, so that an unchanged one does not cut a running slide short.
    offset: Option<(f32, f32)>,
}

impl Layer {
    pub fn new(gfx: &Gfx) -> Result<Layer> {
        Ok(Layer {
            visual: gfx.visual()?,
            surface: None,
            w: 0,
            h: 0,
            dirty: true,
            offset: None,
        })
    }

    /// Sizes the surface (recreated only when the size changes).
    pub fn set_size(&mut self, gfx: &Gfx, w: u32, h: u32) -> Result<()> {
        if w == self.w && h == self.h && self.surface.is_some() {
            return Ok(());
        }
        self.w = w;
        self.h = h;
        self.dirty = true;
        let Some(r) = gfx.renderer.as_ref().filter(|_| w > 0 && h > 0) else {
            // No size, or no renderer yet: the layer is drawn once both exist.
            self.surface = None;
            // SAFETY: COM call on the UI thread.
            unsafe { self.visual.SetContent(None)? };
            return Ok(());
        };
        // SAFETY: COM calls on the UI thread.
        unsafe {
            let s =
                r.surfaces
                    .CreateSurface(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)?;
            self.visual.SetContent(&s)?;
            self.surface = Some(s);
        }
        Ok(())
    }

    pub fn set_offset(&mut self, x: f32, y: f32) {
        if self.offset == Some((x, y)) {
            return;
        }
        self.offset = Some((x, y));
        // SAFETY: COM calls on the UI thread.
        unsafe {
            let _ = self.visual.SetOffsetX2(x);
            let _ = self.visual.SetOffsetY2(y);
        }
    }

    pub fn has_surface(&self) -> bool {
        self.surface.is_some()
    }

    /// Records a new size without making a surface: large layers that are often hidden (the mini player, the empty
    /// view, the audio view) get theirs from `ensure` when shown, so they cost nothing while hidden (budget B11).
    pub fn set_size_lazy(&mut self, w: u32, h: u32) {
        if (w, h) != (self.w, self.h) {
            self.w = w;
            self.h = h;
            self.dirty = true;
            self.release();
        }
    }

    /// Lets the surface go while the layer is not shown; `ensure` makes it again at the same size.
    pub fn release(&mut self) {
        if self.surface.take().is_some() {
            // SAFETY: COM call on the UI thread.
            unsafe {
                let _ = self.visual.SetContent(None);
            }
        }
    }

    /// Makes the surface if there is none (after `set_size_lazy` or `release`); it is then drawn as dirty.
    pub fn ensure(&mut self, gfx: &Gfx) -> Result<()> {
        if self.surface.is_none() && self.w > 0 && self.h > 0 {
            let (w, h) = (self.w, self.h);
            self.set_size(gfx, w, h)?;
        }
        Ok(())
    }

    /// The static offset last given (where slides end).
    pub fn offset(&self) -> (f32, f32) {
        self.offset.unwrap_or((0.0, 0.0))
    }

    /// Forgets the static offset after an animation left the visual elsewhere.
    pub fn forget_offset(&mut self) {
        self.offset = None;
    }

    /// Redraws the whole surface: clears it to transparent, then calls `f` with a context whose
    /// origin is the surface's top-left corner.
    pub fn draw(&mut self, f: impl FnOnce(&Painter)) -> Result<()> {
        let Some(surface) = &self.surface else {
            return Ok(());
        };
        self.dirty = false;
        let mut offset = POINT::default();
        // SAFETY: BeginDraw/EndDraw pairing on the UI thread; drawing is clipped to our rectangle
        // inside the atlas at `offset`.
        unsafe {
            let dc: ID2D1DeviceContext = surface.BeginDraw(None, &mut offset)?;
            dc.SetDpi(96.0, 96.0);
            dc.SetTransform(&Matrix3x2::translation(offset.x as f32, offset.y as f32));
            dc.PushAxisAlignedClip(
                &rect(0.0, 0.0, self.w as f32, self.h as f32),
                D2D1_ANTIALIAS_MODE_ALIASED,
            );
            dc.Clear(Some(&TRANSPARENT));
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let brush = dc.CreateSolidColorBrush(&Color::white(1.0).d2d(), None)?;
            let painter = Painter {
                dc: &dc,
                brush,
                origin: (offset.x as f32, offset.y as f32),
            };
            f(&painter);
            dc.PopAxisAlignedClip();
            surface.EndDraw()?;
        }
        Ok(())
    }
}

/// Drawing helpers over a Direct2D context. Some are used by the views of later milestones.
#[allow(dead_code)]
pub struct Painter<'a> {
    pub dc: &'a ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    origin: (f32, f32),
}

#[allow(dead_code)]
impl Painter<'_> {
    fn brush(&self, c: Color) -> &ID2D1SolidColorBrush {
        // SAFETY: COM call on the UI thread.
        unsafe { self.brush.SetColor(&mapped(c).d2d()) };
        &self.brush
    }

    pub fn fill(&self, r: Rect, c: Color) {
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe { self.dc.FillRectangle(&r, self.brush(c)) };
    }

    pub fn fill_round(&self, r: Rect, radius: f32, c: Color) {
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe { self.dc.FillRoundedRectangle(&rr, self.brush(c)) };
    }

    pub fn stroke_round(&self, r: Rect, radius: f32, c: Color, width: f32) {
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe { self.dc.DrawRoundedRectangle(&rr, self.brush(c), width, None) };
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, radius: f32, c: Color) {
        // High contrast: translucent discs (the play button's backing) are left out; hover shows as a ring.
        if contrast().is_some() && c.a < 0.5 && c.r + c.g + c.b > 1.5 {
            return;
        }
        let e = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
            point: windows::Foundation::Numerics::Vector2 { x: cx, y: cy },
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe { self.dc.FillEllipse(&e, self.brush(c)) };
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, radius: f32, c: Color, width: f32) {
        let e = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
            point: windows::Foundation::Numerics::Vector2 { x: cx, y: cy },
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe { self.dc.DrawEllipse(&e, self.brush(c), width, None) };
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, c: Color, width: f32) {
        use windows::Foundation::Numerics::Vector2;
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe {
            self.dc.DrawLine(
                Vector2 { x: x0, y: y0 },
                Vector2 { x: x1, y: y1 },
                self.brush(c),
                width,
                None,
            )
        };
    }

    /// Text in `r`, vertically centred, trimmed with an ellipsis.
    pub fn text(&self, s: &str, format: &IDWriteTextFormat, r: Rect, c: Color, align: DWRITE_TEXT_ALIGNMENT) {
        if s.is_empty() {
            return;
        }
        let w: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: drawing inside BeginDraw/EndDraw; the slice lives for the call.
        unsafe {
            let _ = format.SetTextAlignment(align);
            self.dc.DrawText(
                &w,
                format,
                &r,
                self.brush(c),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// One glyph of the icon font, centred in `r`.
    pub fn icon(&self, glyph: char, format: &IDWriteTextFormat, r: Rect, c: Color) {
        let mut buf = [0u16; 2];
        let w = glyph.encode_utf16(&mut buf);
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe {
            let _ =
                format.SetTextAlignment(windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER);
            self.dc.DrawText(
                w,
                format,
                &r,
                self.brush(c),
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// A vertical gradient from `top` to `bottom` filling `r`.
    pub fn vgradient(&self, r: Rect, top: Color, bottom: Color) {
        self.vgradient_stops(r, &[(0.0, top), (1.0, bottom)]);
    }

    /// A vertical gradient through `stops` (position 0..1 from the top of `r`, colour). In high contrast it
    /// becomes a solid band wherever the gradient is at least half opaque: no translucent surface is left.
    pub fn vgradient_stops(&self, r: Rect, stops: &[(f32, Color)]) {
        if contrast().is_some() {
            let h = r.bottom - r.top;
            let opaque = |p: f32| -> bool {
                let mut a = stops.first().map(|s| s.1.a).unwrap_or(0.0);
                for w in stops.windows(2) {
                    if p >= w[0].0 && p <= w[1].0 {
                        let t = if w[1].0 > w[0].0 {
                            (p - w[0].0) / (w[1].0 - w[0].0)
                        } else {
                            0.0
                        };
                        a = w[0].1.a + (w[1].1.a - w[0].1.a) * t;
                    }
                }
                a >= 0.5
            };
            let (mut y0, mut y1) = (None, 0.0f32);
            for i in 0..=64 {
                let p = i as f32 / 64.0;
                if opaque(p) {
                    y0.get_or_insert(p);
                    y1 = p;
                }
            }
            if let (Some(a), Some(c)) = (y0, stops.iter().map(|s| s.1).find(|c| c.a >= 0.5)) {
                self.fill(
                    rect(r.left, r.top + a * h, r.right - r.left, (y1 - a) * h + h / 64.0),
                    c,
                );
            }
            return;
        }
        let stops: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|(p, c)| D2D1_GRADIENT_STOP {
                position: *p,
                color: mapped(*c).d2d(),
            })
            .collect();
        // SAFETY: resources created and used inside BeginDraw/EndDraw.
        unsafe {
            let rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget = self.dc;
            if let Ok(collection) =
                rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: windows::Foundation::Numerics::Vector2 { x: r.left, y: r.top },
                    endPoint: windows::Foundation::Numerics::Vector2 {
                        x: r.left,
                        y: r.bottom,
                    },
                };
                if let Ok(b) = rt.CreateLinearGradientBrush(&props, None, &collection) {
                    self.dc.FillRectangle(&r, &b);
                }
            }
        }
    }

    /// Draws premultiplied BGRA pixels into `dest`.
    pub fn bitmap_bgra(&self, pixels: &[u8], w: u32, h: u32, stride: u32, dest: Rect, opacity: f32) {
        if let Some(bmp) = self.make_bitmap(pixels, w, h, stride) {
            // SAFETY: drawing inside BeginDraw/EndDraw.
            unsafe {
                self.dc.DrawBitmap(
                    &bmp,
                    Some(&dest),
                    opacity,
                    windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    None,
                    None,
                )
            };
        }
    }

    /// Copies premultiplied BGRA pixels (`w * 4` bytes a row) to the surface's top-left corner at their own size:
    /// no filtering, so the photo view's upload is a plain copy (plans/05-photos.md §3.4).
    pub fn bitmap_exact(&self, pixels: &[u8], w: u32, h: u32) {
        if let Some(bmp) = self.make_bitmap(pixels, w, h, w * 4) {
            // SAFETY: drawing inside BeginDraw/EndDraw.
            unsafe {
                self.dc.DrawBitmap(
                    &bmp,
                    Some(&rect(0.0, 0.0, w as f32, h as f32)),
                    1.0,
                    windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    None,
                    None,
                )
            };
        }
    }

    /// Draws premultiplied BGRA pixels (`w * 4` bytes a row) into `dest`, clipped to a rounded rectangle (a bitmap brush
    /// filling the shape): as they are when `dest` has their size, else smoothly enlarged.
    pub fn bitmap_round(&self, pixels: &[u8], w: u32, h: u32, dest: Rect, radius: f32) {
        let Some(bmp) = self.make_bitmap(pixels, w, h, w * 4) else {
            return;
        };
        let (sx, sy) = (
            (dest.right - dest.left) / w as f32,
            (dest.bottom - dest.top) / h as f32,
        );
        // SAFETY: resources created and used inside BeginDraw/EndDraw.
        unsafe {
            let rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget = self.dc;
            if let Ok(brush) = rt.CreateBitmapBrush(&bmp, None, None) {
                brush.SetTransform(&(Matrix3x2::scale(sx, sy) * Matrix3x2::translation(dest.left, dest.top)));
                let rr = D2D1_ROUNDED_RECT {
                    rect: dest,
                    radiusX: radius,
                    radiusY: radius,
                };
                self.dc.FillRoundedRectangle(&rr, &brush);
            }
        }
    }

    /// Fills `dest` with the picture scaled to cover it (cropped), Gaussian-blurred with a standard deviation
    /// of `sigma` pixels of `dest` (plans/02-ui.md §7.4).
    pub fn blurred_cover(&self, pixels: &[u8], w: u32, h: u32, dest: Rect, sigma: f32) {
        use windows::Win32::Graphics::Direct2D::Common::{
            D2D1_BORDER_MODE_HARD, D2D1_COMPOSITE_MODE_SOURCE_OVER,
        };
        use windows::Win32::Graphics::Direct2D::{
            CLSID_D2D1GaussianBlur, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE,
            D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, D2D1_INTERPOLATION_MODE_LINEAR,
            D2D1_PROPERTY_TYPE_ENUM, D2D1_PROPERTY_TYPE_FLOAT,
        };
        if w == 0 || h == 0 {
            return;
        }
        let Some(bmp) = self.make_bitmap(pixels, w, h, w * 4) else {
            return;
        };
        let (dw, dh) = (dest.right - dest.left, dest.bottom - dest.top);
        let s = (dw / w as f32).max(dh / h as f32);
        let (x, y) = (
            dest.left + (dw - w as f32 * s) / 2.0,
            dest.top + (dh - h as f32 * s) / 2.0,
        );
        // SAFETY: resources created and used inside BeginDraw/EndDraw; the transform is restored after.
        unsafe {
            let Ok(effect) = self.dc.CreateEffect(&CLSID_D2D1GaussianBlur) else {
                return;
            };
            let image: windows::Win32::Graphics::Direct2D::ID2D1Image = match bmp.cast() {
                Ok(i) => i,
                Err(_) => return,
            };
            effect.SetInput(0, &image, true);
            let _ = effect.SetValue(
                D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                D2D1_PROPERTY_TYPE_FLOAT,
                &(sigma / s).to_le_bytes(),
            );
            let _ = effect.SetValue(
                D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
                D2D1_PROPERTY_TYPE_ENUM,
                &(D2D1_BORDER_MODE_HARD.0 as u32).to_le_bytes(),
            );
            let Ok(out) = effect.GetOutput() else { return };
            self.dc.PushAxisAlignedClip(&dest, D2D1_ANTIALIAS_MODE_ALIASED);
            self.dc.SetTransform(
                &(Matrix3x2::scale(s, s) * Matrix3x2::translation(x + self.origin.0, y + self.origin.1)),
            );
            self.dc.DrawImage(
                &out,
                None,
                None,
                D2D1_INTERPOLATION_MODE_LINEAR,
                D2D1_COMPOSITE_MODE_SOURCE_OVER,
            );
            self.dc
                .SetTransform(&Matrix3x2::translation(self.origin.0, self.origin.1));
            self.dc.PopAxisAlignedClip();
        }
    }

    /// A soft shadow under a rounded rectangle: a few widening, fading outlines.
    pub fn shadow_round(&self, r: Rect, radius: f32, spread: f32) {
        let steps = 6;
        for i in (1..=steps).rev() {
            let g = spread * i as f32 / steps as f32;
            let a = 0.10 * (1.0 - i as f32 / (steps as f32 + 1.0));
            self.fill_round(
                rect(
                    r.left - g,
                    r.top - g + spread * 0.25,
                    r.right - r.left + 2.0 * g,
                    r.bottom - r.top + 2.0 * g,
                ),
                radius + g,
                Color::black(a),
            );
        }
    }

    pub fn make_bitmap(&self, pixels: &[u8], w: u32, h: u32, stride: u32) -> Option<ID2D1Bitmap1> {
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        // SAFETY: `pixels` holds `h` rows of `stride` bytes.
        unsafe {
            self.dc
                .CreateBitmap(
                    windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width: w, height: h },
                    Some(pixels.as_ptr().cast()),
                    stride,
                    &props,
                )
                .ok()
        }
    }

    /// Runs `f` with drawing clipped to `r`.
    pub fn dc_clip(&self, r: Rect, f: impl FnOnce()) {
        // SAFETY: a push/pop pair inside BeginDraw/EndDraw.
        unsafe { self.dc.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED) };
        f();
        // SAFETY: matches the push above.
        unsafe { self.dc.PopAxisAlignedClip() };
    }

    pub fn origin(&self) -> (f32, f32) {
        self.origin
    }
}
