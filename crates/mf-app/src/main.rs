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
mod stills;
mod taskbar;
mod thumbs;
mod ui;
mod updates;
mod video;
mod views;
mod win;

use mf_core::{Paths, Settings};

/// `MediaForm.exe [--append] [paths…]`, `--register`, `--unregister`, `--thumbnail <file> <size>` (plans/03-platform-release.md §5.1).
/// Unknown switches are an error (exit code 2); anything else is a path, even with a single leading dash.
fn main() {
    harden_process();
    if std::env::args_os().nth(1).is_some_and(|a| a == "--thumbnail") {
        std::process::exit(thumbnail());
    }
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
                    .map(|p| mf_core::paths::plain(&p.to_string_lossy()))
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

/// What mpv's own program does first on Windows (`osdep/main-fn-win.c` at the pinned commit), for the same engine:
/// libraries are never looked for in the current directory, which is the opened file's folder when Explorer starts a
/// program (a library planted beside a video would otherwise load into MediaForm), and Windows shows no "insert a disk"
/// boxes (a recent file on an emptied card reader or disc drive fails quietly instead).
fn harden_process() {
    use windows::Win32::System::LibraryLoader::SetDllDirectoryW;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetSearchPathMode(flags: u32) -> i32;
        fn GetErrorMode() -> u32;
        fn SetErrorMode(mode: u32) -> u32;
    }
    // The values of the `windows` crate's BASE_SEARCH_PATH_* and SEM_* constants.
    const BASE_SEARCH_PATH_ENABLE_SAFE_SEARCHMODE: u32 = 0x1;
    const BASE_SEARCH_PATH_PERMANENT: u32 = 0x8000;
    const SEM_FAILCRITICALERRORS: u32 = 0x1;
    const SEM_NOOPENFILEERRORBOX: u32 = 0x8000;
    // SAFETY: process-wide settings with constant arguments; a failure leaves Windows' default.
    unsafe {
        let _ = SetDllDirectoryW(windows::core::w!(""));
        SetSearchPathMode(BASE_SEARCH_PATH_ENABLE_SAFE_SEARCHMODE | BASE_SEARCH_PATH_PERMANENT);
        SetErrorMode(GetErrorMode() | SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX);
    }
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

/// `--thumbnail <file> <size>`, for mf_thumbs.dll (DEC-072): writes the picture, no larger than `size` either way, to the
/// output as "MFT1", its width and height (32 bits, little-endian) and its rows of premultiplied BGRA. Opens no window.
fn thumbnail() -> i32 {
    use std::io::Write;
    let args: Vec<String> = std::env::args_os()
        .skip(2)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let [file, size] = args.as_slice() else {
        return 2;
    };
    let Some(size) = size.parse().ok().filter(|s| (1..=4096).contains(s)) else {
        return 2;
    };
    let Some(p) = photos::decode_alone(file, size) else {
        return 1;
    };
    let head = [&b"MFT1"[..], &p.w.to_le_bytes(), &p.h.to_le_bytes()].concat();
    let mut out = std::io::stdout().lock();
    let written = out
        .write_all(&head)
        .and_then(|()| out.write_all(&p.bgra))
        .and_then(|()| out.flush());
    i32::from(written.is_err())
}

/// `--self-check`: the engine next to the program loads, starts and stops, and the JPEG XL decoder beside it decodes a
/// picture (used by scripts\build.ps1).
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
    if let Err(e) = stills::self_check() {
        print_out(&format!("self-check: {e}"));
        return 1;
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

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::FreeLibrary;
    use windows::Win32::System::LibraryLoader::LoadLibraryW;
    use windows::core::HSTRING;

    /// Explorer starts a program in the opened file's folder. A library planted there under a name the program asks
    /// for by name alone loads before `harden_process` and not after. (This test process's current directory and
    /// library search are changed for good; no other test here depends on either.)
    #[test]
    fn a_library_planted_in_the_current_directory_is_not_loaded() {
        let dir = std::env::temp_dir().join(format!("mf-planted-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"))
            .join("System32")
            .join("version.dll");
        for name in ["mf-planted-a.dll", "mf-planted-b.dll"] {
            std::fs::copy(&system, dir.join(name)).expect("copy");
        }
        let home = std::env::current_dir().expect("current directory");
        std::env::set_current_dir(&dir).expect("enter");
        // SAFETY: loading a copy of a system library by name; freed below.
        let before = unsafe { LoadLibraryW(&HSTRING::from("mf-planted-a.dll")) };
        super::harden_process();
        // SAFETY: as above.
        let after = unsafe { LoadLibraryW(&HSTRING::from("mf-planted-b.dll")) };
        std::env::set_current_dir(home).expect("leave");
        for m in [&before, &after].into_iter().flatten() {
            // SAFETY: a module loaded above.
            let _ = unsafe { FreeLibrary(*m) };
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(before.is_ok(), "the current directory is searched by default");
        assert!(
            after.is_err(),
            "after hardening the current directory is not searched"
        );
    }
}
