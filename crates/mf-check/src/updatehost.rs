//! `mfcheck update-host --root <dir> --port <n> [--throttle <bytes per second>] [--log <file>]`: the update drill's
//! stand-in for the release host (plans/03-platform-release.md §11). Serves the files under `root` over plain HTTP on
//! 127.0.0.1 only, path for path (`/github.com/…/releases/latest/download/…`, `/github.com/…/MediaForm-Setup.exe`),
//! logs every request, and can slow large files down so that a drill can cut a download off half-way.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub fn run(root: &Path, port: u16, throttle: Option<u64>, log: Option<PathBuf>) -> i32 {
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("update-host: cannot listen on 127.0.0.1:{port}: {e}");
            return 1;
        }
    };
    println!(
        "update-host: serving {} on http://127.0.0.1:{port}",
        root.display()
    );
    let log = Arc::new(Mutex::new(log.and_then(|p| {
        std::fs::OpenOptions::new().create(true).append(true).open(p).ok()
    })));
    for stream in listener.incoming().flatten() {
        let (root, log) = (root.to_path_buf(), log.clone());
        std::thread::spawn(move || {
            let line = serve(stream, &root, throttle);
            println!("{line}");
            if let Some(f) = log.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                let _ = writeln!(f, "{line}");
                let _ = f.flush();
            }
        });
    }
    0
}

/// Answers one request and returns the log line.
fn serve(mut stream: TcpStream, root: &Path, throttle: Option<u64>) -> String {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(e) => return format!("? -> {e}"),
    });
    let mut request = String::new();
    if reader.read_line(&mut request).is_err() {
        return "? -> unreadable request".into();
    }
    // The headers are read and ignored.
    loop {
        let mut h = String::new();
        match reader.read_line(&mut h) {
            Ok(0) | Err(_) => break,
            Ok(_) if h.trim().is_empty() => break,
            Ok(_) => {}
        }
    }
    let mut parts = request.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let path = target.split('?').next().unwrap_or("");
    let file = local_file(root, path);
    let body = match (method, file.as_ref().and_then(|f| std::fs::read(f).ok())) {
        ("GET", Some(b)) => b,
        _ => {
            let _ =
                stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            return format!("{method} {path} -> 404");
        }
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    if stream.write_all(head.as_bytes()).is_err() {
        return format!("{method} {path} -> 200, client gone");
    }
    // Only large files (the installer) are slowed down; the API answer and the manifest come at once.
    let slow = throttle.filter(|_| body.len() > 1024 * 1024);
    let chunk = 64 * 1024;
    let mut sent = 0usize;
    for piece in body.chunks(chunk) {
        if stream.write_all(piece).is_err() {
            return format!(
                "{method} {path} -> 200, cut off after {sent} of {} bytes",
                body.len()
            );
        }
        sent += piece.len();
        if let Some(rate) = slow {
            std::thread::sleep(Duration::from_secs_f64(piece.len() as f64 / rate.max(1) as f64));
        }
    }
    let _ = stream.flush();
    format!("{method} {path} -> 200, {sent} bytes")
}

/// `/a/b/c` under `root`, refusing anything that would climb out of it.
fn local_file(root: &Path, url_path: &str) -> Option<PathBuf> {
    let rel = PathBuf::from(url_path.trim_start_matches('/'));
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    let p = root.join(rel);
    p.is_file().then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_under_the_root() {
        let root = std::env::temp_dir();
        assert!(local_file(&root, "/../x").is_none());
        assert!(local_file(&root, "/a/../../x").is_none());
        assert!(local_file(&root, "/C:/Windows/win.ini").is_none());
    }
}
