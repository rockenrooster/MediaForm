//! A small, size-capped log file shared by every thread (plans/01-engine.md §8): two files of
//! `MAX_BYTES`, `mediaform.log` and `mediaform.1.log`. Paths may appear in it; it never leaves the PC.

use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 2 * 1024 * 1024;

struct Sink {
    path: PathBuf,
    file: Option<File>,
    written: u64,
}

static SINK: Mutex<Option<Sink>> = Mutex::new(None);

/// Starts logging into `dir\mediaform.log`.
pub fn init(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join("mediaform.log");
    let written = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let file = OpenOptions::new().create(true).append(true).open(&path).ok();
    *SINK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Sink { path, file, written });
}

fn rotate(sink: &mut Sink) {
    sink.file = None;
    let old = sink.path.with_file_name("mediaform.1.log");
    let _ = std::fs::remove_file(&old);
    let _ = std::fs::rename(&sink.path, &old);
    sink.file = OpenOptions::new().create(true).append(true).open(&sink.path).ok();
    sink.written = 0;
}

/// Writes one line: time (UTC, seconds since the epoch with milliseconds), level, thread, text.
pub fn write(level: &str, text: &str) {
    write_lines(&[(level, text)]);
}

/// Writes lines of (level, text) with one write to the file, as `write` writes each.
pub fn write_lines<L: AsRef<str>, T: AsRef<str>>(lines: &[(L, T)]) {
    if lines.is_empty() {
        return;
    }
    let mut guard = SINK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sink) = guard.as_mut() else { return };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let thread = std::thread::current();
    let mut text = String::new();
    for (level, line) in lines {
        let _ = write!(
            text,
            "{}.{:03} {:5} [{}] {}\r\n",
            now.as_secs(),
            now.subsec_millis(),
            level.as_ref(),
            thread.name().unwrap_or("?"),
            line.as_ref().trim_end()
        );
    }
    if sink.written + text.len() as u64 > MAX_BYTES {
        rotate(sink);
    }
    if let Some(f) = sink.file.as_mut()
        && f.write_all(text.as_bytes()).is_ok()
    {
        sink.written += text.len() as u64;
    }
}

pub fn info(text: &str) {
    write("info", text);
}

pub fn warn(text: &str) {
    write("warn", text);
}

/// Errors also go to `error.log`, which stays empty in a healthy run (plans/04-quality.md G2.5).
pub fn error(text: &str) {
    write("error", text);
    let path = SINK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|s| s.path.with_file_name("error.log"));
    if let Some(p) = path {
        append_error(&p, text);
    }
}

const MAX_ERROR_BYTES: u64 = 1024 * 1024;

fn append_error(path: &Path, text: &str) {
    if std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) > MAX_ERROR_BYTES {
        return;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = write!(
            f,
            "{}.{:03} [{}] {}\r\n",
            now.as_secs(),
            now.subsec_millis(),
            std::thread::current().name().unwrap_or("?"),
            text.trim_end()
        );
    }
}

/// Writes panics to `error.log` before the process ends (release builds abort on panic, M1.4).
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let text = format!("panic: {info}");
        // A panic while the log was locked must not wait on it.
        let path = match SINK.try_lock() {
            Ok(g) => g.as_ref().map(|s| s.path.with_file_name("error.log")),
            Err(_) => None,
        };
        if let Some(p) = path {
            append_error(&p, &text);
        }
    }));
}
