//! `mfcheck play <file> [--seconds N] [--hw|--sw]`: plays a file in real time through the offscreen
//! video path and reports frames rendered and the engine's frame counters.

use std::path::Path;
use std::time::{Duration, Instant};

use mf_core::{EngineConfig, start_core};
use mf_engine::{Event, Renderer, loader};

use crate::offscreen::OffscreenRenderer;
use crate::util;

pub fn run(file: &Path, seconds: f64, hw: bool, size: (u32, u32)) -> i32 {
    if let Err(e) = loader::load(&[]) {
        eprintln!("{e}");
        return 1;
    }
    let mut cfg = EngineConfig::new(
        util::scratch("play-watch-later"),
        util::scratch("play-shader-cache"),
        util::scratch("play-shots"),
    );
    cfg.hwdec = hw;
    cfg.resume = false;
    // Checks never play through the speakers (owner request, DEC-023).
    cfg.extra.push(("ao".into(), "null".into()));
    cfg.queue_folder = false;
    let started = match start_core(&cfg, None) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let h = started.handle.clone();
    let renderer = match OffscreenRenderer::start(&h, size.0, size.1, Renderer::GpuNext) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let _ = h.command(&["loadfile", &util::path_str(file)]);
    let t0 = Instant::now();
    let mut ended = false;
    while t0.elapsed().as_secs_f64() < seconds && !ended {
        if let Some(Event::EndFile { .. }) = h.wait_event(0.1) {
            ended = true;
        }
    }
    let elapsed = t0.elapsed().as_secs_f64();
    let frames = renderer.frames();
    let mut line = format!(
        "played {elapsed:.1}s, rendered {frames} frames ({:.1}/s)",
        frames as f64 / elapsed
    );
    for p in [
        "time-pos",
        "hwdec-current",
        "frame-drop-count",
        "decoder-frame-drop-count",
        "vo-delayed-frame-count",
        "estimated-vf-fps",
        "video-params/pixelformat",
        "video-params/hw-pixelformat",
    ] {
        if let Ok(v) = h.get_property_string(p) {
            line.push_str(&format!(" {p}={v}"));
        }
    }
    println!("{line}");
    drop(renderer);
    std::thread::sleep(Duration::from_millis(10));
    0
}
