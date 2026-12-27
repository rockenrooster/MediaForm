//! Seek-bar thumbnails (plans/02-ui.md §10, plans/01-engine.md §10): a second core in this process with a
//! software render context, made the first time the seek bar is hovered over a local, seekable video and
//! dropped 5 s after the pointer leaves the bar or when the file changes. The UI thread only publishes the
//! newest hover time and takes the newest picture; requests are never queued.

use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use mf_core::{EngineConfig, start_core};
use mf_engine::{Event, RenderContext};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::msg;

/// A thumbnail in BGRA with opaque alpha, `w * 4` bytes per row.
pub struct Thumb {
    pub w: u32,
    pub h: u32,
    pub time: f64,
    pub bgra: Vec<u8>,
}

#[derive(Default)]
struct Shared {
    want: Option<f64>,
    quit: bool,
    update: bool,
    result: Option<Thumb>,
}

type Sync = Arc<(Mutex<Shared>, Condvar)>;

pub struct Thumbs {
    sync: Sync,
    thread: Option<JoinHandle<()>>,
    pub file: String,
}

/// 64-byte aligned storage for the software render target.
#[repr(C, align(64))]
#[derive(Clone, Copy)]
struct Line([u8; 64]);

const MPV_RENDER_UPDATE_FRAME: u64 = 1;

impl Thumbs {
    /// Starts the worker for `file` at `size` (even width and height, from the aspect the video is stored in), which is
    /// shown turned clockwise by `turn` degrees.
    pub fn start(file: &str, size: (u32, u32), turn: i64, hwnd: HWND) -> Thumbs {
        let sync: Sync = Arc::new((Mutex::new(Shared::default()), Condvar::new()));
        let (s, f, h) = (sync.clone(), file.to_string(), hwnd.0 as isize);
        let thread = std::thread::Builder::new()
            .name("mf-thumbs".into())
            .spawn(move || worker(&f, size, turn, s, h))
            .ok();
        Thumbs {
            sync,
            thread,
            file: file.to_string(),
        }
    }

    /// Asks for the picture at `t` seconds (only the newest request matters).
    pub fn request(&self, t: f64) {
        let (m, cv) = &*self.sync;
        m.lock().unwrap_or_else(|e| e.into_inner()).want = Some(t);
        cv.notify_all();
    }

    pub fn take(&self) -> Option<Thumb> {
        self.sync
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .result
            .take()
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        let (m, cv) = &*self.sync;
        m.lock().unwrap_or_else(|e| e.into_inner()).quit = true;
        cv.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn worker(file: &str, size: (u32, u32), turn: i64, sync: Sync, hwnd: isize) {
    let scratch = std::env::temp_dir();
    let mut cfg = EngineConfig::new(scratch.clone(), scratch.clone(), scratch);
    cfg.hwdec = false;
    cfg.resume = false;
    cfg.queue_folder = false;
    cfg.sub_auto = false;
    cfg.subs_automatic = false;
    for (k, v) in [
        ("aid", "no"),
        ("ao", "null"),
        ("pause", "yes"),
        ("hr-seek", "no"),
        ("cache", "no"),
        ("demuxer-readahead-secs", "0"),
        ("vd-lavc-skipframe", "nonkey"),
        ("vd-lavc-fast", "yes"),
        ("sws-fast", "yes"),
        ("audio-display", "no"),
    ] {
        cfg.extra.push((k.to_string(), v.to_string()));
    }
    let Ok(started) = start_core(&cfg, None) else {
        mf_core::log::warn("thumbnails: the second engine could not start");
        return;
    };
    let h = started.handle;
    // The render context exists before the first loadfile and goes before the core (plans/01-engine.md §11).
    let Ok(ctx) = RenderContext::new_sw(&h) else {
        mf_core::log::warn("thumbnails: no software render context");
        return;
    };
    {
        let s = sync.clone();
        ctx.set_update_callback(move || {
            let (m, cv) = &*s;
            m.lock().unwrap_or_else(|e| e.into_inner()).update = true;
            cv.notify_all();
        });
    }
    if h.command(&["loadfile", file]).is_err() {
        return;
    }
    let (w, ht) = (size.0.max(2) & !1, size.1.max(2) & !1);
    let stride = (w as usize * 4).div_ceil(64) * 64;
    let mut store = vec![Line([0; 64]); stride * ht as usize / 64 + 1];
    let (mut loaded, mut outstanding, mut sent): (bool, bool, Option<f64>) = (false, false, None);
    loop {
        let (want, update) = {
            let (m, cv) = &*sync;
            let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
            if !g.quit && !g.update && (g.want == sent || outstanding || !loaded) {
                g = cv
                    .wait_timeout(g, Duration::from_millis(30))
                    .map(|r| r.0)
                    .unwrap_or_else(|e| e.into_inner().0);
            }
            if g.quit {
                break;
            }
            (g.want, std::mem::take(&mut g.update))
        };
        while let Some(ev) = h.wait_event(0.0) {
            match ev {
                Event::FileLoaded => loaded = true,
                Event::PlaybackRestart => outstanding = false,
                Event::EndFile { .. } if !loaded => return,
                _ => {}
            }
        }
        if loaded && !outstanding && want.is_some() && want != sent {
            let t = format!("{:.3}", want.unwrap_or(0.0).max(0.0));
            if h.command_async(0, &["seek", &t, "absolute+keyframes"]).is_ok() {
                outstanding = true;
                sent = want;
            }
        }
        if update && ctx.update() & MPV_RENDER_UPDATE_FRAME != 0 {
            // SAFETY: `store` is plain bytes, 64-byte aligned, at least `stride * ht` long.
            let pixels =
                unsafe { std::slice::from_raw_parts_mut(store.as_mut_ptr() as *mut u8, store.len() * 64) };
            if ctx.render_sw(w as i32, ht as i32, "bgr0", stride, pixels).is_ok() {
                let mut bgra = Vec::with_capacity((w * ht * 4) as usize);
                for row in 0..ht as usize {
                    bgra.extend_from_slice(&pixels[row * stride..row * stride + w as usize * 4]);
                }
                for a in bgra.iter_mut().skip(3).step_by(4) {
                    *a = 255;
                }
                let (w, h, bgra) = crate::photos::turned(bgra, w, ht, turn);
                sync.0.lock().unwrap_or_else(|e| e.into_inner()).result = Some(Thumb {
                    w,
                    h,
                    time: sent.unwrap_or(0.0),
                    bgra,
                });
                // SAFETY: posting to our own window.
                let _ = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), msg::THUMB, WPARAM(0), LPARAM(0)) };
            }
        }
    }
    drop(ctx);
    drop(h);
}
