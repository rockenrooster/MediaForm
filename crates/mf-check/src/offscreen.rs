//! The video path without a window (plans/01-engine.md §5.5): a render thread with its own D3D11
//! device draws every frame into an offscreen texture, and pixels are read back on request. It uses
//! the same `mf_engine::RenderContext` calls as the app's render thread.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::Instant;

use mf_engine::{Handle, RenderContext, Renderer};
use mf_win::d3d::{Offscreen, create_video_device};

#[derive(Default)]
struct Signals {
    update: bool,
    capture: Option<mpsc::Sender<Result<Vec<u8>, String>>>,
    quit: bool,
}

type Shared = Arc<(Mutex<Signals>, Condvar)>;

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub adapter: String,
    pub feature_level: String,
    pub warp: bool,
    pub renderer: String,
    pub device_ms: f64,
    pub context_ms: f64,
}

pub struct OffscreenRenderer {
    shared: Shared,
    thread: Option<JoinHandle<()>>,
    frames: Arc<AtomicU64>,
    first_frame: Arc<Mutex<Option<Instant>>>,
    pub info: DeviceInfo,
    pub width: u32,
    pub height: u32,
}

impl OffscreenRenderer {
    /// Starts the render thread and creates the render context (before any file is loaded).
    pub fn start(
        handle: &Handle,
        width: u32,
        height: u32,
        renderer: Renderer,
    ) -> Result<OffscreenRenderer, String> {
        let shared: Shared = Arc::new((Mutex::new(Signals::default()), Condvar::new()));
        let frames = Arc::new(AtomicU64::new(0));
        let first_frame = Arc::new(Mutex::new(None));
        let (init_tx, init_rx) = mpsc::channel::<Result<DeviceInfo, String>>();
        let handle = handle.clone();
        let (s, f, ff) = (shared.clone(), frames.clone(), first_frame.clone());
        let thread = std::thread::Builder::new()
            .name("mf-offscreen-render".into())
            .spawn(move || render_thread(handle, width, height, renderer, s, f, ff, init_tx))
            .map_err(|e| e.to_string())?;
        let info = init_rx
            .recv()
            .map_err(|_| "the render thread ended during set-up".to_string())??;
        Ok(OffscreenRenderer {
            shared,
            thread: Some(thread),
            frames,
            first_frame,
            info,
            width,
            height,
        })
    }

    pub fn frames(&self) -> u64 {
        self.frames.load(Ordering::SeqCst)
    }

    pub fn first_frame_at(&self) -> Option<Instant> {
        *self.first_frame.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn reset_first_frame(&self) {
        *self.first_frame.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Renders the current frame again and returns its pixels (BGRA, `width * height * 4`).
    pub fn capture(&self) -> Result<Vec<u8>, String> {
        let (tx, rx) = mpsc::channel();
        {
            let (m, cv) = &*self.shared;
            let mut s = m.lock().unwrap_or_else(|e| e.into_inner());
            s.capture = Some(tx);
            cv.notify_one();
        }
        rx.recv_timeout(std::time::Duration::from_secs(10))
            .map_err(|_| "capture timed out".to_string())?
    }
}

impl Drop for OffscreenRenderer {
    fn drop(&mut self) {
        {
            let (m, cv) = &*self.shared;
            m.lock().unwrap_or_else(|e| e.into_inner()).quit = true;
            cv.notify_one();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn render_thread(
    handle: Handle,
    width: u32,
    height: u32,
    renderer: Renderer,
    shared: Shared,
    frames: Arc<AtomicU64>,
    first_frame: Arc<Mutex<Option<Instant>>>,
    init_tx: mpsc::Sender<Result<DeviceInfo, String>>,
) {
    let t0 = Instant::now();
    let dev = match create_video_device(true) {
        Ok(d) => d,
        Err(e) => {
            let _ = init_tx.send(Err(format!("D3D11 device: {e}")));
            return;
        }
    };
    let device_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let target = match Offscreen::new(&dev, width, height) {
        Ok(t) => t,
        Err(e) => {
            let _ = init_tx.send(Err(format!("offscreen target: {e}")));
            return;
        }
    };
    // Magenta, so a capture taken before anything was drawn is recognisable.
    target.clear(&dev, [1.0, 0.0, 1.0, 1.0]);
    let t1 = Instant::now();
    let (ctx, renderer_name) = match RenderContext::new_d3d11(&handle, dev.raw(), renderer) {
        Ok(c) => (c, renderer),
        Err(e) if renderer == Renderer::GpuNext => {
            match RenderContext::new_d3d11(&handle, dev.raw(), Renderer::Gpu) {
                Ok(c) => (c, Renderer::Gpu),
                Err(e2) => {
                    let _ = init_tx.send(Err(format!("render context: gpu-next {e}; gpu {e2}")));
                    return;
                }
            }
        }
        Err(e) => {
            let _ = init_tx.send(Err(format!("render context: {e}")));
            return;
        }
    };
    let context_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let cb_shared = shared.clone();
    ctx.set_update_callback(move || {
        let (m, cv) = &*cb_shared;
        m.lock().unwrap_or_else(|e| e.into_inner()).update = true;
        cv.notify_one();
    });
    let _ = init_tx.send(Ok(DeviceInfo {
        adapter: dev.adapter.clone(),
        feature_level: dev.feature_level_text(),
        warp: dev.warp,
        renderer: match renderer_name {
            Renderer::GpuNext => "gpu-next".into(),
            Renderer::Gpu => "gpu".into(),
            Renderer::Auto => "auto".into(),
        },
        device_ms,
        context_ms,
    }));

    loop {
        let (update, capture, quit) = {
            let (m, cv) = &*shared;
            let mut s = m.lock().unwrap_or_else(|e| e.into_inner());
            while !s.update && s.capture.is_none() && !s.quit {
                s = cv.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            let r = (s.update, s.capture.take(), s.quit);
            s.update = false;
            r
        };
        if quit {
            if let Some(reply) = capture {
                let _ = reply.send(Err("renderer stopped".into()));
            }
            break;
        }
        if update && RenderContext::wants_frame(ctx.update()) && ctx.render_d3d11(target.raw(), true).is_ok()
        {
            ctx.report_swap();
            frames.fetch_add(1, Ordering::SeqCst);
            let mut ff = first_frame.lock().unwrap_or_else(|e| e.into_inner());
            if ff.is_none() {
                *ff = Some(Instant::now());
            }
        }
        if let Some(reply) = capture {
            let result = ctx
                .render_d3d11(target.raw(), false)
                .map_err(|e| e.to_string())
                .and_then(|_| target.read(&dev).map_err(|e| e.to_string()));
            let _ = reply.send(result);
        }
    }
    drop(ctx);
}
