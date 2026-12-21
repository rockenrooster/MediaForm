//! Failure sentences shown to people (plans/01-engine.md §8). One plain sentence with the file name;
//! the engine's own text goes to the log.

use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::Path;

use crate::state::file_name;

const LOADING_FAILED: i32 = -13;
const AO_INIT_FAILED: i32 = -14;
const VO_INIT_FAILED: i32 = -15;
const NOTHING_TO_PLAY: i32 = -16;
const UNKNOWN_FORMAT: i32 = -17;

/// The sentence for an `END_FILE` error code.
pub fn end_file_message(code: i32, path: &str) -> String {
    let name = file_name(path);
    let name = if name.is_empty() {
        "The file".to_string()
    } else {
        format!("“{name}”")
    };
    match code {
        NOTHING_TO_PLAY => format!("{name} has no audio or video that MediaForm can play."),
        UNKNOWN_FORMAT => format!("{name} is not a media file, or it is damaged."),
        AO_INIT_FAILED => "The audio device could not be opened.".to_string(),
        VO_INIT_FAILED => "The video could not be shown.".to_string(),
        LOADING_FAILED => format!("{name} could not be opened. It may be damaged or not a media file."),
        _ => format!("{name} could not be played."),
    }
}

/// What the file system says about a file that failed: a sentence better than the engine's, and whether trying again may
/// help. `None` when it has nothing to add.
pub fn explain(path: &str) -> Option<(String, bool)> {
    if path.is_empty() || path.contains("://") {
        return None;
    }
    let p = Path::new(path);
    let name = file_name(path);
    let in_use = || {
        (
            format!("“{name}” could not be opened. Another program may be using it."),
            true,
        )
    };
    let m = match std::fs::metadata(p) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Some((format!("“{name}” was not found."), true)),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => {
            return Some((format!("“{name}” could not be opened: access was denied."), false));
        }
        Err(_) => return Some(in_use()),
    };
    if m.is_dir() {
        return Some((format!("“{name}” holds nothing MediaForm can play."), false));
    }
    if m.len() == 0 {
        return Some((format!("“{name}” is empty. It may still be downloading."), true));
    }
    match File::open(p) {
        Err(_) => Some(in_use()),
        Ok(f) if unfinished(&mut &f, m.len()) => Some((
            format!("“{name}” is incomplete. It may still be downloading."),
            true,
        )),
        Ok(_) => None,
    }
}

/// A download or a copy under way, as far as the file itself shows it: its start is still blank (space set aside), or it
/// is an MP4 (or a relative) that ends before its index. The index (`moov`) is often the last thing in the file, and
/// nothing plays without it. Reads the first bytes and the heads of the file's top-level boxes.
fn unfinished(f: &mut (impl Read + Seek), len: u64) -> bool {
    let mut head = Vec::new();
    if f.take(4096).read_to_end(&mut head).is_err() {
        return false;
    }
    if head.iter().all(|b| *b == 0) {
        return true;
    }
    if head.get(4..8) != Some(b"ftyp") {
        return false;
    }
    let mut at = 0u64;
    // A whole film has a handful of boxes; one made of thousands of fragments has its index before them.
    for _ in 0..1000 {
        let mut b = [0u8; 16];
        if at + 16 > len {
            return true;
        }
        if f.seek(SeekFrom::Start(at)).is_err() || f.read_exact(&mut b).is_err() {
            return false;
        }
        let size = match u32::from_be_bytes([b[0], b[1], b[2], b[3]]) {
            // "To the end of the file", or the blank rest of a file whose space was set aside.
            0 => len - at,
            1 => u64::from_be_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]),
            n => n as u64,
        };
        if &b[4..8] == b"moov" {
            return at.saturating_add(size) > len;
        }
        at = at.saturating_add(size.max(8));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wording() {
        assert!(end_file_message(-17, "C:\\a\\b.mkv").contains("“b.mkv” is not a media file"));
        let (text, again) = explain("Z:\\no\\such\\file.mp4").unwrap();
        assert!(text.contains("was not found") && again);
        assert_eq!(explain("https://example.com/a.mp4"), None);
        // A folder is not "empty", nor in use by another program, whatever its size reads.
        let (text, again) = explain(&std::env::temp_dir().to_string_lossy()).unwrap();
        assert!(
            text.contains("holds nothing MediaForm can play") && !again,
            "{text}"
        );
    }

    #[test]
    fn a_download_under_way_is_told_from_a_damaged_file() {
        let part = |kind: &[u8; 4], body: usize| {
            let mut v = ((8 + body) as u32).to_be_bytes().to_vec();
            v.extend_from_slice(kind);
            v.resize(8 + body, 7);
            v
        };
        let is = |bytes: &[u8]| unfinished(&mut std::io::Cursor::new(bytes), bytes.len() as u64);
        let film = [part(b"ftyp", 24), part(b"mdat", 5000), part(b"moov", 400)].concat();
        // Whole, it is something else that is wrong; cut anywhere before its index ends, it is unfinished.
        assert!(!is(&film));
        for n in [20, 40, 3000, film.len() - 300] {
            assert!(is(&film[..n]), "cut at {n}");
        }
        // Space set aside: blank from the start, or from where the download has got to.
        assert!(is(&[0; 9000]));
        let mut ahead = film[..32].to_vec();
        ahead.resize(film.len(), 0);
        assert!(is(&ahead));
        assert!(!is(b"plain text is not a film at all"));
    }
}
