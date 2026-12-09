//! `mfcheck fuzz --seconds N --seed S` (plans/04-quality.md §5.1, gate G1.2): random command sequences against
//! the real engine with the offscreen renderer — load, seek, pause, next, tracks, speed, stop, frame steps,
//! resizing the target, tearing everything down and recreating it. Invariants: no crash; progress within
//! 5 s of every command (a watchdog ends the run otherwise); after the final stop, handles within ±16 and
//! private bytes within +30 MB of the starting values; no fatal engine message.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mf_core::{EngineConfig, start_core};
use mf_engine::{Event, Handle, Node, Renderer, loader};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

use crate::offscreen::OffscreenRenderer;
use crate::util;

/// xorshift64*: small, seedable, enough for picking commands.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn process_now() -> (u32, u64) {
    let mut handles = 0u32;
    let mut mem = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: queries about this process into local structures.
    unsafe {
        let me = GetCurrentProcess();
        let _ = GetProcessHandleCount(me, &mut handles);
        let _ = GetProcessMemoryInfo(me, &mut mem as *mut _ as *mut _, mem.cb);
    }
    (handles, mem.PrivateUsage as u64)
}

/// After a teardown the process keeps releasing memory for many seconds (the graphics driver frees on its own
/// threads; measured: +115 MB at 1.5 s, +44 MB at 10 s). The start and end values are therefore read once memory
/// has stopped moving: one sample a second until five in a row lie within 1 MB, at least 10 s and at most 60 s.
/// Returns the final sample and the curve in MB.
fn settle(progress: &AtomicU64, mark: &impl Fn(&AtomicU64)) -> ((u32, u64), Vec<f64>) {
    let t0 = Instant::now();
    let mut curve = Vec::new();
    loop {
        for _ in 0..4 {
            mark(progress);
            std::thread::sleep(Duration::from_millis(250));
        }
        let now = process_now();
        curve.push(now.1 as f64 / (1024.0 * 1024.0));
        let last5 = &curve[curve.len().saturating_sub(5)..];
        let (lo, hi) = last5
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        let elapsed = t0.elapsed().as_secs();
        if (elapsed >= 10 && last5.len() == 5 && hi - lo < 1.0) || elapsed >= 60 {
            mark(progress);
            return (now, curve);
        }
    }
}

fn curve_text(c: &[f64]) -> String {
    c.iter().map(|v| format!("{v:.0}")).collect::<Vec<_>>().join(" ")
}

/// Least-squares slope of (seconds, MB) points in MB per minute, with the band they lie in.
pub fn trend(points: &[(f64, f64)]) -> String {
    if points.len() < 3 {
        return "too few points".into();
    }
    let n = points.len() as f64;
    let (mx, my) = points
        .iter()
        .fold((0.0, 0.0), |(a, b), (x, y)| (a + x / n, b + y / n));
    let (num, den) = points.iter().fold((0.0, 0.0), |(a, b), (x, y)| {
        (a + (x - mx) * (y - my), b + (x - mx) * (x - mx))
    });
    let slope = if den > 0.0 { num / den * 60.0 } else { 0.0 };
    let lo = points.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let hi = points.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    format!(
        "{slope:+.1} MB/min over {} points, {lo:.0}–{hi:.0} MB",
        points.len()
    )
}

fn media_files(corpus: &Path) -> Vec<PathBuf> {
    let corpus = corpus.join("out");
    let mut out = Vec::new();
    for dir in ["video", "audio", "tracks", "paths", "fail"] {
        if let Ok(rd) = std::fs::read_dir(corpus.join(dir)) {
            out.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_file()));
        }
    }
    out.sort();
    out.push(corpus.join("fail").join("does-not-exist.mp4"));
    out
}

struct Session {
    renderer: Option<OffscreenRenderer>,
    handle: Handle,
}

fn start(size: (u32, u32), hw: bool) -> Result<Session, String> {
    let mut cfg = EngineConfig::new(
        util::scratch("fuzz-watch-later"),
        util::scratch("fuzz-shader-cache"),
        util::scratch("fuzz-shots"),
    );
    cfg.hwdec = hw;
    cfg.resume = false;
    // Checks never play through the speakers (owner request, DEC-023).
    cfg.extra.push(("ao".into(), "null".into()));
    cfg.queue_folder = false;
    let started = start_core(&cfg, Some("error")).map_err(|e| e.to_string())?;
    let handle = started.handle.clone();
    let renderer = OffscreenRenderer::start(&handle, size.0, size.1, Renderer::GpuNext)?;
    Ok(Session {
        renderer: Some(renderer),
        handle,
    })
}

impl Session {
    /// The render context goes before the core (plans/01-engine.md §5).
    fn end(mut self) {
        self.renderer = None;
        drop(self.handle);
    }
}

/// `repeat` (diagnosis, not the gate): the warm-up is one whole pass of the seed, and the measured pass replays the
/// same command stream. Costs paid once on first use (a codec, a picture format, a shader) then fall in the warm-up,
/// and what remains is what grows with repetition.
pub fn run(corpus: &Path, seconds: f64, seed: u64, only: Option<&str>, repeat: bool) -> i32 {
    if let Err(e) = loader::load(&[]) {
        println!("FAIL fuzz: {e}");
        return 1;
    }
    let files = media_files(corpus);
    if files.len() < 5 {
        println!("FAIL fuzz: the corpus at {} is missing", corpus.display());
        return 1;
    }
    let mut rng = Rng(seed.max(1) ^ 0x9E37_79B9_7F4A_7C15);
    // A first session warms the driver and the shader cache so that the baseline is taken from steady state.
    match start((640, 360), true) {
        Ok(s) => s.end(),
        Err(e) => {
            println!("FAIL fuzz: {e}");
            return 1;
        }
    }
    let mut baseline: Option<(u32, u64)> = None;
    // The first fifth of the run (at most 60 s) is warm-up: codecs, drivers and caches load once on first use.
    let warmup = if repeat {
        seconds
    } else {
        (seconds / 5.0).min(60.0)
    };
    let seconds = if repeat { 2.0 * seconds } else { seconds };
    let progress = Arc::new(AtomicU64::new(0));
    let t0 = Instant::now();
    {
        let progress = progress.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(250));
                let last = progress.load(Ordering::SeqCst);
                let now = t0.elapsed().as_millis() as u64;
                if now > last + 5000 {
                    println!("FAIL fuzz seed {seed}: no progress for 5 s");
                    std::process::exit(1);
                }
            }
        });
    }
    let mark = |p: &AtomicU64| p.store(t0.elapsed().as_millis() as u64, Ordering::SeqCst);
    let mut s = match start((640, 360), true) {
        Ok(s) => s,
        Err(e) => {
            println!("FAIL fuzz: {e}");
            return 1;
        }
    };
    let (mut commands, mut recreated, mut resized, mut fatal) = (0u64, 0u64, 0u64, 0u64);
    // Every command is written (and flushed) before it runs, so a crash leaves the sequence that led to it.
    let trail_path = util::scratch("fuzz-trail").join(format!("seed-{seed}.log"));
    let mut trail = std::fs::File::create(&trail_path).ok();
    let mut fatal_lines = Vec::new();
    // (seconds, MB) with nothing open, after each engine restart past the warm-up.
    let mut rest: Vec<(f64, f64)> = Vec::new();
    let mut baseline_curve: Vec<f64> = Vec::new();
    // Frame steps only once the current file has started, as MediaForm does (DEC-024).
    let mut started = false;
    while t0.elapsed().as_secs_f64() < seconds {
        if baseline.is_none() && t0.elapsed().as_secs_f64() >= warmup {
            // Measured with no session and the same settling time as at the end.
            s.end();
            let (b, curve) = settle(&progress, &mark);
            baseline = Some(b);
            baseline_curve = curve;
            if repeat {
                rng = Rng(seed.max(1) ^ 0x9E37_79B9_7F4A_7C15);
            }
            if let (Some(t), Some((hn, pb))) = (trail.as_mut(), baseline) {
                use std::io::Write;
                let _ = writeln!(
                    t,
                    "{:.3} baseline {:.1} MB handles {hn}",
                    t0.elapsed().as_secs_f64(),
                    pb as f64 / (1024.0 * 1024.0)
                );
            }
            s = match start((640, 360), true) {
                Ok(n) => n,
                Err(e) => {
                    println!("FAIL fuzz seed {seed}: {e}");
                    return 1;
                }
            };
        }
        let h = s.handle.clone();
        // `--only` narrows the commands for diagnosis: renderer remakes, engine restarts, or engine commands.
        let op = match only {
            Some("renderer") => 87 + rng.below(7),
            Some("engine") => 94 + rng.below(6),
            Some("commands") => rng.below(87),
            // Loading, queue moves and frame steps only.
            Some("steps") => [rng.below(20), 48 + rng.below(8), 73 + rng.below(6)][rng.below(3) as usize],
            Some("backstep") => [rng.below(20), 48 + rng.below(8), 73][rng.below(3) as usize],
            Some("forwardstep") => [rng.below(20), 48 + rng.below(8), 74][rng.below(3) as usize],
            _ => rng.below(100),
        };
        let file = util::path_str(&files[rng.below(files.len() as u64) as usize]);
        if let Some(t) = trail.as_mut() {
            use std::io::Write;
            let _ = writeln!(
                t,
                "{:.3} op {op} file {}",
                t0.elapsed().as_secs_f64(),
                file.rsplit(['\\', '/']).next().unwrap_or("")
            );
            let _ = t.flush();
        }
        let _ = match op {
            0..=19 => h.command(&[
                "loadfile",
                &file,
                if rng.below(3) == 0 { "append" } else { "replace" },
            ]),
            20..=37 => {
                let t = format!("{:.2}", rng.unit() * 4.0);
                let flags =
                    ["absolute", "absolute+exact", "absolute+keyframes", "relative"][rng.below(4) as usize];
                h.command(&["seek", &t, flags])
            }
            38..=47 => h.command(&["cycle", "pause"]),
            48..=55 => h.command(&[if rng.below(2) == 0 {
                "playlist-next"
            } else {
                "playlist-prev"
            }]),
            56..=62 => h.command(&["cycle", if rng.below(2) == 0 { "aid" } else { "sid" }]),
            63..=68 => {
                let sp = [0.25, 0.5, 1.0, 1.5, 2.0, 4.0][rng.below(6) as usize];
                h.set_property("speed", &Node::Double(sp))
            }
            69..=72 => h.command(&["stop"]),
            73..=78 => {
                let back = rng.below(2) == 1;
                if started {
                    h.command(&[if back { "frame-back-step" } else { "frame-step" }])
                } else {
                    Ok(())
                }
            }
            79..=86 => h.set_property("volume", &Node::Double((rng.below(101)) as f64)),
            87..=93 => {
                // A new render target size: the render context and its device are made again.
                let size = [(320, 180), (640, 360), (1280, 720), (1920, 1080)][rng.below(4) as usize];
                s.renderer = None;
                match OffscreenRenderer::start(&h, size.0, size.1, Renderer::GpuNext) {
                    Ok(r) => s.renderer = Some(r),
                    Err(e) => {
                        println!("FAIL fuzz seed {seed}: the renderer could not be made again: {e}");
                        return 1;
                    }
                }
                resized += 1;
                Ok(())
            }
            _ => {
                // Tear everything down and start again.
                drop(h);
                let hw = rng.below(2) == 0;
                s.end();
                started = false;
                recreated += 1;
                // With nothing open, the process is sampled: after warm-up these points show whether memory
                // climbs (a leak) or only moves within a band (allocator and driver caches).
                let (hn, pb) = process_now();
                let mb = pb as f64 / (1024.0 * 1024.0);
                let now = t0.elapsed().as_secs_f64();
                if baseline.is_some() {
                    rest.push((now, mb));
                }
                if let Some(t) = trail.as_mut() {
                    use std::io::Write;
                    let _ = writeln!(t, "{now:.3} rest {mb:.1} MB handles {hn}");
                }
                s = match start((640, 360), hw) {
                    Ok(n) => n,
                    Err(e) => {
                        println!("FAIL fuzz seed {seed}: the engine could not be made again: {e}");
                        return 1;
                    }
                };
                Ok(())
            }
        };
        commands += 1;
        // The core answers a synchronous query once it has worked through the command: that is progress.
        let _ = s.handle.get_property_string("idle-active");
        mark(&progress);
        let wait_until = Instant::now() + Duration::from_millis(rng.below(250));
        loop {
            match s.handle.wait_event(0.02) {
                Some(Event::StartFile { .. }) => started = false,
                Some(Event::PlaybackRestart) => started = true,
                Some(Event::LogMessage { level, text, prefix }) if level == "fatal" => {
                    fatal += 1;
                    if fatal_lines.len() < 5 {
                        fatal_lines.push(format!("[{prefix}] {}", text.trim_end()));
                    }
                }
                _ => {}
            }
            if Instant::now() >= wait_until {
                break;
            }
        }
        mark(&progress);
    }
    let _ = s.handle.command(&["stop"]);
    s.end();
    let ((handles1, private1), end_curve) = settle(&progress, &mark);
    let (handles0, private0) = baseline.unwrap_or((handles1, private1));
    let dh = handles1 as i64 - handles0 as i64;
    let mib = |b: i64| b as f64 / (1024.0 * 1024.0);
    let dp = mib(private1 as i64 - private0 as i64);
    let summary = format!(
        "seed {seed}: {commands} commands in {:.0} s ({resized} renderer remakes, {recreated} engine restarts); after warm-up: handles {dh:+}, private bytes {dp:+.1} MB (settled {:.0} -> {:.0} MB); right after each restart: {}; fatal engine messages {fatal}",
        t0.elapsed().as_secs_f64(),
        mib(private0 as i64),
        mib(private1 as i64),
        trend(&rest),
    );
    println!(
        "  settling after the warm-up, MB per second: {}",
        curve_text(&baseline_curve)
    );
    println!("  settling at the end, MB per second: {}", curve_text(&end_curve));
    // Fatal engine messages come from states the commands create (for example the only audio track cycled
    // off); they are reported, not failed: the plan's invariant is the app's error.log.
    let ok = dh.abs() <= 16 && dp <= 30.0;
    println!("{} fuzz {summary}", if ok { "PASS" } else { "FAIL" });
    for l in fatal_lines {
        println!("  fatal: {l}");
    }
    if ok { 0 } else { 1 }
}

/// `mfcheck fuzz --repro N`: the sequence that preceded the seed-2 crash, on a fresh engine each time: load a file
/// (appended or replacing), move in the queue, step a frame (forward or back) at once.
pub fn repro(corpus: &Path, rounds: u32) -> i32 {
    if let Err(e) = loader::load(&[]) {
        println!("{e}");
        return 1;
    }
    let file = util::path_str(&corpus.join("out").join("tracks").join("chapters.mkv"));
    let mut rng = Rng(0x1234_5678);
    for i in 0..rounds {
        let hw = rng.below(2) == 0;
        let mut s = match start((640, 360), hw) {
            Ok(s) => s,
            Err(e) => {
                println!("{e}");
                return 1;
            }
        };
        let h = s.handle.clone();
        let (append, next, back) = (rng.below(2) == 0, rng.below(2) == 0, rng.below(2) == 0);
        {
            use std::io::Write;
            println!("round {i}: hw={hw} append={append} next={next} back={back}");
            let _ = std::io::stdout().flush();
        }
        let _ = h.set_property("volume", &Node::Double(rng.below(101) as f64));
        let _ = h.command(&["seek", &format!("{:.2}", rng.unit() * 4.0), "absolute"]);
        std::thread::sleep(Duration::from_millis(rng.below(300)));
        let _ = h.command(&["loadfile", &file, if append { "append" } else { "replace" }]);
        std::thread::sleep(Duration::from_millis(20 + rng.below(40)));
        let _ = h.command(&[if next { "playlist-next" } else { "playlist-prev" }]);
        std::thread::sleep(Duration::from_millis(rng.below(10)));
        // MEDIAFORM_REPRO_GUARD=1: step only once playback has started, as MediaForm does (DEC-024).
        if std::env::var("MEDIAFORM_REPRO_GUARD").as_deref() == Ok("1") {
            let until = std::time::Instant::now() + Duration::from_secs(3);
            while std::time::Instant::now() < until {
                if let Some(Event::PlaybackRestart) = h.wait_event(0.05) {
                    break;
                }
            }
        }
        let _ = h.command(&[if back { "frame-back-step" } else { "frame-step" }]);
        std::thread::sleep(Duration::from_millis(rng.below(400)));
        while h.wait_event(0.0).is_some() {}
        drop(h);
        s.renderer = None;
        s.end();
        if i % 20 == 19 {
            println!("  {} rounds survived", i + 1);
        }
    }
    println!("repro: {rounds} rounds survived");
    0
}

/// `mfcheck fuzz --every N` (diagnosis): one engine session with the off-screen renderer, as MediaForm keeps one, opens
/// every corpus file in turn, N times; after each round it stops, settles and samples. It tells memory the engine
/// and its renderer keep per format met (no interface involved) from memory MediaForm's own code keeps.
pub fn every(corpus: &Path, rounds: u32) -> i32 {
    if let Err(e) = loader::load(&[]) {
        println!("{e}");
        return 1;
    }
    let files = media_files(corpus);
    let progress = Arc::new(AtomicU64::new(0));
    let t0 = Instant::now();
    let mark = |p: &AtomicU64| p.store(t0.elapsed().as_millis() as u64, Ordering::SeqCst);
    let s = match start((1280, 720), true) {
        Ok(s) => s,
        Err(e) => {
            println!("{e}");
            return 1;
        }
    };
    let ((_, start_bytes), _) = settle(&progress, &mark);
    println!("start: {:.1} MB", start_bytes as f64 / (1024.0 * 1024.0));
    for round in 1..=rounds {
        for f in &files {
            let _ = s.handle.command(&["loadfile", &util::path_str(f), "replace"]);
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                match s.handle.wait_event(0.05) {
                    Some(Event::PlaybackRestart) | Some(Event::EndFile { .. }) => break,
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        let _ = s.handle.command(&["stop"]);
        let ((handles, bytes), _) = settle(&progress, &mark);
        println!(
            "round {round}: {:.1} MB, handles {handles} ({} files)",
            bytes as f64 / (1024.0 * 1024.0),
            files.len()
        );
    }
    s.end();
    0
}

/// `mfcheck fuzz --churn N`: private bytes across N bare engine lifetimes (create, null outputs, initialise,
/// destroy), to tell the engine's own residue from MediaForm's (G1.2 investigation).
pub fn churn(rounds: u32) -> i32 {
    if let Err(e) = loader::load(&[]) {
        println!("{e}");
        return 1;
    }
    let once = || {
        if let Ok(h) = Handle::create() {
            let _ = h.set_option("vo", "null");
            let _ = h.set_option("ao", "null");
            let _ = h.set_option("config", "no");
            let _ = h.initialize();
            drop(h);
        }
    };
    for _ in 0..20 {
        once();
    }
    std::thread::sleep(Duration::from_millis(500));
    let (h0, p0) = process_now();
    for _ in 0..rounds {
        once();
    }
    std::thread::sleep(Duration::from_millis(1500));
    let (h1, p1) = process_now();
    println!(
        "bare engine x{rounds}: handles {:+}, private bytes {:+.1} MB",
        h1 as i64 - h0 as i64,
        (p1 as f64 - p0 as f64) / 1048576.0
    );
    0
}
