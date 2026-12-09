//! The video device (plans/01-engine.md §5.1) and the offscreen render target the headless checks
//! use (§5.5). The device is used only by the engine and the video swap chain or target.

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_12_0, D3D_FEATURE_LEVEL_12_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_FLAG, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
    D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11RenderTargetView,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::core::Interface;

pub struct VideoDevice {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub feature_level: D3D_FEATURE_LEVEL,
    pub adapter: String,
    pub warp: bool,
}

// SAFETY: a D3D11 device is free-threaded; the immediate context is used by one thread at a time
// (the render thread, or the engine inside a render call made by that thread).
unsafe impl Send for VideoDevice {}

impl VideoDevice {
    /// The raw `ID3D11Device*` for the engine's render context.
    pub fn raw(&self) -> *mut std::ffi::c_void {
        self.device.as_raw()
    }

    pub fn feature_level_text(&self) -> String {
        let v = self.feature_level.0 as u32;
        format!("{}_{}", v >> 12, (v >> 8) & 0xf)
    }
}

fn create(driver: D3D_DRIVER_TYPE, flags: D3D11_CREATE_DEVICE_FLAG) -> windows::core::Result<VideoDevice> {
    let levels = [
        D3D_FEATURE_LEVEL_12_1,
        D3D_FEATURE_LEVEL_12_0,
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
    ];
    let mut device = None;
    let mut context = None;
    let mut level = D3D_FEATURE_LEVEL::default();
    // SAFETY: out-pointers to locals; no adapter (the default one for HARDWARE).
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            flags,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            Some(&mut level),
            Some(&mut context),
        )?;
    }
    let device: ID3D11Device = device.ok_or_else(windows::core::Error::empty)?;
    let context = context.ok_or_else(windows::core::Error::empty)?;
    let adapter = adapter_name(&device).unwrap_or_default();
    Ok(VideoDevice {
        device,
        context,
        feature_level: level,
        adapter,
        warp: driver == D3D_DRIVER_TYPE_WARP,
    })
}

/// `MEDIAFORM_DEV_FORCE_WARP` in a development instance: behave as on a PC without a usable GPU, so that the WARP
/// fallback of plans/03-platform-release.md §12 can be exercised.
pub fn force_warp() -> bool {
    std::env::var_os("MEDIAFORM_DEV").is_some() && std::env::var_os("MEDIAFORM_DEV_FORCE_WARP").is_some()
}

/// A hardware device that supports video decoding; WARP (software) when there is none and
/// `allow_warp` is set. Not single-threaded: the engine decodes on it from its own thread.
pub fn create_video_device(allow_warp: bool) -> windows::core::Result<VideoDevice> {
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
    if allow_warp && force_warp() {
        return create(D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT);
    }
    match create(D3D_DRIVER_TYPE_HARDWARE, flags) {
        Ok(d) => Ok(d),
        Err(e) if allow_warp => create(D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT).map_err(|_| e),
        Err(e) => Err(e),
    }
}

pub fn adapter_name(device: &ID3D11Device) -> windows::core::Result<String> {
    // SAFETY: COM calls on a valid device.
    unsafe {
        let dxgi: IDXGIDevice = device.cast()?;
        let adapter = dxgi.GetAdapter()?;
        let desc = adapter.GetDesc()?;
        let len = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        Ok(String::from_utf16_lossy(&desc.Description[..len]))
    }
}

/// A BGRA render target with a staging copy for reading pixels back.
pub struct Offscreen {
    pub texture: ID3D11Texture2D,
    staging: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    pub width: u32,
    pub height: u32,
}

impl Offscreen {
    pub fn new(dev: &VideoDevice, width: u32, height: u32) -> windows::core::Result<Offscreen> {
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut texture = None;
        let mut staging = None;
        let mut rtv = None;
        // SAFETY: valid descriptors and out-pointers.
        unsafe {
            dev.device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            dev.device.CreateTexture2D(&desc, None, Some(&mut staging))?;
            let t = texture.as_ref().ok_or_else(windows::core::Error::empty)?;
            dev.device.CreateRenderTargetView(t, None, Some(&mut rtv))?;
        }
        Ok(Offscreen {
            texture: texture.ok_or_else(windows::core::Error::empty)?,
            staging: staging.ok_or_else(windows::core::Error::empty)?,
            rtv: rtv.ok_or_else(windows::core::Error::empty)?,
            width,
            height,
        })
    }

    pub fn raw(&self) -> *mut std::ffi::c_void {
        self.texture.as_raw()
    }

    /// Fills the target with one colour (so a test can tell "nothing drawn" from black video).
    pub fn clear(&self, dev: &VideoDevice, rgba: [f32; 4]) {
        // SAFETY: a valid view on this device; called from the thread that owns the context.
        unsafe { dev.context.ClearRenderTargetView(&self.rtv, &rgba) };
    }

    /// Copies the target to memory: `width * height` pixels, 4 bytes each in B, G, R, A order.
    pub fn read(&self, dev: &VideoDevice) -> windows::core::Result<Vec<u8>> {
        let row = self.width as usize * 4;
        let mut out = vec![0u8; row * self.height as usize];
        // SAFETY: the staging texture is CPU-readable; the mapped rows are `RowPitch` bytes apart
        // and at least `row` long; unmapped before returning.
        unsafe {
            dev.context.CopyResource(&self.staging, &self.texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            dev.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let src = mapped.pData as *const u8;
            for y in 0..self.height as usize {
                std::ptr::copy_nonoverlapping(
                    src.add(y * mapped.RowPitch as usize),
                    out.as_mut_ptr().add(y * row),
                    row,
                );
            }
            dev.context.Unmap(&self.staging, 0);
        }
        Ok(out)
    }
}

/// Average colour (R, G, B) of a square of `size` pixels centred on (`cx`, `cy`) in a BGRA buffer.
pub fn average_rgb(pixels: &[u8], width: u32, height: u32, cx: u32, cy: u32, size: u32) -> [f64; 3] {
    let half = size / 2;
    let (x0, x1) = (cx.saturating_sub(half), (cx + half).min(width.saturating_sub(1)));
    let (y0, y1) = (cy.saturating_sub(half), (cy + half).min(height.saturating_sub(1)));
    let mut sum = [0f64; 3];
    let mut n = 0f64;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let i = (y as usize * width as usize + x as usize) * 4;
            if i + 2 < pixels.len() {
                sum[0] += pixels[i + 2] as f64;
                sum[1] += pixels[i + 1] as f64;
                sum[2] += pixels[i] as f64;
                n += 1.0;
            }
        }
    }
    if n == 0.0 {
        [0.0; 3]
    } else {
        [sum[0] / n, sum[1] / n, sum[2] / n]
    }
}
