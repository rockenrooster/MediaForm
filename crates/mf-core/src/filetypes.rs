//! The one table of file types (plans/03-platform-release.md §4.1, plans/05-photos.md §4). Registration, the Open
//! dialog's filter and drop classification all read it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    /// A still picture, shown by the photo view (plans/05-photos.md).
    Image,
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

/// Still pictures, registered (plans/05-photos.md §4). GIF is not here: GIFs are films and play in the engine.
pub const IMAGE: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "bmp", "dib", "tif", "tiff", "webp", "heic", "heif", "hif", "avif",
    "jxr", "wdp", "ico",
];

/// Camera RAW: shown when chosen or dropped (Windows' Raw Image Extension decodes them), never registered.
pub const RAW: &[&str] = &[
    "dng", "cr2", "cr3", "nef", "arw", "orf", "rw2", "raf", "pef", "srw",
];

pub const SUBTITLES: &[&str] = &["srt", "ass", "ssa", "sub", "vtt", "sup", "idx"];

fn ext(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn kind_of(path: &str) -> Option<Kind> {
    let e = ext(path);
    let e = e.as_str();
    if VIDEO.contains(&e) {
        Some(Kind::Video)
    } else if AUDIO.contains(&e) {
        Some(Kind::Audio)
    } else if IMAGE.contains(&e) || RAW.contains(&e) {
        Some(Kind::Image)
    } else {
        None
    }
}

/// A still picture for the photo view.
pub fn is_photo(path: &str) -> bool {
    kind_of(path) == Some(Kind::Image)
}

pub fn is_subtitle(path: &str) -> bool {
    SUBTITLES.contains(&ext(path).as_str())
}

/// "*.mp4;*.mkv;…" for a file dialog filter.
pub fn dialog_pattern(kinds: &[Kind]) -> String {
    let mut v: Vec<String> = Vec::new();
    for k in kinds {
        let lists: &[&[&str]] = match k {
            Kind::Video => &[VIDEO],
            Kind::Audio => &[AUDIO],
            Kind::Image => &[IMAGE, RAW],
        };
        for list in lists {
            v.extend(list.iter().map(|e| format!("*.{e}")));
        }
    }
    v.join(";")
}

/// The photo list for one opened photo (plans/05-photos.md §1): the photos in its folder in natural order of path,
/// and where it is among them. A folder that cannot be read gives the photo alone.
pub fn photos_beside(path: &str) -> (Vec<String>, usize) {
    let p = std::path::Path::new(path);
    let mut list: Vec<String> = p
        .parent()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.path().to_string_lossy().into_owned())
        .filter(|f| is_photo(f))
        .collect();
    if !list.iter().any(|f| f.eq_ignore_ascii_case(path)) {
        list.push(path.to_string());
    }
    crate::natural::sort_unique(&mut list);
    let i = list
        .iter()
        .position(|f| f.eq_ignore_ascii_case(path))
        .unwrap_or(0);
    (list, i)
}

/// A path `expand_photo_folders` has to look at: no extension MediaForm opens, so most likely a folder. Asking the
/// file system may wait for a network's timeout, so callers on the UI thread ask on another one.
pub fn may_be_folder(path: &str) -> bool {
    kind_of(path).is_none() && !is_subtitle(path) && !path.contains("://")
}

/// An opened folder queues its videos and music (the engine's `directory-filter-types`). A folder that holds photos and
/// nothing else to play (no videos, no music, no folders) becomes its photos instead, in natural order, for the photo
/// view. Other paths stay as they are; only paths that `may_be_folder` are looked at.
pub fn expand_photo_folders(paths: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        let photos = (may_be_folder(&p) && std::path::Path::new(&p).is_dir())
            .then(|| photos_only(&p))
            .flatten();
        match photos {
            Some(list) => out.extend(list),
            None => out.push(p),
        }
    }
    out
}

/// The photos of `dir` when it holds nothing else MediaForm opens; `None` otherwise or when it cannot be read.
fn photos_only(dir: &str) -> Option<Vec<String>> {
    let mut photos = Vec::new();
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() {
            return None;
        }
        let p = e.path().to_string_lossy().into_owned();
        match kind_of(&p) {
            Some(Kind::Image) => photos.push(p),
            Some(_) => return None,
            None => {}
        }
    }
    if photos.is_empty() {
        return None;
    }
    crate::natural::sort_unique(&mut photos);
    Some(photos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify() {
        assert_eq!(kind_of("C:\\a\\B.MKV"), Some(Kind::Video));
        assert_eq!(kind_of("song.flac"), Some(Kind::Audio));
        assert_eq!(kind_of("IMG_0001.HEIC"), Some(Kind::Image));
        assert_eq!(kind_of("raw.CR3"), Some(Kind::Image));
        assert_eq!(kind_of("clip.gif"), None);
        assert_eq!(kind_of("C:\\a.b\\noext"), None);
        assert_eq!(kind_of("notes.txt"), None);
        assert!(is_subtitle("x.SRT"));
        assert!(dialog_pattern(&[Kind::Audio]).starts_with("*.mp3;"));
        assert!(dialog_pattern(&[Kind::Image]).contains("*.heic;"));
    }

    #[test]
    fn photos_beside_a_photo() {
        let dir = std::env::temp_dir().join(format!("mf-photos-beside-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        for n in [
            "b10.jpg", "b2.JPG", "a.png", "clip.mp4", "song.mp3", "anim.gif", "c.heic",
        ] {
            let _ = std::fs::write(dir.join(n), b"x");
        }
        let _ = std::fs::create_dir_all(dir.join("sub.jpg"));
        let opened = dir.join("b2.JPG").to_string_lossy().into_owned();
        let (list, i) = photos_beside(&opened);
        let names: Vec<String> = list
            .iter()
            .map(|f| f.rsplit(['\\', '/']).next().unwrap_or("").to_string())
            .collect();
        assert_eq!(names, ["a.png", "b2.JPG", "b10.jpg", "c.heic"]);
        assert_eq!(i, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_of_photos_alone_becomes_its_photos() {
        let root = std::env::temp_dir().join(format!("mf-photo-folders-{}", std::process::id()));
        let (photos, album, nested) = (root.join("photos"), root.join("album"), root.join("nested"));
        for d in [&photos, &album, &nested.join("sub")] {
            let _ = std::fs::create_dir_all(d);
        }
        for (d, n) in [
            (&photos, "b10.jpg"),
            (&photos, "b2.png"),
            (&photos, "desktop.ini"),
            (&album, "01.mp3"),
            (&album, "cover.jpg"),
            (&nested, "a.jpg"),
        ] {
            let _ = std::fs::write(d.join(n), b"x");
        }
        let s = |p: &std::path::Path| p.to_string_lossy().into_owned();
        let file = s(&album.join("01.mp3"));
        let out = expand_photo_folders(vec![s(&photos), s(&album), s(&nested), file.clone()]);
        let names: Vec<&str> = out
            .iter()
            .map(|f| f.rsplit(['\\', '/']).next().unwrap_or(""))
            .collect();
        // The photo folder becomes its photos; a folder with music, or with folders, stays for the engine.
        assert_eq!(names, ["b2.png", "b10.jpg", "album", "nested", "01.mp3"]);
        assert_eq!(out[4], file);
        // Only folders are looked at: files MediaForm opens, subtitles and addresses never.
        assert!(may_be_folder(&s(&photos)) && may_be_folder("C:\\a.b\\noext"));
        for p in ["x.mkv", "x.srt", "IMG.HEIC", "https://example.com/live"] {
            assert!(!may_be_folder(p), "{p}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
