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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_suffix() {
        let p = Paths::for_instance(Some("dev".into()));
        assert!(p.data.ends_with("MediaForm.dev"));
        assert!(p.local.ends_with("MediaForm.dev"));
        let p = Paths::for_instance(None);
        assert!(p.data.ends_with("MediaForm"));
    }
}
