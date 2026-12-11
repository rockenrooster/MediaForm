//! The video path (plans/01-engine.md §5): a render thread owns the video D3D11 device, the engine's
//! render context and a composition swap chain. It waits for "new frame" signals from the engine and
//! for resize, visibility and quit requests from the UI thread, and never waits on the UI thread.
//! The swap chain is handed to the UI thread, which makes it a visual's content.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mf_engine::{Handle, RenderContext, Renderer};
use mf_win::d3d::{VideoDevice, create_video_device};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISwapChain1,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::Interface;

use crate::msg;

/// A swap chain sent to the UI thread.
pub struct SendSwapChain(pub IDXGISwapChain1);
// SAFETY: DXGI objects are free-threaded; the UI thread only hands it to DirectComposition.
unsafe impl Send for SendSwapChain {}

pub enum VideoEvent {
    /// The swap chain exists; make it the video visual's content.
    SwapChain {
        swapchain: SendSwapChain,
        adapter: String,
        renderer: String,
        warp: bool,
    },
    /// A frame of a new file (or after a device reset) was presented.
    FirstFrame {
        at: Instant,
    },
    /// The video device was lost and recreated (a new swap chain follows).
    DeviceLost,
    Failed(String),
}

#[derive(Default)]
struct Signals {
    update: bool,
    resize: bool,
    redraw: bool,
    quit: bool,
}

struct Shared {
    signals: Mutex<Signals>,
    cv: Condvar,
    events: Mutex<Vec<VideoEvent>>,
    hwnd: AtomicIsize,
    size: AtomicU64,
    hidden: AtomicBool,
    want_first_frame: AtomicBool,
    frames: AtomicU64,
}

impl Shared {
    fn signal(&self, f: impl FnOnce(&mut Signals)) {
        let mut s = self.signals.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s);
        self.cv.notify_one();
    }

    fn post(&self, ev: VideoEvent) {
        self.events.lock().unwrap_or_else(|e| e.into_inner()).push(ev);
        let h = self.hwnd.load(Ordering::SeqCst);
        if h != 0 {
            // SAFETY: posting to our own window from another thread is allowed.
            let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), msg::VIDEO, WPARAM(0), LPARAM(0)) };
        }
    }
}

pub struct VideoOutput {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

fn pack(w: u32, h: u32) -> u64 {
    ((w.max(1) as u64) << 32) | h.max(1) as u64
}

fn unpack(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, (v & 0xffff_ffff) as u32)
}

impl VideoOutput {
    /// Starts the render thread. It creates the device at once, then waits for the engine's handle
    /// on `handle_rx`, creates the render context, and reports on `ctx_done` so that the first file
    /// can be loaded.
    pub fn spawn(
        size: (u32, u32),
        handle_rx: mpsc::Receiver<Handle>,
        ctx_done: mpsc::Sender<Result<(), String>>,
    ) -> VideoOutput {
        let shared = Arc::new(Shared {
            signals: Mutex::new(Signals::default()),
            cv: Condvar::new(),
            events: Mutex::new(Vec::new()),
            hwnd: AtomicIsize::new(0),
            size: AtomicU64::new(pack(size.0, size.1)),
            hidden: AtomicBool::new(false),
            want_first_frame: AtomicBool::new(true),
            frames: AtomicU64::new(0),
        });
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("mf-render".into())
            .spawn(move || render_thread(s, handle_rx, ctx_done))
            .ok();
        VideoOutput { shared, thread }
    }

    pub fn set_hwnd(&self, hwnd: HWND) {
        self.shared.hwnd.store(hwnd.0 as isize, Ordering::SeqCst);
        // Events may have been queued before the window existed.
        if !self
            .shared
            .events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
        {
            // SAFETY: posting to our own window.
            let _ = unsafe { PostMessageW(Some(hwnd), msg::VIDEO, WPARAM(0), LPARAM(0)) };
        }
    }

    pub fn take_events(&self) -> Vec<VideoEvent> {
        std::mem::take(&mut *self.shared.events.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// The video area's size in physical pixels. Does not wait.
    pub fn resize(&self, w: u32, h: u32) {
        let packed = pack(w, h);
        if self.shared.size.swap(packed, Ordering::SeqCst) != packed {
            self.shared.signal(|s| s.resize = true);
        }
    }

    /// Hidden: frames are consumed without drawing (minimised, or no picture is shown).
    pub fn set_hidden(&self, hidden: bool) {
        if self.shared.hidden.swap(hidden, Ordering::SeqCst) != hidden && !hidden {
            self.shared.signal(|s| s.redraw = true);
        }
    }

    /// Report the next presented frame as a first frame (a new file started).
    pub fn expect_first_frame(&self) {
        self.shared.want_first_frame.store(true, Ordering::SeqCst);
    }

    #[allow(dead_code)] // device-loss recovery and the mini player (M5, M7.6)
    pub fn redraw(&self) {
        self.shared.signal(|s| s.redraw = true);
    }

    pub fn frames(&self) -> u64 {
        self.shared.frames.load(Ordering::SeqCst)
    }

    /// Stops the thread; the render context is freed before it returns (it must be, before the
    /// engine core is destroyed).
    pub fn shutdown(&mut self) {
        self.shared.signal(|s| s.quit = true);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for VideoOutput {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct Chain {
    swapchain: IDXGISwapChain1,
    w: u32,
    h: u32,
}

fn create_chain(dev: &VideoDevice, w: u32, h: u32) -> windows::core::Result<Chain> {
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: w.max(1),
        Height: h.max(1),
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        Stereo: false.into(),
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        // Three buffers: one on screen, one queued, one being drawn. With two, Present(1) waits for
        // a vblank whenever the next buffer is still on screen, and the engine (which waits for
        // report_swap) falls to half the frame rate on 4K60 without counting a drop (G0.3).
        BufferCount: 3,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: DXGI_ALPHA_MODE_IGNORE,
        Flags: 0,
    };
    // SAFETY: COM calls on the render thread's own device.
    unsafe {
        let dxgi: IDXGIDevice = dev.device.cast()?;
        let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
        let swapchain = factory.CreateSwapChainForComposition(&dev.device, &desc, None)?;
        Ok(Chain {
            swapchain,
            w: w.max(1),
            h: h.max(1),
        })
    }
}

fn render_thread(
    shared: Arc<Shared>,
    handle_rx: mpsc::Receiver<Handle>,
    ctx_done: mpsc::Sender<Result<(), String>>,
) {
    crate::dev::mark("v.dev0");
    let dev = match create_video_device(true) {
        Ok(d) => {
            crate::dev::mark("v.dev");
            d
        }
        Err(e) => {
            let msg = format!("The video device could not be created: {e}");
            let _ = ctx_done.send(Err(msg.clone()));
            shared.post(VideoEvent::Failed(msg));
            return;
        }
    };
    let Ok(handle) = handle_rx.recv() else { return };
    let (ctx, renderer) = match RenderContext::new_d3d11(&handle, dev.raw(), Renderer::GpuNext) {
        Ok(c) => (c, "gpu-next"),
        Err(first) => match RenderContext::new_d3d11(&handle, dev.raw(), Renderer::Gpu) {
            Ok(c) => (c, "gpu"),
            Err(second) => {
                let msg = format!("The video renderer could not start (gpu-next: {first}; gpu: {second})");
                let _ = ctx_done.send(Err(msg.clone()));
                shared.post(VideoEvent::Failed(msg));
                return;
            }
        },
    };
    drop(handle);
    crate::dev::mark("v.ctx");
    let cb = shared.clone();
    ctx.set_update_callback(move || cb.signal(|s| s.update = true));
    let _ = ctx_done.send(Ok(()));

    let (w, h) = unpack(shared.size.load(Ordering::SeqCst));
    let mut chain = match create_chain(&dev, w, h) {
        Ok(c) => c,
        Err(e) => {
            shared.post(VideoEvent::Failed(format!(
                "The video swap chain could not be created: {e}"
            )));
            return;
        }
    };
    shared.post(VideoEvent::SwapChain {
        swapchain: SendSwapChain(chain.swapchain.clone()),
        adapter: dev.adapter.clone(),
        renderer: renderer.to_string(),
        warp: dev.warp,
    });

    // The engine has given at least one frame (drawn, or consumed while hidden): a redraw has a picture to draw.
    let mut has_frame = false;
    let mut stat_at = Instant::now();
    let (mut n_update, mut n_frame, mut n_present) = (0u64, 0u64, 0u64);
    loop {
        if stat_at.elapsed() >= Duration::from_secs(5) {
            mf_core::log::info(&format!(
                "video: last 5 s: {n_update} update signals, {n_frame} new frames, {n_present} presents"
            ));
            (n_update, n_frame, n_present) = (0, 0, 0);
            stat_at = Instant::now();
        }
        let (update, resize, redraw, quit) = {
            let mut s = shared.signals.lock().unwrap_or_else(|e| e.into_inner());
            while !(s.update || s.resize || s.redraw || s.quit) {
                s = shared
                    .cv
                    .wait_timeout(s, Duration::from_secs(1))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            let r = (s.update, s.resize, s.redraw, s.quit);
            *s = Signals::default();
            r
        };
        if quit {
            break;
        }
        let mut must_draw = redraw;
        if resize {
            let (w, h) = unpack(shared.size.load(Ordering::SeqCst));
            if (w, h) != (chain.w, chain.h) {
                // SAFETY: no back-buffer reference is held between frames.
                let r = unsafe {
                    chain
                        .swapchain
                        .ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))
                };
                if r.is_ok() {
                    chain.w = w;
                    chain.h = h;
                    must_draw = true;
                }
            }
        }
        let new_frame = update && RenderContext::wants_frame(ctx.update());
        n_update += update as u64;
        n_frame += new_frame as u64;
        if !(new_frame || (must_draw && has_frame)) {
            continue;
        }
        if shared.hidden.load(Ordering::SeqCst) {
            if new_frame {
                let _ = ctx.render_skip();
                has_frame = true;
            }
            continue;
        }
        // SAFETY: the current back buffer of our own swap chain, released before Present.
        let texture: windows::core::Result<ID3D11Texture2D> = unsafe { chain.swapchain.GetBuffer(0) };
        let texture = match texture {
            Ok(t) => t,
            Err(e) => {
                mf_core::log::warn(&format!("video: GetBuffer failed: {e}"));
                continue;
            }
        };
        let rendered = ctx.render_d3d11(texture.as_raw(), new_frame);
        drop(texture);
        if let Err(e) = rendered {
            mf_core::log::warn(&format!("video: render failed: {e}"));
            continue;
        }
        // SAFETY: presenting our own swap chain on its own thread.
        let hr = unsafe { chain.swapchain.Present(1, DXGI_PRESENT(0)) };
        if hr.is_err() {
            mf_core::log::warn(&format!("video: Present returned {hr:?}"));
        }
        if hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET {
            shared.post(VideoEvent::DeviceLost);
            // ponytail: device-loss recovery (recreate device, context and swap chain) lands in M7.6.
            break;
        }
        ctx.report_swap();
        n_present += 1;
        has_frame = true;
        shared.frames.fetch_add(1, Ordering::SeqCst);
        if shared.want_first_frame.swap(false, Ordering::SeqCst) {
            shared.post(VideoEvent::FirstFrame { at: Instant::now() });
        }
    }
    drop(ctx);
    drop(chain);
}
