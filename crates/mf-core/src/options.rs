//! The engine's start-up options (plans/01-engine.md §4) and starting a core with them.

use std::path::PathBuf;
use std::time::Instant;

use mf_engine::{EngineError, Handle, MpvError};

/// What the options depend on: folders and the user's settings.
#[derive(Clone, Debug)]
pub struct EngineConfig {
    pub watch_later_dir: PathBuf,
    pub shader_cache_dir: PathBuf,
    pub screenshot_dir: PathBuf,
    pub hwdec: bool,
    pub queue_folder: bool,
    /// Play the next item when one ends (DEC-063).
    pub autoplay: bool,
    pub resume: bool,
    pub volume: f64,
    pub muted: bool,
    pub sub_auto: bool,
    pub subs_automatic: bool,
    pub audio_device: Option<String>,
    /// Extra options for tests and the thumbnail core, applied last.
    pub extra: Vec<(String, String)>,
}

impl EngineConfig {
    pub fn new(watch_later_dir: PathBuf, shader_cache_dir: PathBuf, screenshot_dir: PathBuf) -> EngineConfig {
        EngineConfig {
            watch_later_dir,
            shader_cache_dir,
            screenshot_dir,
            hwdec: true,
            queue_folder: true,
            autoplay: true,
            resume: true,
            volume: 100.0,
            muted: false,
            sub_auto: true,
            subs_automatic: true,
            audio_device: None,
            extra: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptionSpec {
    pub name: String,
    pub value: String,
    /// Start-up fails if the engine rejects a `must` option.
    pub must: bool,
}

fn opt(name: &str, value: impl Into<String>, must: bool) -> OptionSpec {
    OptionSpec {
        name: name.to_string(),
        value: value.into(),
        must,
    }
}

fn yes_no(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

/// The engine's `keep-open` for "Play the next file automatically" (DEC-063): "yes" holds only the queue's last item on
/// its last frame; "always" holds every item, so the queue never moves on by itself. Also set at run time.
pub fn keep_open(autoplay: bool) -> &'static str {
    if autoplay { "yes" } else { "always" }
}

/// The options set between `mpv_create` and `mpv_initialize`, in order.
pub fn startup_options(cfg: &EngineConfig) -> Vec<OptionSpec> {
    let mut v = vec![
        opt("config", "no", true),
        opt("load-scripts", "no", true),
        opt("osc", "no", false),
        opt("load-stats-overlay", "no", false),
        opt("load-commands", "no", false),
        opt("load-auto-profiles", "no", false),
        opt("load-select", "no", false),
        opt("load-context-menu", "no", false),
        opt("load-positioning", "no", false),
        opt("ytdl", "no", false),
        opt("input-default-bindings", "no", false),
        opt("input-builtin-drag-and-drop", "no", false),
        opt("input-media-keys", "no", false),
        opt("media-controls", "no", false),
        opt("terminal", "no", false),
        opt("msg-level", "all=warn", false),
        opt("vo", "libmpv", true),
        opt("hwdec", if cfg.hwdec { "auto" } else { "no" }, false),
        opt("idle", "yes", true),
        opt("keep-open", keep_open(cfg.autoplay), false),
        opt("force-window", "no", false),
        opt(
            "autocreate-playlist",
            if cfg.queue_folder { "same" } else { "no" },
            false,
        ),
        // The folder queue takes the same file types MediaForm registers and opens (filetypes.rs), not the engine's
        // shorter built-in lists (which leave out asf, vob and dv, for example).
        opt("video-exts", crate::filetypes::VIDEO.join(","), false),
        opt("audio-exts", crate::filetypes::AUDIO.join(","), false),
        // An opened or dropped folder queues its videos and music only. The engine's default also takes pictures,
        // archives and playlists: an album's cover.jpg became a queue item that held the picture for good
        // (image-display-duration=inf). Photos have their own view (plans/05-photos.md). MediaForm reads folders itself
        // (filetypes::expand); this is for the ones it leaves to the engine.
        opt("directory-filter-types", "video,audio", false),
        // Never: the engine would write entries of its own when a file is replaced, stopped or quit, after MediaForm's
        // policy has decided (`resume::on_leave`), so short clips were resumed too (DEC-069).
        opt("save-position-on-quit", "no", false),
        opt("resume-playback", yes_no(cfg.resume), false),
        opt("watch-later-dir", cfg.watch_later_dir.to_string_lossy(), false),
        opt("watch-later-options", "start", false),
        opt(
            "gpu-shader-cache-dir",
            cfg.shader_cache_dir.to_string_lossy(),
            false,
        ),
        opt("audio-client-name", "MediaForm", false),
        opt("volume", format!("{}", cfg.volume.clamp(0.0, 100.0)), false),
        opt("mute", yes_no(cfg.muted), false),
        opt("volume-max", "100", false),
        opt("screenshot-dir", cfg.screenshot_dir.to_string_lossy(), false),
        opt("screenshot-format", "png", false),
        // With milliseconds: the engine never overwrites and, without `%n` in the template, refuses a name that
        // exists, so two frames of the same second (stepping frame by frame) kept only the first.
        opt("screenshot-template", "%F-%wH.%wM.%wS.%wT", false),
        opt("sub-auto", if cfg.sub_auto { "fuzzy" } else { "no" }, false),
        opt("image-display-duration", "inf", false),
        opt("load-unsafe-playlists", "no", false),
        opt("use-filedir-conf", "no", false),
    ];
    if !cfg.subs_automatic {
        v.push(opt("sid", "no", false));
    }
    if let Some(dev) = &cfg.audio_device {
        v.push(opt("audio-device", dev.clone(), false));
    }
    for (name, value) in &cfg.extra {
        v.push(opt(name, value.clone(), false));
    }
    v
}

#[derive(Debug)]
pub enum StartError {
    Engine(EngineError),
    Option { name: String, error: MpvError },
    Initialize(MpvError),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::Engine(e) => write!(f, "{e}"),
            StartError::Option { name, error } => write!(f, "The engine rejected the option {name}: {error}"),
            StartError::Initialize(e) => write!(f, "The engine could not start: {e}"),
        }
    }
}

impl std::error::Error for StartError {}

/// Timings of the start-up steps, in milliseconds.
#[derive(Clone, Debug, Default)]
pub struct StartTimings {
    pub create_ms: f64,
    pub options_ms: f64,
    pub initialize_ms: f64,
}

/// Whether a rejected start-up option stops the start. A `must` option does, except one that only switches a feature
/// off ("no") and that the engine does not know at all: that engine was built without the feature (MediaForm's own
/// build has no scripting, so it has no `load-scripts`; DEC-049). Any other rejection of a `must` option is fatal.
fn is_fatal(spec: &OptionSpec, error: &MpvError) -> bool {
    spec.must && !(spec.value == "no" && error.code == mf_engine::sys::MPV_ERROR_OPTION_NOT_FOUND)
}

/// A started core, the options it rejected (logged, not fatal), and how long each step took.
pub struct Started {
    pub handle: Handle,
    pub rejected: Vec<(String, MpvError)>,
    pub timings: StartTimings,
}

/// Creates a core, sets the options, and initialises it. `log_level` is requested before
/// initialisation so that start-up messages (such as the enabled-feature list at "v") are kept.
pub fn start_core(cfg: &EngineConfig, log_level: Option<&str>) -> Result<Started, StartError> {
    let t0 = Instant::now();
    let handle = Handle::create().map_err(StartError::Engine)?;
    let t1 = Instant::now();
    let mut rejected = Vec::new();
    for spec in startup_options(cfg) {
        if let Err(error) = handle.set_option(&spec.name, &spec.value) {
            if is_fatal(&spec, &error) {
                return Err(StartError::Option {
                    name: spec.name,
                    error,
                });
            }
            rejected.push((spec.name, error));
        }
    }
    if let Some(level) = log_level {
        let _ = handle.request_log_messages(level);
    }
    let t2 = Instant::now();
    handle.initialize().map_err(StartError::Initialize)?;
    let t3 = Instant::now();
    let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1000.0;
    Ok(Started {
        handle,
        rejected,
        timings: StartTimings {
            create_ms: ms(t0, t1),
            options_ms: ms(t1, t2),
            initialize_ms: ms(t2, t3),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn musts_come_first_and_settings_apply() {
        let mut cfg = EngineConfig::new("w".into(), "s".into(), "p".into());
        cfg.hwdec = false;
        cfg.queue_folder = false;
        let o = startup_options(&cfg);
        assert_eq!(o[0].name, "config");
        assert!(o[0].must);
        let get = |n: &str| o.iter().find(|s| s.name == n).map(|s| s.value.clone());
        assert_eq!(get("hwdec").as_deref(), Some("no"));
        assert_eq!(get("autocreate-playlist").as_deref(), Some("no"));
        assert_eq!(get("vo").as_deref(), Some("libmpv"));
        assert_eq!(get("keep-open").as_deref(), Some("yes"));
        assert_eq!(get("directory-filter-types").as_deref(), Some("video,audio"));
        // Resuming is on, and still only MediaForm writes the entries.
        assert_eq!(get("resume-playback").as_deref(), Some("yes"));
        assert_eq!(get("save-position-on-quit").as_deref(), Some("no"));
        assert!(get("screenshot-template").is_some_and(|t| t.contains("%wT")));
        cfg.autoplay = false;
        let o = startup_options(&cfg);
        let get = |n: &str| o.iter().find(|s| s.name == n).map(|s| s.value.clone());
        assert_eq!(get("keep-open").as_deref(), Some("always"));
    }

    #[test]
    fn a_missing_switch_off_option_is_not_fatal() {
        let err = |code: i32| MpvError {
            code,
            text: String::new(),
        };
        let not_found = mf_engine::sys::MPV_ERROR_OPTION_NOT_FOUND;
        // Switching off a feature the engine was built without.
        assert!(!is_fatal(&opt("load-scripts", "no", true), &err(not_found)));
        // Any other failure of a must, or a must that switches something on, stays fatal.
        assert!(is_fatal(&opt("load-scripts", "no", true), &err(-7)));
        assert!(is_fatal(&opt("vo", "libmpv", true), &err(not_found)));
        assert!(!is_fatal(&opt("osc", "no", false), &err(-7)));
    }
}
