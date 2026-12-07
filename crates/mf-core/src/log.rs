//! A small, size-capped log file shared by every thread (plans/01-engine.md §8): two files of
//! `MAX_BYTES`, `mediaform.log` and `mediaform.1.log`. Paths may appear in it; it never leaves the PC.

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
    let mut guard = SINK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(sink) = guard.as_mut() else { return };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let thread = std::thread::current();
    let line = format!(
        "{}.{:03} {level:5} [{}] {}\r\n",
        now.as_secs(),
        now.subsec_millis(),
        thread.name().unwrap_or("?"),
        text.trim_end()
    );
    if sink.written + line.len() as u64 > MAX_BYTES {
        rotate(sink);
    }
    if let Some(f) = sink.file.as_mut() {
        if f.write_all(line.as_bytes()).is_ok() {
            sink.written += line.len() as u64;
        }
    }
}

pub fn info(text: &str) {
    write("info", text);
}

pub fn warn(text: &str) {
    write("warn", text);
}

pub fn error(text: &str) {
    write("error", text);
}
