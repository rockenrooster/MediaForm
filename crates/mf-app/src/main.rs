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
mod photos;
mod platform;
mod selection;
mod smtc;
mod taskbar;
mod thumbs;
mod ui;
mod updates;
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
            "--register" | "--unregister" | "--version" | "--self-check" | "--update-now" => {
                action = Some(a.clone())
            }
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
        if act == "--version" {
            print_out(&format!("MediaForm {}", env!("APP_VERSION")));
            std::process::exit(0);
        }
        if act == "--self-check" {
            std::process::exit(self_check());
        }
        // The update drill's headless check, download and install (development instances only; elsewhere it is an
        // unknown switch).
        if act == "--update-now" {
            if paths.dev.is_none() {
                std::process::exit(2);
            }
            std::process::exit(updates::run_now(&paths, &print_out));
        }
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
    playback_priority();
    std::process::exit(app::run(app::Args {
        files,
        append,
        paths,
        settings,
        outcome,
    }));
}

/// Above Normal, so that the engine's demuxing, decoding and audio threads and the render thread keep up while ordinary
/// programs load every core (DEC-060). Idle and paused threads cost nothing at any priority.
/// ponytail: child processes inherit it (a browser opened from About when none runs); lower around those launches if
/// that ever matters.
fn playback_priority() {
    use windows::Win32::System::Threading::{
        ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass,
    };
    // SAFETY: changes only this process's priority class. A failure leaves Normal, as before (the log is not open yet).
    let _ = unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) };
}

/// Writes a line for the switches that print: to the inherited output, else to the parent's console.
fn print_out(text: &str) {
    use std::io::Write;
    use windows::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    // SAFETY: plain console calls for this process.
    unsafe {
        let inherited = GetStdHandle(STD_OUTPUT_HANDLE)
            .map(|h| !h.is_invalid() && !h.0.is_null())
            .unwrap_or(false);
        if !inherited {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{text}");
    let _ = out.flush();
}

/// `--self-check`: the engine next to the program loads, starts and stops (used by scripts\build.ps1).
fn self_check() -> i32 {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let extra: Vec<std::path::PathBuf> = dir.into_iter().collect();
    match mf_engine::loader::load(&extra) {
        Ok(_) => {}
        Err(e) => {
            print_out(&format!("self-check: {e}"));
            return 1;
        }
    }
    let tmp = std::env::temp_dir();
    let mut cfg = mf_core::EngineConfig::new(tmp.clone(), tmp.clone(), tmp);
    cfg.resume = false;
    match mf_core::start_core(&cfg, None) {
        Ok(s) => {
            let version = s.handle.get_property_string("mpv-version").unwrap_or_default();
            drop(s);
            print_out(&format!(
                "MediaForm {}: engine {version}: ok",
                env!("APP_VERSION")
            ));
            0
        }
        Err(e) => {
            print_out(&format!("self-check: {e}"));
            1
        }
    }
}
