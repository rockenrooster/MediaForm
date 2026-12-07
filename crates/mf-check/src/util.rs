//! Shared helpers: scratch folders, test clips made with ffmpeg, waiting for engine events.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use mf_engine::{Event, Handle};

/// `%TEMP%\mediaform-check\<name>`, created.
pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("mediaform-check").join(name);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// A fresh, empty scratch folder.
pub fn fresh_scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("mediaform-check").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn ffmpeg() -> String {
    std::env::var("MEDIAFORM_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string())
}

/// Runs ffmpeg with `args` (after `-hide_banner -loglevel error -y`).
pub fn run_ffmpeg(args: &[&str]) -> Result<(), String> {
    let out = Command::new(ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .output()
        .map_err(|e| format!("ffmpeg could not be started: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "ffmpeg failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// A 3-second 1280×720 H.264/AAC test clip, made once and kept in the scratch folder.
pub fn doctor_clip() -> Result<PathBuf, String> {
    let path = scratch("clips").join("doctor-720p-h264.mp4");
    if path.is_file() {
        return Ok(path);
    }
    let p = path.to_string_lossy().to_string();
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=1280x720:rate=30",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000",
        "-t",
        "3",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-shortest",
        &p,
    ])?;
    Ok(path)
}

/// Pumps events until `pred` returns `Some`, or the timeout passes. Every event seen is passed to
/// `seen` as well.
pub fn wait_for<T>(
    handle: &Handle,
    timeout: Duration,
    mut seen: impl FnMut(&Event),
    mut pred: impl FnMut(&Event) -> Option<T>,
) -> Option<T> {
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        if let Some(ev) = handle.wait_event(left.as_secs_f64().min(0.25)) {
            seen(&ev);
            if let Some(v) = pred(&ev) {
                return Some(v);
            }
        }
    }
}

pub fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// One line of a check report.
pub struct Report {
    pub lines: Vec<String>,
    pub failures: usize,
}

impl Report {
    pub fn new() -> Report {
        Report {
            lines: Vec::new(),
            failures: 0,
        }
    }

    pub fn ok(&mut self, name: &str, detail: impl AsRef<str>) {
        let line = format!("ok    {name}: {}", detail.as_ref());
        println!("{line}");
        self.lines.push(line);
    }

    pub fn fail(&mut self, name: &str, detail: impl AsRef<str>) {
        let line = format!("FAIL  {name}: {}", detail.as_ref());
        println!("{line}");
        self.lines.push(line);
        self.failures += 1;
    }

    pub fn info(&mut self, name: &str, detail: impl AsRef<str>) {
        let line = format!("info  {name}: {}", detail.as_ref());
        println!("{line}");
        self.lines.push(line);
    }

    pub fn check(&mut self, name: &str, ok: bool, detail: impl AsRef<str>) {
        if ok {
            self.ok(name, detail)
        } else {
            self.fail(name, detail)
        }
    }
}
