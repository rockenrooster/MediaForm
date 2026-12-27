//! Where MediaForm keeps its state (PLAN §4.5, D11). The program folder is never written.

use std::path::{Path, PathBuf};

pub const PRODUCT: &str = "MediaForm";

/// The development-instance name from `MEDIAFORM_DEV`, if set and well-formed (letters, digits,
/// `-` and `_`, at most 32 characters). Anything else is ignored, so a typo cannot make the app
/// write into an unexpected folder.
pub fn dev_instance() -> Option<String> {
    let name = std::env::var("MEDIAFORM_DEV").ok()?;
    let ok = !name.is_empty()
        && name.len() <= 32
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then_some(name)
}

#[derive(Clone, Debug)]
pub struct Paths {
    /// `%APPDATA%\MediaForm[.dev]`: settings, resume positions, logs, update downloads.
    pub data: PathBuf,
    /// `%LOCALAPPDATA%\MediaForm[.dev]`: the shader cache.
    pub local: PathBuf,
    pub dev: Option<String>,
}

impl Paths {
    pub fn from_env() -> Paths {
        Self::for_instance(dev_instance())
    }

    pub fn for_instance(dev: Option<String>) -> Paths {
        let folder = match &dev {
            Some(name) => format!("{PRODUCT}.{name}"),
            None => PRODUCT.to_string(),
        };
        let roaming = env_dir("APPDATA").unwrap_or_else(std::env::temp_dir);
        let local = env_dir("LOCALAPPDATA").unwrap_or_else(std::env::temp_dir);
        Paths {
            data: roaming.join(&folder),
            local: local.join(&folder),
            dev,
        }
    }

    /// Folders under an arbitrary root (tests).
    pub fn rooted(root: &Path) -> Paths {
        Paths {
            data: root.join("data"),
            local: root.join("local"),
            dev: Some("test".into()),
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.data.join("settings.json")
    }
    pub fn watch_later(&self) -> PathBuf {
        self.data.join("watch_later")
    }
    pub fn logs(&self) -> PathBuf {
        self.data.join("logs")
    }
    pub fn error_log(&self) -> PathBuf {
        self.data.join("error.log")
    }
    pub fn updates(&self) -> PathBuf {
        self.data.join("updates")
    }
    pub fn dev_timing_log(&self) -> PathBuf {
        self.data.join("dev-timing.log")
    }
    pub fn shader_cache(&self) -> PathBuf {
        self.local.join("shader_cache")
    }

    /// Creates the folders that must exist before the engine starts.
    pub fn ensure(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data)?;
        std::fs::create_dir_all(self.watch_later())?;
        std::fs::create_dir_all(self.logs())?;
        std::fs::create_dir_all(self.shader_cache())?;
        Ok(())
    }
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// A path without the `\\?\` that some programs put before one, and with backslashes: `\\?\C:\a` is `C:\a`, and
/// `\\?\UNC\server\share` is `\\server\share`. Anything else that begins so (a volume by its number, a pipe) stays.
fn bare(path: &str) -> String {
    let path = path.replace('/', r"\");
    let Some(rest) = path.strip_prefix(r"\\?\") else {
        return path;
    };
    match rest.strip_prefix(r"UNC\") {
        Some(share) => format!(r"\\{share}"),
        None if rest.as_bytes().get(1) == Some(&b':') => rest.to_string(),
        None => path,
    }
}

/// The form in which a path goes to the engine, which is the one it reports back: the recent files, the names of resume
/// entries and of subtitles that are loaded already then agree with it. An address stays as it is, and a path too long
/// to do without the prefix keeps it.
pub fn plain(path: &str) -> String {
    const MAX_PATH: usize = 260;
    if path.contains("://") {
        return path.to_string();
    }
    let bare = bare(path);
    if bare.encode_utf16().count() < MAX_PATH {
        bare
    } else {
        path.replace('/', r"\")
    }
}

/// Whether two paths name the same file, whatever form each is in.
pub fn same(a: &str, b: &str) -> bool {
    bare(a).to_lowercase() == bare(b).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_has_one_form() {
        let forms = [
            (r"C:\a\b.mkv", r"C:\a\b.mkv"),
            ("C:/a/b c.mkv", r"C:\a\b c.mkv"),
            (r"\\?\C:\a\b.mkv", r"C:\a\b.mkv"),
            (r"\\?\UNC\server\share\b.mkv", r"\\server\share\b.mkv"),
            ("//server/share/b.mkv", r"\\server\share\b.mkv"),
            // As they are: a pipe, a volume by its number, an address.
            (r"\\.\pipe\x", r"\\.\pipe\x"),
            (r"\\?\Volume{0}\b.mkv", r"\\?\Volume{0}\b.mkv"),
            ("https://example.com/a/b", "https://example.com/a/b"),
        ];
        for (given, want) in forms {
            assert_eq!(plain(given), want);
        }
        let deep = format!(r"C:\{}\b.mkv", "a".repeat(300));
        let long = format!(r"\\?\{deep}");
        assert_eq!(plain(&long), long);
        assert!(same(&long, &deep) && same(r"\\?\C:\Ü\A.mkv", "c:/ü/a.MKV"));
        assert!(!same(r"C:\a.mkv", r"D:\a.mkv"));
    }

    #[test]
    fn dev_suffix() {
        let p = Paths::for_instance(Some("dev".into()));
        assert!(p.data.ends_with("MediaForm.dev"));
        assert!(p.local.ends_with("MediaForm.dev"));
        let p = Paths::for_instance(None);
        assert!(p.data.ends_with("MediaForm"));
    }
}
