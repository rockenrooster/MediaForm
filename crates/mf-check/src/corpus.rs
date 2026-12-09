//! `mfcheck corpus`: every row of the corpus lock through the oracles of plans/04-quality.md §3.3.
//! The denominator is every row in the lock; rows that could not be generated are reported as "not
//! covered", separately from passes and failures.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mf_core::{EngineConfig, start_core};
use mf_engine::{EndReason, Event, Handle, Node, Renderer, loader};
use serde::Deserialize;

use crate::offscreen::OffscreenRenderer;
use crate::util;
use crate::wav;

const COLOR_TOP: [f64; 3] = [32.0, 96.0, 192.0];
const COLOR_BOTTOM: [f64; 3] = [192.0, 96.0, 32.0];
const COLOR_TOLERANCE: f64 = 16.0;

#[derive(Deserialize)]
struct Spec {
    rows: Vec<RowSpec>,
}

#[derive(Deserialize, Clone)]
struct RowSpec {
    id: String,
    file: String,
    #[serde(default)]
    class: Option<String>,
    #[serde(default)]
    expect: Expect,
    /// `verbatim`: opened through a `\\?\` path.
    #[serde(default)]
    open_as: Option<String>,
    /// Held open exclusively by the test while the engine tries it (a `fail` row).
    #[serde(default)]
    lock: bool,
    /// Extension of a subtitle file of the same name beside the video.
    #[serde(default)]
    sidecar: Option<String>,
}

#[derive(Deserialize, Default, Clone)]
struct Expect {
    video: Option<bool>,
    audio: Option<bool>,
    audio_tracks: Option<u32>,
    sub_tracks: Option<u32>,
    chapters: Option<u32>,
    albumart: Option<bool>,
    title: Option<String>,
    artist: Option<String>,
    second_audio_hz: Option<f64>,
    subtitle_visible: Option<bool>,
    duration: Option<f64>,
    hw: Option<String>,
    mono: Option<bool>,
    keyframe_tolerance: Option<f64>,
    /// `split` (default): blue top, orange bottom. `rotated`: the two colours side by side. `hdr`: tone-mapped,
    /// so only "the top is bluer than the bottom and neither is black". `any`: drawn and not black.
    picture: Option<String>,
    /// Channels of the first audio track as the demuxer reports them.
    channels: Option<u32>,
    /// Subtitle tracks loaded from files beside the video.
    external_subs: Option<u32>,
    /// `type:value` per track of that type in order, e.g. `["audio:eng", "audio:jpn", "sub:eng"]`.
    languages: Option<Vec<String>>,
    track_titles: Option<Vec<String>>,
    /// Display aspect ratio of the video (anamorphic rows), within 0.01.
    aspect: Option<f64>,
    /// A file cut short: it plays to the cut and ends; frame count and engine messages are not held against it.
    partial: Option<bool>,
    /// Variable frame rate: the frame count is not compared with a container rate.
    variable_rate: Option<bool>,
    /// The format stores no duration (a raw elementary stream), so the engine's figure is an estimate: it must exist,
    /// and the frame count is held to the real duration instead.
    duration_estimated: Option<bool>,
}

#[derive(serde::Serialize, Clone)]
pub struct Check {
    name: String,
    ok: bool,
    detail: String,
}

#[derive(serde::Serialize)]
pub struct RowResult {
    id: String,
    status: String,
    checks: Vec<Check>,
    seconds: f64,
}

struct Checks(Vec<Check>);

impl Checks {
    fn add(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        self.0.push(Check {
            name: name.to_string(),
            ok,
            detail: detail.into(),
        });
    }
    fn ok(&self) -> bool {
        self.0.iter().all(|c| c.ok)
    }
}

pub fn find_corpus_dir(given: Option<&Path>) -> PathBuf {
    if let Some(g) = given {
        return g.to_path_buf();
    }
    let here = PathBuf::from("tools").join("corpus");
    if here.join("rows.json").is_file() {
        return here;
    }
    std::env::current_exe()
        .ok()
        .and_then(|e| {
            e.parent()
                .map(|p| p.join("..").join("..").join("tools").join("corpus"))
        })
        .unwrap_or(here)
}

pub fn run(corpus: &Path, filter: Option<&str>, hw: bool, json_out: Option<&Path>) -> i32 {
    if let Err(e) = loader::load(&[]) {
        eprintln!("{e}");
        return 1;
    }
    let spec: Spec = match std::fs::read_to_string(corpus.join("rows.json"))
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
    {
        Ok(s) => s,
        Err(e) => {
            eprintln!("rows.json: {e}");
            return 1;
        }
    };
    let lock: serde_json::Value = match std::fs::read_to_string(corpus.join("corpus.lock.json"))
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
    {
        Ok(l) => l,
        Err(e) => {
            eprintln!("corpus.lock.json: {e} (run tools\\corpus\\make-corpus.ps1)");
            return 1;
        }
    };
    let out_dir = corpus.join("out");
    let mut results = Vec::new();
    let (mut pass, mut fail, mut uncovered) = (0, 0, 0);
    for row in &spec.rows {
        if let Some(f) = filter
            && !row.id.contains(f)
        {
            continue;
        }
        let entry = &lock["rows"][&row.id];
        let t0 = Instant::now();
        let mut checks = Checks(Vec::new());
        let status = if entry.is_null() {
            checks.add("lock", false, "row missing from corpus.lock.json");
            "fail"
        } else if entry.get("ungenerated").is_some() {
            "not covered"
        } else {
            let path = out_dir.join(row.file.replace('/', "\\"));
            if entry.get("missing").is_none() {
                verify_file(&path, entry, &mut checks);
            }
            if let Some(ext) = &row.sidecar {
                let side = path.with_extension(ext);
                checks.add(
                    "sidecar",
                    side.is_file(),
                    side.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                );
            }
            if checks.ok() {
                // `open_as: verbatim`: the engine gets the path with the `\\?\` prefix.
                let open = if row.open_as.as_deref() == Some("verbatim") {
                    PathBuf::from(format!(
                        "\\\\?\\{}",
                        std::path::absolute(&path).unwrap_or(path.clone()).display()
                    ))
                } else {
                    path.clone()
                };
                match row.class.as_deref().unwrap_or("play") {
                    "fail" => {
                        // `lock`: held open with no sharing while the engine tries it.
                        let _held = row.lock.then(|| {
                            use std::os::windows::fs::OpenOptionsExt;
                            std::fs::OpenOptions::new()
                                .read(true)
                                .share_mode(0)
                                .open(&path)
                                .ok()
                        });
                        check_fail(&open, &mut checks)
                    }
                    _ => check_play(row, &open, hw, &mut checks),
                }
            }
            if checks.ok() { "pass" } else { "fail" }
        };
        match status {
            "pass" => pass += 1,
            "not covered" => uncovered += 1,
            _ => fail += 1,
        }
        let secs = t0.elapsed().as_secs_f64();
        let first_bad = checks
            .0
            .iter()
            .find(|c| !c.ok)
            .map(|c| format!("  {}: {}", c.name, c.detail))
            .unwrap_or_default();
        println!(
            "{:<11} {:<22} {:>2} checks {:>5.1}s{}",
            status.to_uppercase(),
            row.id,
            checks.0.len(),
            secs,
            first_bad
        );
        results.push(RowResult {
            id: row.id.clone(),
            status: status.to_string(),
            checks: checks.0,
            seconds: secs,
        });
    }
    let total = results.len();
    println!(
        "{} rows: {pass} passed, {fail} failed, {uncovered} not covered ({})",
        total,
        if hw {
            "hardware decoding"
        } else {
            "software decoding"
        }
    );
    if let Some(p) = json_out {
        let body = serde_json::json!({
            "mode": if hw { "hw" } else { "sw" },
            "denominator": total, "passed": pass, "failed": fail, "not_covered": uncovered,
            "rows": results,
        });
        let _ = std::fs::write(p, serde_json::to_string_pretty(&body).unwrap_or_default());
    }
    if fail == 0 { 0 } else { 1 }
}

fn verify_file(path: &Path, entry: &serde_json::Value, checks: &mut Checks) {
    let Ok(meta) = std::fs::metadata(path) else {
        checks.add("file", false, "file missing: run tools\\corpus\\make-corpus.ps1");
        return;
    };
    let size_ok = entry["size"].as_u64() == Some(meta.len());
    checks.add(
        "file",
        size_ok,
        if size_ok {
            "matches lock".to_string()
        } else {
            format!("size {} differs from the lock", meta.len())
        },
    );
}

fn config(hw: bool, extra: &[(&str, &str)]) -> EngineConfig {
    let mut cfg = EngineConfig::new(
        util::scratch("corpus-watch-later"),
        util::scratch("corpus-shader-cache"),
        util::scratch("corpus-shots"),
    );
    cfg.hwdec = hw;
    cfg.resume = false;
    cfg.queue_folder = false;
    cfg.extra = extra
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    cfg
}

fn wait_event<T>(
    h: &Handle,
    secs: f64,
    errors: &mut Vec<String>,
    mut f: impl FnMut(&Event) -> Option<T>,
) -> Option<T> {
    util::wait_for(
        h,
        Duration::from_secs_f64(secs),
        |ev| {
            if let Event::LogMessage { level, text, prefix } = ev
                && (level == "error" || level == "fatal")
            {
                errors.push(format!("[{prefix}] {}", text.trim()));
            }
        },
        |ev| f(ev),
    )
}

fn seek(h: &Handle, t: f64, flags: &str, errors: &mut Vec<String>) -> Option<f64> {
    let t0 = Instant::now();
    let _ = h.command_async(9, &["seek", &format!("{t:.3}"), flags]);
    // A restart event left from loading must not count: wait for this seek to start first.
    wait_event(h, 5.0, errors, |ev| matches!(ev, Event::Seek).then_some(()))?;
    wait_event(h, 5.0, errors, |ev| {
        matches!(ev, Event::PlaybackRestart).then_some(())
    })?;
    Some(t0.elapsed().as_secs_f64())
}

fn wait_frame(r: &OffscreenRenderer, before: u64, ms: u64) {
    let deadline = Instant::now() + Duration::from_millis(ms);
    while r.frames() <= before && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn close(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= COLOR_TOLERANCE)
}

fn picture(r: &OffscreenRenderer, checks: &mut Checks, name: &str, mode: &str) {
    match r.capture() {
        Ok(px) => {
            let (w, h) = (r.width, r.height);
            match mode {
                "rotated" => {
                    // A 4:3 picture turned upright fills the middle 56% of the width: sample inside it, clear of
                    // the moving box that runs along the original top edge.
                    let left = mf_win::d3d::average_rgb(&px, w, h, w * 3 / 8, h / 2, 9);
                    let right = mf_win::d3d::average_rgb(&px, w, h, w * 5 / 8, h / 2, 9);
                    let ok = (close(left, COLOR_TOP) && close(right, COLOR_BOTTOM))
                        || (close(left, COLOR_BOTTOM) && close(right, COLOR_TOP));
                    checks.add(name, ok, format!("left {:.0?} right {:.0?}", left, right));
                }
                "hdr" => {
                    let top = mf_win::d3d::average_rgb(&px, w, h, w / 2, h / 4, 9);
                    let bottom = mf_win::d3d::average_rgb(&px, w, h, w / 2, h * 3 / 4, 9);
                    let lit = |c: [f64; 3]| c.iter().any(|v| *v > 16.0);
                    let ok = lit(top) && lit(bottom) && (top[2] - top[0]) > (bottom[2] - bottom[0]);
                    checks.add(
                        name,
                        ok,
                        format!(
                            "top {:.0?} bottom {:.0?} (top must be bluer, neither black)",
                            top, bottom
                        ),
                    );
                }
                "any" => {
                    let c = mf_win::d3d::average_rgb(&px, w, h, w / 2, h / 2, 9);
                    checks.add(name, c.iter().any(|v| *v > 8.0), format!("centre {:.0?}", c));
                }
                _ => {
                    let top = mf_win::d3d::average_rgb(&px, w, h, w / 2, h / 4, 9);
                    let bottom = mf_win::d3d::average_rgb(&px, w, h, w / 2, h * 3 / 4, 9);
                    let ok = close(top, COLOR_TOP) && close(bottom, COLOR_BOTTOM);
                    checks.add(name, ok, format!("top {:.0?} bottom {:.0?}", top, bottom));
                }
            }
        }
        Err(e) => checks.add(name, false, e),
    }
}

fn count_tracks(tracks: &Node, kind: &str) -> u32 {
    tracks
        .as_array()
        .iter()
        .filter(|t| t.get_str("type") == Some(kind))
        .count() as u32
}

fn check_play(row: &RowSpec, path: &Path, hw: bool, checks: &mut Checks) {
    let e = &row.expect;
    let want_video = e.video.unwrap_or(true);
    let want_audio = e.audio.unwrap_or(true);
    let want_duration = e.duration.unwrap_or(3.0);
    let mut errors = Vec::new();

    // Pass A: real time, offscreen video, no sound device.
    let cfg = config(hw, &[("ao", "null"), ("pause", "yes"), ("keep-open", "no")]);
    let started = match start_core(&cfg, Some("error")) {
        Ok(s) => s,
        Err(err) => {
            checks.add("engine", false, err.to_string());
            return;
        }
    };
    let h = started.handle.clone();
    let renderer = match OffscreenRenderer::start(&h, 320, 240, Renderer::GpuNext) {
        Ok(r) => r,
        Err(err) => {
            checks.add("renderer", false, err);
            return;
        }
    };
    let _ = h.command_async(1, &["loadfile", &util::path_str(path)]);
    let loaded = wait_event(&h, 5.0, &mut errors, |ev| match ev {
        Event::FileLoaded => Some(Ok(())),
        Event::EndFile {
            reason: EndReason::Error,
            error,
            ..
        } => Some(Err(*error)),
        _ => None,
    });
    match loaded {
        Some(Ok(())) => {
            checks.add("loads", true, "FILE_LOADED");
            // The same per-container settings the app applies.
            let format = h.get_property_string("file-format").unwrap_or_default();
            let _ = h.set_property(
                "hr-seek-demuxer-offset",
                &Node::Double(mf_core::player::seek_offset_for(&format)),
            );
            let _ = wait_event(&h, 5.0, &mut errors, |ev| {
                matches!(ev, Event::PlaybackRestart).then_some(())
            });
        }
        other => {
            checks.add("loads", false, format!("{other:?} {}", errors.join(" | ")));
            return;
        }
    }
    let duration = h
        .get_property("duration")
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let partial = e.partial == Some(true);
    let estimated = e.duration_estimated == Some(true);
    if estimated {
        checks.add(
            "duration (an estimate)",
            duration > 0.0,
            format!("{duration:.3}s; the format stores none"),
        );
    } else {
        checks.add(
            "duration",
            partial || (duration - want_duration).abs() <= 0.2,
            format!("{duration:.3}s"),
        );
    }
    let tracks = h.get_property("track-list").unwrap_or_default();
    let (nv, na, ns) = (
        count_tracks(&tracks, "video"),
        count_tracks(&tracks, "audio"),
        count_tracks(&tracks, "sub"),
    );
    let albumart = h
        .get_property("current-tracks/video/albumart")
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let real_video = nv > 0 && !albumart;
    checks.add(
        "video track",
        real_video == want_video,
        format!("{nv} video track(s), albumart={albumart}"),
    );
    checks.add(
        "audio track",
        (na > 0) == want_audio,
        format!("{na} audio track(s)"),
    );
    if let Some(n) = e.audio_tracks {
        checks.add("audio tracks", na == n, format!("{na}"));
    }
    if let Some(n) = e.sub_tracks {
        checks.add("subtitle tracks", ns == n, format!("{ns}"));
    }
    let list = tracks.as_array();
    if let Some(n) = e.external_subs {
        let ext = list
            .iter()
            .filter(|t| t.get_str("type") == Some("sub") && t.get_bool("external") == Some(true))
            .count() as u32;
        checks.add("external subtitles", ext == n, format!("{ext}"));
    }
    if let Some(n) = e.channels {
        let c = list
            .iter()
            .find(|t| t.get_str("type") == Some("audio"))
            .and_then(|t| t.get_i64("demux-channel-count"));
        checks.add("channels", c == Some(i64::from(n)), format!("{c:?}"));
    }
    for (field, want, name) in [
        ("lang", &e.languages, "languages"),
        ("title", &e.track_titles, "track titles"),
    ] {
        let Some(want) = want else { continue };
        // Each `type:value` names the next track of that type, in order.
        let mut seen: Vec<String> = Vec::new();
        let mut ok = true;
        let mut used: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for w in want {
            let (kind, value) = w.split_once(':').unwrap_or((w.as_str(), ""));
            let k = used.entry(kind).or_insert(0);
            let got = list
                .iter()
                .filter(|t| t.get_str("type") == Some(kind))
                .nth(*k)
                .and_then(|t| t.get_str(field))
                .unwrap_or("");
            *k += 1;
            ok &= got == value;
            seen.push(format!("{kind}:{got}"));
        }
        checks.add(name, ok, seen.join(", "));
    }
    if let Some(n) = e.chapters {
        let c = h
            .get_property("chapter-list")
            .map(|v| v.as_array().len() as u32)
            .unwrap_or(0);
        checks.add("chapters", c == n, format!("{c}"));
    }
    if let Some(want) = e.albumart {
        checks.add("cover", albumart == want, format!("albumart={albumart}"));
    }
    if e.title.is_some() || e.artist.is_some() {
        let md = h.get_property("metadata").unwrap_or_default();
        let get = |k: &str| {
            md.as_map()
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(k))
                .and_then(|(_, v)| v.as_str().map(str::to_string))
        };
        if let Some(t) = &e.title {
            checks.add(
                "title tag",
                get("title").as_deref() == Some(t.as_str()),
                format!("{:?}", get("title")),
            );
        }
        if let Some(a) = &e.artist {
            checks.add(
                "artist tag",
                get("artist").as_deref() == Some(a.as_str()),
                format!("{:?}", get("artist")),
            );
        }
    }

    if real_video {
        for (frac, name) in [(0.25, "picture 25%"), (0.75, "picture 75%")] {
            // A cut file has no picture past the cut; 75% of the stated duration is beyond it.
            if partial && frac > 0.5 {
                continue;
            }
            let before = renderer.frames();
            if seek(&h, duration * frac, "absolute+exact", &mut errors).is_none() {
                checks.add(name, false, "seek did not complete");
                continue;
            }
            wait_frame(&renderer, before, 1500);
            picture(&renderer, checks, name, e.picture.as_deref().unwrap_or("split"));
        }
        if let Some(want) = e.aspect {
            let a = h
                .get_property("video-params/aspect")
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            checks.add("aspect", (a - want).abs() <= 0.01, format!("{a:.4}"));
        }
        if hw {
            let cur = h.get_property_string("hwdec-current").unwrap_or_default();
            match &e.hw {
                Some(want) => checks.add("hardware decoder", &cur == want, cur),
                None => checks.add("hardware decoder (recorded)", true, cur),
            }
        }
    }
    // Seeking: exact within 0.1 s, keyframe within 1.0 s, both within 2 s.
    let target = duration * 0.5;
    match seek(&h, target, "absolute+exact", &mut errors) {
        Some(t) => {
            let pos = h
                .get_property("time-pos")
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(-1.0);
            checks.add(
                "seek exact",
                t <= 2.0 && (pos - target).abs() <= 0.1,
                format!("{pos:.3}s in {:.0} ms", t * 1000.0),
            );
        }
        None => checks.add("seek exact", false, "no PLAYBACK_RESTART within 5 s"),
    }
    match seek(&h, target, "absolute+keyframes", &mut errors) {
        Some(t) => {
            let pos = h
                .get_property("time-pos")
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(-1.0);
            let tol = e.keyframe_tolerance.unwrap_or(1.0);
            checks.add(
                "seek keyframe",
                t <= 2.0 && (pos - target).abs() <= tol,
                format!("{pos:.3}s in {:.0} ms (tolerance {tol} s)", t * 1000.0),
            );
        }
        None => checks.add("seek keyframe", false, "no PLAYBACK_RESTART within 5 s"),
    }
    if e.subtitle_visible == Some(true) && real_video {
        let _ = h.set_property_string("sid", "1");
        let before = renderer.frames();
        let _ = seek(&h, 1.6, "absolute+exact", &mut errors);
        wait_frame(&renderer, before, 1500);
        std::thread::sleep(Duration::from_millis(200));
        let on = renderer.capture();
        let _ = h.set_property_string("sid", "no");
        std::thread::sleep(Duration::from_millis(200));
        let off = renderer.capture();
        match (on, off) {
            (Ok(a), Ok(b)) => {
                let (w, hh) = (renderer.width as usize, renderer.height as usize);
                let from = hh * 2 / 3;
                let mut differ = 0usize;
                for y in from..hh {
                    for x in 0..w {
                        let i = (y * w + x) * 4;
                        if (0..3).any(|c| (a[i + c] as i32 - b[i + c] as i32).abs() > 40) {
                            differ += 1;
                        }
                    }
                }
                let share = differ as f64 / ((hh - from) * w) as f64;
                checks.add(
                    "subtitle shown",
                    share > 0.005,
                    format!("{:.2}% of the lower third changed", share * 100.0),
                );
            }
            _ => checks.add("subtitle shown", false, "capture failed"),
        }
    }
    // Play from the start to the end in real time: frame count and a clean end.
    let _ = seek(&h, 0.0, "absolute+exact", &mut errors);
    let fps = h
        .get_property("container-fps")
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let start_frames = renderer.frames();
    // The end oracle covers the play-through only (plans/04-quality.md §3.3); resyncs logged by earlier
    // seeks are not part of it.
    errors.clear();
    let _ = h.set_property("pause", &Node::Flag(false));
    let end = wait_event(&h, duration + 10.0, &mut errors, |ev| match ev {
        Event::EndFile { reason, error, .. } => Some((*reason, *error)),
        _ => None,
    });
    checks.add(
        "end of file",
        matches!(end, Some((EndReason::Eof, _))),
        format!("{end:?}"),
    );
    if real_video && fps > 0.0 && !partial && e.variable_rate != Some(true) {
        let rendered = renderer.frames() - start_frames;
        let expected = if estimated { want_duration } else { duration } * fps;
        checks.add(
            "frames",
            rendered as f64 >= 0.9 * expected - 1.0,
            format!("{rendered} of ~{expected:.0}"),
        );
    }
    checks.add(
        "no engine errors",
        partial || errors.is_empty(),
        errors.join(" | "),
    );
    drop(renderer);
    drop(h);
    drop(started);

    // Pass B: the decoded sound, written to a WAV file.
    if want_audio {
        sound(
            path,
            None,
            if e.mono == Some(true) {
                [440.0, 440.0]
            } else {
                [440.0, 660.0]
            },
            want_duration,
            !partial,
            checks,
            "sound",
        );
        if let Some(hz) = e.second_audio_hz {
            sound(
                path,
                Some(2),
                [hz, hz],
                want_duration,
                !partial,
                checks,
                "second audio track",
            );
        }
    }
}

fn sound(
    path: &Path,
    aid: Option<u32>,
    freqs: [f64; 2],
    want_duration: f64,
    check_length: bool,
    checks: &mut Checks,
    name: &str,
) {
    let wav_path = util::scratch("corpus-wav").join(format!("{}.wav", std::process::id()));
    let _ = std::fs::remove_file(&wav_path);
    let wav_str = util::path_str(&wav_path);
    let aid_s = aid.map(|a| a.to_string()).unwrap_or_else(|| "auto".into());
    let cfg = config(
        false,
        &[
            ("ao", "pcm"),
            ("ao-pcm-file", &wav_str),
            ("audio-format", "s16"),
            ("vid", "no"),
            ("keep-open", "no"),
            ("aid", &aid_s),
        ],
    );
    let started = match start_core(&cfg, None) {
        Ok(s) => s,
        Err(e) => {
            checks.add(name, false, e.to_string());
            return;
        }
    };
    let h = started.handle.clone();
    let _ = h.command_async(1, &["loadfile", &util::path_str(path)]);
    let mut errors = Vec::new();
    let end = wait_event(&h, want_duration + 20.0, &mut errors, |ev| match ev {
        Event::EndFile { reason, .. } => Some(*reason),
        _ => None,
    });
    drop(h);
    drop(started);
    if end != Some(EndReason::Eof) {
        checks.add(name, false, format!("playback ended with {end:?}"));
        return;
    }
    let parsed = std::fs::read(&wav_path)
        .map_err(|e| e.to_string())
        .and_then(|b| wav::parse(&b));
    let _ = std::fs::remove_file(&wav_path);
    let w = match parsed {
        Ok(w) => w,
        Err(e) => {
            checks.add(name, false, e);
            return;
        }
    };
    let secs = w.seconds();
    if check_length {
        checks.add(
            &format!("{name} length"),
            (secs - want_duration).abs() <= want_duration * 0.05,
            format!("{secs:.3}s"),
        );
    }
    let from = w.rate as usize;
    let len = w.rate as usize / 2;
    for (c, f) in freqs.iter().enumerate().take(w.channels.min(2)) {
        let x = w.channel(c, from, len);
        let (ratio, db) = wav::tone(&x, w.rate, *f);
        checks.add(
            &format!("{name} ch{c} {f:.0} Hz"),
            ratio > 0.5 && db > -30.0,
            format!("tone share {ratio:.2}, level {db:.1} dBFS"),
        );
    }
}

fn check_fail(path: &Path, checks: &mut Checks) {
    let cfg = config(false, &[("ao", "null"), ("keep-open", "no")]);
    let started = match start_core(&cfg, None) {
        Ok(s) => s,
        Err(e) => {
            checks.add("engine", false, e.to_string());
            return;
        }
    };
    let h = started.handle.clone();
    let renderer = OffscreenRenderer::start(&h, 320, 240, Renderer::GpuNext);
    let t0 = Instant::now();
    let _ = h.command_async(1, &["loadfile", &util::path_str(path)]);
    let mut errors = Vec::new();
    let end = wait_event(&h, 5.0, &mut errors, |ev| match ev {
        Event::EndFile { reason, error, .. } => Some((*reason, *error)),
        Event::FileLoaded => Some((EndReason::Other(1000), 0)),
        _ => None,
    });
    let ok = matches!(end, Some((EndReason::Error, e)) if e < 0);
    checks.add(
        "fails cleanly",
        ok,
        format!("{end:?} after {:.0} ms", t0.elapsed().as_secs_f64() * 1000.0),
    );
    drop(renderer);
}
