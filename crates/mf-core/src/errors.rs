//! Failure sentences shown to people (plans/01-engine.md §8). One plain sentence with the file name;
//! the engine's own text goes to the log.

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

/// Replaces the engine's wording with a more specific one when the file system explains the failure.
pub fn refine(message: String, path: &str) -> String {
    if path.is_empty() || path.contains("://") {
        return message;
    }
    let p = Path::new(path);
    let name = file_name(path);
    match std::fs::metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => format!("“{name}” was not found."),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            format!("“{name}” could not be opened: access was denied.")
        }
        Ok(m) if m.len() == 0 => format!("“{name}” is empty."),
        _ => match std::fs::File::open(p) {
            Err(_) => format!("“{name}” could not be opened. Another program may be using it."),
            Ok(_) => message,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wording() {
        assert!(end_file_message(-17, "C:\\a\\b.mkv").contains("“b.mkv” is not a media file"));
        assert!(refine("x".into(), "Z:\\no\\such\\file.mp4").contains("was not found"));
    }
}
