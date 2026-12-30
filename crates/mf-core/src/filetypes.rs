//! The one table of file types (plans/03-platform-release.md §4.1, plans/05-photos.md §4). Registration, the Open
//! dialog's filter and drop classification all read it.

use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
    "jxr", "wdp", "ico", "cur", "jxl", "jp2", "j2k", "tga", "qoi", "dds", "exr", "hdr", "ppm", "pgm", "pbm",
    "pnm", "pcx",
];

/// Shown when chosen or dropped, never registered: camera RAW (Windows' Raw Image Extension decodes them), and pictures
/// whose better home is the program that made them. Left out of the extensions Windows' RAW decoder names are those
/// that mostly mean something else (`raw`, `cap`, `ptx`, `eip`, `ari`).
pub const RAW: &[&str] = &[
    "dng", "cr2", "cr3", "crw", "nef", "nrw", "arw", "sr2", "srf", "orf", "ori", "rw2", "rwl", "raf", "pef",
    "srw", "3fr", "fff", "erf", "kdc", "dcr", "k25", "mef", "mos", "iiq", "mrw", "x3f", "psd", "pam", "pfm",
    "sgi", "j2c", "jpc", "jpf", "jpx",
];

/// The pictures above that Windows cannot decode and the engine can (DEC-070).
pub const BY_ENGINE: &[&str] = &[
    "jp2", "j2k", "j2c", "jpc", "jpf", "jpx", "tga", "qoi", "dds", "exr", "hdr", "pfm", "ppm", "pgm", "pbm",
    "pnm", "pam", "pcx", "sgi", "psd",
];

/// The types whose thumbnails in Explorer MediaForm draws (DEC-072): those that Windows cannot decode.
pub fn own_thumbnails() -> impl Iterator<Item = &'static str> {
    std::iter::once("jxl").chain(BY_ENGINE.iter().copied())
}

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

/// A picture for the engine's decoders.
pub fn by_engine(path: &str) -> bool {
    BY_ENGINE.contains(&ext(path).as_str())
}

/// A camera RAW file, for Windows' Raw Image Extension.
pub fn is_raw(path: &str) -> bool {
    RAW.contains(&ext(path).as_str()) && !by_engine(path)
}

pub fn is_jxl(path: &str) -> bool {
    ext(path) == "jxl"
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

/// A path `expand` has to look at: no extension MediaForm opens, so most likely a folder (or a shortcut). Asking the file
/// system may wait for a network's timeout, so callers on the UI thread ask on another one.
pub fn may_be_folder(path: &str) -> bool {
    kind_of(path).is_none() && !is_subtitle(path) && !path.contains("://")
}

/// What an open plays: the files the user chose, with the folders among them replaced by the files they hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opening {
    pub files: Vec<String>,
    /// The ones the user chose themselves (the recent list takes only these).
    pub chosen: Vec<String>,
}

impl Opening {
    /// Some of the files come from a folder (`Player::open_list`).
    pub fn from_folder(&self) -> bool {
        self.files.len() != self.chosen.len()
    }
}

impl From<Vec<String>> for Opening {
    /// Files as they were chosen; nothing is looked into.
    fn from(files: Vec<String>) -> Opening {
        Opening {
            chosen: files.clone(),
            files,
        }
    }
}

/// Files opened together, by what becomes of each kind. The media plays; photos have a view of their own, and among media
/// they would stop the queue for good (the engine holds a picture until someone moves on); subtitles belong to a video.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sorted {
    pub media: Opening,
    pub photos: Vec<String>,
    pub subtitles: Vec<String>,
}

impl Opening {
    pub fn sort(self) -> Sorted {
        let mut out = Sorted::default();
        for f in self.files {
            if is_photo(&f) {
                out.photos.push(f);
            } else if is_subtitle(&f) {
                out.subtitles.push(f);
            } else {
                out.media.files.push(f);
            }
        }
        out.media.chosen = self.chosen;
        out.media.chosen.retain(|f| !is_photo(f) && !is_subtitle(f));
        out
    }
}

impl Sorted {
    /// The video the set's subtitles are for, when it holds just one. Among several the engine finds the subtitles of
    /// each by their names.
    pub fn video(&self) -> Option<&String> {
        let mut videos = self
            .media
            .files
            .iter()
            .filter(|f| kind_of(f) != Some(Kind::Audio));
        match (videos.next(), videos.next()) {
            (Some(one), None) if !self.subtitles.is_empty() => Some(one),
            _ => None,
        }
    }
}

/// How long and how far a folder's tree is read before the rest of it is left to the engine, folder by folder.
const WALK_TIME: Duration = Duration::from_secs(2);
const WALK_FILES: usize = 10_000;
const WALK_DEPTH: usize = 20;

/// Looks into the folders among `paths` (DEC-068). A folder becomes the videos and music of its whole tree, each folder's
/// own files first and then its sub-folders, in natural order; a tree with photos and nothing else to play becomes its
/// photos, for the photo view. A folder with neither stays: the engine fails it, and `errors::explain` says why. Only
/// paths that `may_be_folder` are looked at.
pub fn expand(paths: Vec<String>) -> Opening {
    expand_within(paths, Instant::now() + WALK_TIME, WALK_FILES)
}

fn expand_within(paths: Vec<String>, until: Instant, most: usize) -> Opening {
    let mut out = Opening::default();
    for p in paths {
        let mut found = Walk {
            until,
            most,
            media: Vec::new(),
            photos: Vec::new(),
            links: Vec::new(),
            cut: false,
        };
        if may_be_folder(&p) && Path::new(&p).is_dir() {
            found.folder(Path::new(&p), 0);
        }
        if found.media.iter().any(|f| kind_of(f).is_some()) {
            out.files.append(&mut found.media);
        } else if !found.cut && !found.photos.is_empty() {
            crate::natural::sort_unique(&mut found.photos);
            out.files.append(&mut found.photos);
        } else {
            out.files.push(p.clone());
            out.chosen.push(p);
        }
    }
    out
}

struct Walk {
    until: Instant,
    most: usize,
    /// Videos and music in playing order, and the folders not read once the walk was `cut`.
    media: Vec<String>,
    photos: Vec<String>,
    /// Where the links followed so far lead: each is followed once, and never back up the tree.
    links: Vec<PathBuf>,
    cut: bool,
}

impl Walk {
    fn folder(&mut self, dir: &Path, depth: usize) {
        const HIDDEN: u32 = 0x2;
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        for e in entries.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            // Names with a leading dot are left out, as the engine does (`._song.mp3` from a Mac is not a song).
            if e.file_name().as_encoded_bytes().first() == Some(&b'.') {
                continue;
            }
            let path = e.path();
            let mut is_folder = kind.is_dir();
            if kind.is_symlink() {
                is_folder = std::fs::metadata(&path).is_ok_and(|m| m.is_dir());
                if is_folder {
                    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_default();
                    let to = real(&path);
                    if self.links.contains(&to) || real(dir).starts_with(&to) {
                        continue;
                    }
                    self.links.push(to);
                }
            }
            let name = path.to_string_lossy().into_owned();
            if is_folder {
                // Hidden folders stay out: a drive's recycle bin and its system folder. (The listing brings the
                // attributes along; no file is opened for them.)
                if !e.metadata().is_ok_and(|m| m.file_attributes() & HIDDEN != 0) {
                    folders.push(name);
                }
                continue;
            }
            match kind_of(&name) {
                Some(Kind::Image) => self.photos.push(name),
                Some(_) => files.push(name),
                None => {}
            }
        }
        files.sort_by(|a, b| crate::natural::cmp(a, b));
        folders.sort_by(|a, b| crate::natural::cmp(a, b));
        self.media.append(&mut files);
        for f in folders {
            if self.cut
                || depth >= WALK_DEPTH
                || self.media.len() >= self.most
                || Instant::now() >= self.until
            {
                self.cut = true;
                self.media.push(f);
            } else {
                self.folder(Path::new(&f), depth + 1);
            }
        }
    }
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
        assert_eq!(kind_of("a.JXL"), Some(Kind::Image));
        assert!(is_jxl("a.JXL") && !by_engine("a.jxl") && by_engine("b.Tga") && !by_engine("c.jpg"));
        // Whatever the engine decodes is a photo, and no extension is in two lists.
        assert!(BY_ENGINE.iter().all(|e| IMAGE.contains(e) || RAW.contains(e)));
        let mut all: Vec<&str> = [VIDEO, AUDIO, IMAGE, RAW, SUBTITLES].concat();
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n);
    }

    #[test]
    fn a_set_is_sorted_by_kind() {
        let set = |files: &[&str]| {
            let files: Vec<String> = files.iter().map(|f| f.to_string()).collect();
            Opening::from(files).sort()
        };
        let all = set(&["a.jpg", "film.en.srt", "film.mkv", "song.flac", "b.HEIC"]);
        assert_eq!(all.media.files, ["film.mkv", "song.flac"]);
        assert_eq!(all.media.chosen, all.media.files);
        assert_eq!(all.photos, ["a.jpg", "b.HEIC"]);
        assert_eq!(all.subtitles, ["film.en.srt"]);
        // One video, whatever else is there, or a file of a type MediaForm does not know: the subtitles are for it.
        assert_eq!(all.video(), Some(&"film.mkv".to_string()));
        assert_eq!(
            set(&["cover.jpg", "film.mkv", "x.srt", "y.ass"]).video(),
            Some(&"film.mkv".to_string())
        );
        assert_eq!(set(&["film.xyz", "x.srt"]).video(), Some(&"film.xyz".to_string()));
        // Of two videos each finds its own by name. A song has none; without subtitles there is nothing to add;
        // subtitles alone are nothing to play.
        assert_eq!(set(&["a.mkv", "b.mkv", "a.srt"]).video(), None);
        assert_eq!(set(&["song.mp3", "x.srt"]).video(), None);
        assert_eq!(set(&["film.mkv"]).video(), None);
        let alone = set(&["x.srt", "y.vtt"]);
        assert!(alone.media.files.is_empty() && alone.photos.is_empty() && alone.video().is_none());
        // What came from a folder is not what the user chose.
        let folder = Opening {
            files: vec!["1.mkv".into(), "2.mkv".into(), "x.srt".into()],
            chosen: vec!["x.srt".into()],
        };
        assert!(folder.sort().media.from_folder());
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

    /// A tree of files under a fresh temporary folder, and the paths of `expand`'s result relative to it.
    fn tree(name: &str, files: &[&str]) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("mf-{name}-{}", std::process::id()));
        for f in files {
            let p = root.join(f);
            let _ = std::fs::create_dir_all(p.parent().unwrap());
            let _ = std::fs::write(p, b"x");
        }
        root
    }

    fn under(root: &Path, o: &[String]) -> Vec<String> {
        o.iter()
            .map(|f| {
                f.strip_prefix(&*root.to_string_lossy())
                    .unwrap_or(f)
                    .replace('\\', "/")
            })
            .collect()
    }

    #[test]
    fn a_folder_becomes_what_its_whole_tree_plays() {
        let root = tree(
            "expand",
            &[
                "show/Movie.mkv",
                "show/cover.jpg",
                "show/._Movie.mkv",
                "show/Extras/making of.mp4",
                "show/Season 10/e1.mkv",
                "show/Season 2/e10.mkv",
                "show/Season 2/e9.mkv",
                "show/Notes/readme.txt",
                "photos/b10.jpg",
                "photos/b2.png",
                "photos/desktop.ini",
                "photos/day two/a.jpg",
                "nothing/readme.txt",
                "song.mp3",
            ],
        );
        let p = |n: &str| root.join(n).to_string_lossy().into_owned();
        // A hidden folder, as a drive's recycle bin is, and a link that leads back to the opened folder.
        let _ = std::fs::create_dir_all(root.join("show/$Bin"));
        let _ = std::fs::write(root.join("show/$Bin/deleted.mp4"), b"x");
        let run = |args: &[&str]| std::process::Command::new("cmd").arg("/c").args(args).output();
        assert!(run(&["attrib", "+h", &p("show/$Bin").replace('/', "\\")]).is_ok_and(|o| o.status.success()));
        let link = run(&[
            "mklink",
            "/J",
            &p("show/Extras/back").replace('/', "\\"),
            &p("show").replace('/', "\\"),
        ]);
        assert!(link.is_ok_and(|o| o.status.success()));
        // The film first, then its sub-folders; no folder is left in the queue, nor the cover, nor the Mac's leftovers.
        let show = expand(vec![p("show"), p("song.mp3")]);
        assert_eq!(
            under(&root, &show.files),
            [
                "/show/Movie.mkv",
                "/show/Extras/making of.mp4",
                "/show/Season 2/e9.mkv",
                "/show/Season 2/e10.mkv",
                "/show/Season 10/e1.mkv",
                "/song.mp3",
            ]
        );
        assert!(show.from_folder() && show.chosen == [p("song.mp3")]);
        // Photos and nothing to play: the photos, sub-folders included.
        let photos = expand(vec![p("photos")]);
        assert_eq!(
            under(&root, &photos.files),
            ["/photos/b2.png", "/photos/b10.jpg", "/photos/day two/a.jpg"]
        );
        // Neither: the folder itself, for the engine to fail and `errors::explain` to word.
        assert_eq!(expand(vec![p("nothing")]), Opening::from(vec![p("nothing")]));
        // Out of time (or of room): what is not read yet stays as folders, in order, and nothing is lost.
        let cut = expand_within(vec![p("show")], Instant::now(), WALK_FILES);
        assert_eq!(
            under(&root, &cut.files),
            [
                "/show/Movie.mkv",
                "/show/Extras",
                "/show/Notes",
                "/show/Season 2",
                "/show/Season 10",
            ]
        );
        // Only folders are looked at: files MediaForm opens, subtitles and addresses never.
        assert!(may_be_folder(&p("show")) && may_be_folder("C:\\a.b\\noext"));
        for f in ["x.mkv", "x.srt", "IMG.HEIC", "https://example.com/live"] {
            assert!(!may_be_folder(f), "{f}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
