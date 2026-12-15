//! `settings.json` (plans/02-ui.md §7.3): every setting with its default, tolerant loading (an
//! unreadable or newer file is set aside once and defaults are used), atomic saving.

use std::path::Path;

use serde::{Deserialize, Serialize};

pub const SCHEMA: u32 = 1;
const MAX_RECENT: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Placement {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub maximized: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema: u32,
    /// "Use the graphics card to decode video".
    pub hwdec: bool,
    /// "Remember where I stopped".
    pub resume: bool,
    /// "Queue the other files in the folder".
    pub queue_folder: bool,
    /// "Play the next file automatically" (DEC-063): off, every item stops at its end.
    pub autoplay: bool,
    /// "Open files in the window that is already open".
    pub single_window: bool,
    /// Audio output device name from the engine's list; `None` = Windows' default.
    pub audio_device: Option<String>,
    /// "Load subtitle files that match the video's name".
    pub sub_auto_load: bool,
    /// "Show subtitles: Automatically" (true) or "Only when I turn them on" (false).
    pub subs_automatic: bool,
    /// "Check for updates automatically".
    pub check_updates: bool,
    /// Seconds since the Unix epoch of the last automatic check.
    pub last_update_check: u64,
    pub volume: f64,
    pub muted: bool,
    /// The right time label shows the remaining time (true) or the total (false).
    pub show_remaining: bool,
    pub always_on_top: bool,
    pub placement: Option<Placement>,
    pub mini_placement: Option<Placement>,
    /// Most recent first.
    pub recent: Vec<String>,
    /// The photo slideshow's seconds per photo (plans/05-photos.md §1): 2, 4, 8 or 15.
    pub slideshow_seconds: u32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            schema: SCHEMA,
            hwdec: true,
            resume: true,
            queue_folder: true,
            autoplay: true,
            single_window: true,
            audio_device: None,
            sub_auto_load: true,
            subs_automatic: true,
            check_updates: true,
            last_update_check: 0,
            volume: 100.0,
            muted: false,
            show_remaining: true,
            always_on_top: false,
            placement: None,
            mini_placement: None,
            recent: Vec::new(),
            slideshow_seconds: 4,
        }
    }
}

/// What loading found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    Loaded,
    /// No file yet: defaults.
    Missing,
    /// The file could not be read or is from a newer version; it was renamed to `settings.json.bad`.
    SetAside,
}

impl Settings {
    pub fn load(path: &Path) -> (Settings, LoadOutcome) {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return (Settings::default(), LoadOutcome::Missing);
            }
            Err(_) => return (Settings::default(), set_aside(path)),
        };
        match serde_json::from_str::<Settings>(&text) {
            Ok(mut s) if s.schema <= SCHEMA => {
                s.volume = if s.volume.is_finite() {
                    s.volume.clamp(0.0, 100.0)
                } else {
                    100.0
                };
                s.recent.truncate(MAX_RECENT);
                (s, LoadOutcome::Loaded)
            }
            _ => (Settings::default(), set_aside(path)),
        }
    }

    /// Writes to a temporary file and renames it over the old one, so a crash never leaves half a file.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }

    /// Puts `path` first in the recent list (no duplicates, case-insensitive).
    pub fn add_recent(&mut self, path: &str) {
        let lower = path.to_lowercase();
        self.recent.retain(|p| p.to_lowercase() != lower);
        self.recent.insert(0, path.to_string());
        self.recent.truncate(MAX_RECENT);
    }

    pub fn engine_config(&self, cfg: &mut crate::options::EngineConfig) {
        cfg.hwdec = self.hwdec;
        cfg.resume = self.resume;
        cfg.queue_folder = self.queue_folder;
        cfg.autoplay = self.autoplay;
        cfg.volume = self.volume;
        cfg.muted = self.muted;
        cfg.sub_auto = self.sub_auto_load;
        cfg.subs_automatic = self.subs_automatic;
        cfg.audio_device = self.audio_device.clone();
    }
}

fn set_aside(path: &Path) -> LoadOutcome {
    let bad = path.with_extension("json.bad");
    let _ = std::fs::remove_file(&bad);
    let _ = std::fs::rename(path, &bad);
    LoadOutcome::SetAside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_tolerance() {
        let dir = std::env::temp_dir().join(format!("mf-settings-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("settings.json");
        let mut s = Settings {
            volume: 42.0,
            ..Default::default()
        };
        s.add_recent("C:\\a.mkv");
        s.add_recent("C:\\b.mkv");
        s.add_recent("c:\\A.MKV");
        assert_eq!(s.recent.len(), 2);
        s.save(&p).unwrap();
        let (back, outcome) = Settings::load(&p);
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(back, s);
        std::fs::write(&p, "{ not json").unwrap();
        let (d, outcome) = Settings::load(&p);
        assert_eq!(outcome, LoadOutcome::SetAside);
        assert_eq!(d, Settings::default());
        assert!(p.with_extension("json.bad").exists());
        std::fs::write(&p, r#"{"schema": 99}"#).unwrap();
        assert_eq!(Settings::load(&p).1, LoadOutcome::SetAside);
        std::fs::write(&p, r#"{"volume": 55, "unknown_future_key": 1}"#).unwrap();
        let (partial, outcome) = Settings::load(&p);
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(partial.volume, 55.0);
        assert!(partial.hwdec);
        // A file from before a setting existed gets its default.
        assert!(partial.autoplay);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
