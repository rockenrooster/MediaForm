//! Starting the engine off the UI thread (PLAN §4.2): load the DLL, create and configure the core,
//! give the render thread its handle, wait for the render context, load the first file, and hand
//! the session to the UI thread.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use mf_core::{EngineConfig, OpenMode, Player, StartError, start_core};
use mf_engine::{Handle, MpvError, loader};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::msg;

pub struct EngineReady {
    pub player: Player,
    pub rejected: Vec<(String, MpvError)>,
    pub load_ms: f64,
    pub start_ms: f64,
    pub loadfile_at: Option<Instant>,
    pub render_error: Option<String>,
}

pub type Slot = Arc<Mutex<Option<Result<EngineReady, String>>>>;

pub fn spawn(
    cfg: EngineConfig,
    files: Vec<String>,
    handle_tx: mpsc::Sender<Handle>,
    ctx_rx: mpsc::Receiver<Result<(), String>>,
    slot: Slot,
    hwnd: Arc<AtomicIsize>,
) {
    let s = slot.clone();
    let spawned = std::thread::Builder::new()
        .name("mf-engine-start".into())
        .spawn(move || {
            let result = start(cfg, files, handle_tx, ctx_rx);
            *s.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
            let h = hwnd.load(Ordering::SeqCst);
            if h != 0 {
                // SAFETY: posting to our own window.
                let _ =
                    unsafe { PostMessageW(Some(HWND(h as *mut _)), msg::ENGINE_READY, WPARAM(0), LPARAM(0)) };
            }
        });
    if spawned.is_err() {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(Err("The engine thread could not start.".into()));
    }
}

fn start(
    cfg: EngineConfig,
    files: Vec<String>,
    handle_tx: mpsc::Sender<Handle>,
    ctx_rx: mpsc::Receiver<Result<(), String>>,
) -> Result<EngineReady, String> {
    let t0 = Instant::now();
    crate::dev::mark("e.load0");
    loader::load(&[]).map_err(|e| e.to_string())?;
    crate::dev::mark("e.loaded");
    let load_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let t1 = Instant::now();
    // Development instances may ask for more of the engine's log (MEDIAFORM_DEV_ENGINE_LOG=info).
    let level = std::env::var("MEDIAFORM_DEV")
        .ok()
        .and_then(|_| std::env::var("MEDIAFORM_DEV_ENGINE_LOG").ok())
        .unwrap_or_else(|| "warn".to_string());
    let started = start_core(&cfg, Some(&level)).map_err(|e: StartError| e.to_string())?;
    let mut player = Player::new(started.handle.clone()).map_err(|e| e.to_string())?;
    crate::dev::mark("e.started");
    let start_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let _ = handle_tx.send(started.handle.clone());
    let render_error = match ctx_rx.recv_timeout(Duration::from_secs(15)) {
        Ok(Ok(())) => None,
        Ok(Err(e)) => Some(e),
        Err(_) => Some("The video renderer did not start in time.".to_string()),
    };
    let mut loadfile_at = None;
    crate::dev::mark("e.ctx");
    if !files.is_empty() {
        loadfile_at = Some(Instant::now());
        player.open(&files, OpenMode::Replace);
    }
    Ok(EngineReady {
        player,
        rejected: started.rejected,
        load_ms,
        start_ms,
        loadfile_at,
        render_error,
    })
}
