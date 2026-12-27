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
    /// The engine has the first picture of the file of this number (`VideoOutput::file`), whether or not it shows.
    Picture(u64),
    /// A frame of a new file (or after a device reset) was presented.
    FirstFrame {
        at: Instant,
    },
    /// The video device was lost (a driver restart); the render thread is making it again, and the engine has
    /// stopped the video of the file that was playing.
    DeviceLost,
    /// A new device, context and swap chain (the swap chain came just before): the video can be started again.
    Recovered,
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
    /// How many files have started, and the last one whose first picture was reported.
    file: AtomicU64,
    pictured: AtomicU64,
    /// The new pictures the engine has given, shown or not (`next_is_new`).
    pictures: AtomicU64,
    /// When a file started (`draw`, while nothing shows).
    file_started: Mutex<Instant>,
    frames: AtomicU64,
    /// Development instances: act on the next pass as if the device had been lost.
    lose: AtomicBool,
    recoveries: AtomicU64,
    frames_at_recovery: AtomicU64,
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
            file: AtomicU64::new(0),
            pictured: AtomicU64::new(u64::MAX),
            pictures: AtomicU64::new(0),
            file_started: Mutex::new(Instant::now()),
            frames: AtomicU64::new(0),
            lose: AtomicBool::new(false),
            recoveries: AtomicU64::new(0),
            frames_at_recovery: AtomicU64::new(0),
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

    /// Hidden: frames are consumed without drawing (minimised, or no picture is shown). Returns whether that is new.
    pub fn set_hidden(&self, hidden: bool) -> bool {
        let new = self.shared.hidden.swap(hidden, Ordering::SeqCst) != hidden;
        if new && !hidden {
            self.shared.signal(|s| s.redraw = true);
        }
        new
    }

    /// Report the next presented frame as a first frame (a new file started), and the engine's next picture, also if
    /// nothing shows.
    pub fn expect_first_frame(&self) {
        self.shared.want_first_frame.store(true, Ordering::SeqCst);
        self.shared.file.fetch_add(1, Ordering::SeqCst);
        *self.shared.file_started.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }

    #[allow(dead_code)] // device-loss recovery and the mini player (M5, M7.6)
    pub fn redraw(&self) {
        self.shared.signal(|s| s.redraw = true);
    }

    /// The file that started last, counted by `expect_first_frame`.
    pub fn file(&self) -> u64 {
        self.shared.file.load(Ordering::SeqCst)
    }

    pub fn pictures(&self) -> u64 {
        self.shared.pictures.load(Ordering::SeqCst)
    }

    pub fn frames(&self) -> u64 {
        self.shared.frames.load(Ordering::SeqCst)
    }

    /// Development instances: the render thread acts as if the graphics driver had restarted (tests/ui/49).
    pub fn simulate_device_loss(&self) {
        self.shared.lose.store(true, Ordering::SeqCst);
        self.shared.signal(|s| s.redraw = true);
    }

    /// Device losses recovered from, and frames presented since the last one.
    pub fn recoveries(&self) -> (u64, u64) {
        let frames = self.frames();
        let at = self.shared.frames_at_recovery.load(Ordering::SeqCst);
        (
            self.shared.recoveries.load(Ordering::SeqCst),
            frames.saturating_sub(at),
        )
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

/// The engine's render context on `dev`: gpu-next, else gpu.
fn make_context(handle: &Handle, dev: &VideoDevice) -> Result<(RenderContext, &'static str), String> {
    match RenderContext::new_d3d11(handle, dev.raw(), Renderer::GpuNext) {
        Ok(c) => Ok((c, "gpu-next")),
        Err(first) => match RenderContext::new_d3d11(handle, dev.raw(), Renderer::Gpu) {
            Ok(c) => Ok((c, "gpu")),
            Err(second) => Err(format!(
                "The video renderer could not start (gpu-next: {first}; gpu: {second})"
            )),
        },
    }
}

/// The engine's "new frame" signal wakes the render loop.
fn watch(shared: &Arc<Shared>, ctx: &RenderContext) {
    let cb = shared.clone();
    ctx.set_update_callback(move || cb.signal(|s| s.update = true));
}

/// Everything that lives on the video device, rebuilt together after a device loss. Fields drop in order: the
/// engine's context (which frees its own objects on the device) before the swap chain and the device.
struct Gpu {
    ctx: RenderContext,
    chain: Chain,
    dev: VideoDevice,
}

impl Gpu {
    /// The swap chain for an engine context on `dev` (its update callback already set); it goes to the UI thread.
    fn finish(
        shared: &Arc<Shared>,
        dev: VideoDevice,
        ctx: RenderContext,
        renderer: &str,
    ) -> Result<Gpu, String> {
        let (w, h) = unpack(shared.size.load(Ordering::SeqCst));
        let chain = create_chain(&dev, w, h)
            .map_err(|e| format!("The video swap chain could not be created: {e}"))?;
        shared.post(VideoEvent::SwapChain {
            swapchain: SendSwapChain(chain.swapchain.clone()),
            adapter: dev.adapter.clone(),
            renderer: renderer.to_string(),
            warp: dev.warp,
        });
        Ok(Gpu { ctx, chain, dev })
    }
}

/// The device was removed or reset (a driver restart or update, a GPU fault): its swap chain and the engine's
/// context on it are dead.
fn removed(dev: &VideoDevice) -> bool {
    // SAFETY: a plain query on our own device.
    unsafe { dev.device.GetDeviceRemovedReason() }.is_err()
}

/// Waits up to `d` for the UI thread to ask the render thread to quit, leaving other signals as they are.
fn quit_within(shared: &Shared, d: Duration) -> bool {
    let s = shared.signals.lock().unwrap_or_else(|e| e.into_inner());
    let (s, _) = shared
        .cv
        .wait_timeout_while(s, d, |s| !s.quit)
        .unwrap_or_else(|e| e.into_inner());
    s.quit
}

/// After a device loss (plans/01-engine.md §5.3): a new device, engine context and swap chain. A driver that is
/// restarting refuses a hardware device for a few seconds, so one is asked for every 250 ms for 10 s before WARP is
/// accepted. `None`: the UI thread asked to quit, or nothing could be made (the UI thread was told why).
fn rebuild(shared: &Arc<Shared>, handle: &Handle) -> Option<Gpu> {
    let t0 = Instant::now();
    loop {
        let warp_ok = t0.elapsed() >= Duration::from_secs(10);
        let attempt = create_video_device(warp_ok)
            .map_err(|e| format!("The video device could not be created: {e}"))
            .and_then(|dev| {
                let (ctx, renderer) = make_context(handle, &dev)?;
                watch(shared, &ctx);
                Gpu::finish(shared, dev, ctx, renderer)
            });
        match attempt {
            Ok(gpu) => {
                mf_core::log::info(&format!(
                    "video: device rebuilt in {:.0} ms",
                    t0.elapsed().as_secs_f64() * 1000.0
                ));
                return Some(gpu);
            }
            Err(e) if warp_ok => {
                mf_core::log::error(&e);
                shared.post(VideoEvent::Failed(e));
                return None;
            }
            Err(_) => {}
        }
        if quit_within(shared, Duration::from_millis(250)) {
            return None;
        }
    }
}

enum Step {
    /// Nothing to draw, or a frame consumed or drawn without a present to count.
    Idle,
    Presented,
    Lost,
}

/// One pass of the render loop: resize, then draw and present a new frame or a redraw.
fn draw(
    shared: &Shared,
    gpu: &mut Gpu,
    update: bool,
    resize: bool,
    redraw: bool,
    has_frame: &mut bool,
    hidden_at: &mut Option<Instant>,
) -> (Step, bool) {
    let mut must_draw = redraw;
    if resize {
        let (w, h) = unpack(shared.size.load(Ordering::SeqCst));
        if (w, h) != (gpu.chain.w, gpu.chain.h) {
            // SAFETY: no back-buffer reference is held between frames.
            let r = unsafe {
                gpu.chain
                    .swapchain
                    .ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))
            };
            match r {
                Ok(()) => {
                    gpu.chain.w = w;
                    gpu.chain.h = h;
                    must_draw = true;
                }
                Err(_) if removed(&gpu.dev) => return (Step::Lost, false),
                Err(_) => {}
            }
        }
    }
    let new_frame = update && RenderContext::wants_frame(gpu.ctx.update());
    let picture = new_frame && gpu.ctx.next_is_new();
    // The file it is of: the engine holds a picture back until its time, and the next file may start meanwhile.
    let file = shared.file.load(Ordering::SeqCst);
    let taken = || {
        if picture {
            shared.pictures.fetch_add(1, Ordering::SeqCst);
            if shared.pictured.swap(file, Ordering::SeqCst) != file {
                shared.post(VideoEvent::Picture(file));
            }
        }
    };
    if !(new_frame || (must_draw && *has_frame)) {
        return (Step::Idle, new_frame);
    }
    if shared.hidden.load(Ordering::SeqCst) {
        if new_frame {
            let _ = gpu.ctx.render_skip();
            // The engine waits 200 ms for each frame to be shown, and a file's sound waits with its first ones: in a file's
            // first second they are as good as shown. After that the wait is welcome: it leaves most frames of a film out
            // while nobody sees them. The news of a new file may come later than its frame, but that comes after a pause.
            let now = Instant::now();
            let mut started = shared.file_started.lock().unwrap_or_else(|e| e.into_inner());
            if hidden_at
                .replace(now)
                .is_none_or(|t| now - t > Duration::from_millis(400))
            {
                *started = now;
            }
            if now.saturating_duration_since(*started) < Duration::from_secs(1) {
                gpu.ctx.report_swap();
            }
            *has_frame = true;
            taken();
        }
        return (Step::Idle, new_frame);
    }
    // SAFETY: the current back buffer of our own swap chain, released before Present.
    let texture: windows::core::Result<ID3D11Texture2D> = unsafe { gpu.chain.swapchain.GetBuffer(0) };
    let texture = match texture {
        Ok(t) => t,
        Err(_) if removed(&gpu.dev) => return (Step::Lost, new_frame),
        Err(e) => {
            mf_core::log::warn(&format!("video: GetBuffer failed: {e}"));
            return (Step::Idle, new_frame);
        }
    };
    let rendered = gpu.ctx.render_d3d11(texture.as_raw(), new_frame);
    drop(texture);
    taken();
    if let Err(e) = rendered {
        if removed(&gpu.dev) {
            return (Step::Lost, new_frame);
        }
        mf_core::log::warn(&format!("video: render failed: {e}"));
        return (Step::Idle, new_frame);
    }
    // SAFETY: presenting our own swap chain on its own thread.
    let hr = unsafe { gpu.chain.swapchain.Present(1, DXGI_PRESENT(0)) };
    if hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET || (hr.is_err() && removed(&gpu.dev))
    {
        return (Step::Lost, new_frame);
    }
    if hr.is_err() {
        mf_core::log::warn(&format!("video: Present returned {hr:?}"));
    }
    gpu.ctx.report_swap();
    *has_frame = true;
    (Step::Presented, new_frame)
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
    // Kept for the life of the thread: a context made again after a device loss needs it. Declared before the
    // device's objects, so they are dropped (the context freed) first.
    let Ok(handle) = handle_rx.recv() else { return };
    let (ctx, renderer) = match make_context(&handle, &dev) {
        Ok(c) => c,
        Err(msg) => {
            let _ = ctx_done.send(Err(msg.clone()));
            shared.post(VideoEvent::Failed(msg));
            return;
        }
    };
    crate::dev::mark("v.ctx");
    // The first file is loaded as soon as the context exists; the swap chain follows.
    watch(&shared, &ctx);
    let _ = ctx_done.send(Ok(()));
    let mut gpu = match Gpu::finish(&shared, dev, ctx, renderer) {
        Ok(g) => g,
        Err(msg) => {
            shared.post(VideoEvent::Failed(msg));
            return;
        }
    };

    // The engine has given at least one frame (drawn, or consumed while hidden): a redraw has a picture to draw.
    let mut has_frame = false;
    let mut stat_at = Instant::now();
    let (mut n_update, mut n_frame, mut n_present) = (0u64, 0u64, 0u64);
    // When the last frame was consumed without being shown.
    let mut hidden_at = None;
    // While the window is hidden frames are consumed and not shown: said once, not every 5 s.
    let mut hidden = false;
    loop {
        if stat_at.elapsed() >= Duration::from_secs(5) {
            // Only when frames went unseen. A line every 5 s, all well, was half of a real log (4,682 lines in eleven
            // days), and woke the disk each time.
            let unseen = n_frame > n_present + 2;
            if unseen && !(hidden && n_present == 0) {
                mf_core::log::info(&format!(
                    "video: last 5 s: {n_update} update signals, {n_frame} new frames, {n_present} presents"
                ));
            }
            hidden = unseen && n_present == 0;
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
        n_update += update as u64;
        // Development instances: a driver restart on request (tests/ui/49).
        let step = if shared.lose.swap(false, Ordering::SeqCst) {
            Step::Lost
        } else {
            let (step, new_frame) = draw(
                &shared,
                &mut gpu,
                update,
                resize,
                redraw,
                &mut has_frame,
                &mut hidden_at,
            );
            n_frame += new_frame as u64;
            step
        };
        match step {
            Step::Idle => {}
            Step::Presented => {
                n_present += 1;
                shared.frames.fetch_add(1, Ordering::SeqCst);
                if shared.want_first_frame.swap(false, Ordering::SeqCst) {
                    shared.post(VideoEvent::FirstFrame { at: Instant::now() });
                }
            }
            Step::Lost => {
                mf_core::log::warn("video: the device was lost; making it again");
                // Freeing the engine's context stops the video of the file that plays; the UI thread opens it again
                // where it was once the new device is ready.
                shared.post(VideoEvent::DeviceLost);
                drop(gpu);
                match rebuild(&shared, &handle) {
                    Some(g) => gpu = g,
                    None => return,
                }
                has_frame = false;
                shared
                    .frames_at_recovery
                    .store(shared.frames.load(Ordering::SeqCst), Ordering::SeqCst);
                shared.recoveries.fetch_add(1, Ordering::SeqCst);
                shared.want_first_frame.store(true, Ordering::SeqCst);
                shared.post(VideoEvent::Recovered);
            }
        }
    }
}
