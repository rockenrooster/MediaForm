//! MediaForm: a fast, light media player for Windows.
#![windows_subsystem = "windows"]
// The development dump's json! literal is long.
#![recursion_limit = "256"]

mod app;
mod dev;
mod engine;
mod frame;
mod gfx;
mod instance;
mod msg;
mod platform;
mod smtc;
mod taskbar;
mod ui;
mod video;
mod views;
mod win;

use mf_core::{Paths, Settings};

/// `MediaForm.exe [--append] [paths…]`, `--register`, `--unregister` (plans/03-platform-release.md §5.1).
/// Unknown switches are an error (exit code 2); anything else is a path, even with a single leading dash.
fn main() {
    let mut files = Vec::new();
    let mut append = false;
    let mut action = None;
    for a in std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
    {
        match a.as_str() {
            "--append" => append = true,
            "--register" | "--unregister" => action = Some(a.clone()),
            s if s.starts_with("--") => std::process::exit(2),
            _ => files.push(
                std::path::absolute(&a)
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or(a),
            ),
        }
    }
    // Several files are that set in natural order of path (plans/01-engine.md §7.1).
    if files.len() > 1 {
        mf_core::natural::sort_unique(&mut files);
    }
    let paths = Paths::from_env();
    if let Some(act) = action {
        // Development instances never touch the registry (plans/03-platform-release.md §4).
        if paths.dev.is_some() {
            std::process::exit(3);
        }
        let _ = if act == "--register" {
            platform::register()
        } else {
            platform::unregister()
        };
        std::process::exit(0);
    }
    let (settings, outcome) = Settings::load(&paths.settings_file());
    if settings.single_window && instance::hand_over(paths.dev.as_deref(), &files, append) {
        std::process::exit(0);
    }
    std::process::exit(app::run(app::Args {
        files,
        append,
        paths,
        settings,
        outcome,
    }));
}
