//! The one table of file types (plans/03-platform-release.md §4.1). Registration, the Open dialog's filter
//! and drop classification all read it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
}

pub const VIDEO: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "mov", "avi", "wmv", "asf", "flv", "f4v", "mpg", "mpeg", "m1v", "m2v",
    "vob", "ts", "m2ts", "mts", "mxf", "ogv", "ogm", "3gp", "3g2", "divx", "rm", "rmvb", "dv", "nut", "wtv",
];

pub const AUDIO: &[&str] = &[
    "mp3", "m4a", "m4b", "aac", "flac", "wav", "ogg", "oga", "opus", "wma", "ape", "wv", "mka", "ac3",
    "eac3", "dts", "mlp", "tta", "tak", "mpc", "aiff", "aif", "amr", "au", "caf", "dsf", "dff", "spx", "ra",
    "mp2",
];

pub const SUBTITLES: &[&str] = &["srt", "ass", "ssa", "sub", "vtt", "sup", "idx"];

fn ext(path: &str) -> String {
    path.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn kind_of(path: &str) -> Option<Kind> {
    let e = ext(path);
    if VIDEO.contains(&e.as_str()) {
        Some(Kind::Video)
    } else if AUDIO.contains(&e.as_str()) {
        Some(Kind::Audio)
    } else {
        None
    }
}

pub fn is_subtitle(path: &str) -> bool {
    SUBTITLES.contains(&ext(path).as_str())
}

/// "*.mp4;*.mkv;…" for a file dialog filter.
pub fn dialog_pattern(kinds: &[Kind]) -> String {
    let mut v: Vec<String> = Vec::new();
    for k in kinds {
        let list = if *k == Kind::Video { VIDEO } else { AUDIO };
        v.extend(list.iter().map(|e| format!("*.{e}")));
    }
    v.join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify() {
        assert_eq!(kind_of("C:\\a\\B.MKV"), Some(Kind::Video));
        assert_eq!(kind_of("song.flac"), Some(Kind::Audio));
        assert_eq!(kind_of("notes.txt"), None);
        assert!(is_subtitle("x.SRT"));
        assert!(dialog_pattern(&[Kind::Audio]).starts_with("*.mp3;"));
    }
}
