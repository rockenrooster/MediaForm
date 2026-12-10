//! `mfcheck firstframe`: time from starting a player until its window shows the magenta clip
//! (plans/04-quality.md §4.2), measured entirely off-screen: the player is started with Windows' start-up
//! hints to show its first window without activating it and beyond every monitor (`Quiet`), its windows are
//! kept there (moved without activation, hidden ones too, before they are shown) and read back with
//! `PrintWindow(PW_RENDERFULLCONTENT)`, which works for windows that are not on screen. Nothing appears on
//! the desktop and no window takes focus; if one ever does, the run stops with exit code 3 (`FOCUS_TAKEN`)
//! so that no measurement goes on taking the owner's mouse and keyboard. The same treatment is applied to
//! every player.
//!
//! A player that activates its own window regardless (VLC's interface) is started with `--away-secs N`: only
//! after nobody has used the keyboard or mouse for N seconds, and stopped at the first input after that.
//!
//! usage: mfcheck firstframe [--runs N] [--away-secs N] [--env NAME=VALUE]... -- <exe> [args...]
//!        mfcheck launch [--watch-ms N] [--away-secs N] [--env NAME=VALUE]... -- <exe> [args...]
//!   (starts a player the same way, keeps it off-screen for N ms, prints `pid=<n>` and leaves it running)

use std::ffi::OsString;
use std::os::windows::ffi::OsStrExt;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, PROCESS_INFORMATION, STARTF_USEPOSITION,
    STARTF_USESHOWWINDOW, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetSystemMetrics, GetWindowRect, GetWindowThreadProcessId,
    IsWindowVisible, PostMessageW, SM_CXVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, WM_CLOSE,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

const PW_RENDERFULLCONTENT: u32 = 2;
/// Exit code when a started player's window became the foreground window.
pub(crate) const FOCUS_TAKEN: i32 = 3;

/// Visible top-level windows of a process.
pub(crate) fn process_windows(pid: u32) -> Vec<HWND> {
    windows_of(pid, true)
}

/// Top-level windows of a process; with `visible_only` false, hidden ones too (not yet shown).
fn windows_of(pid: u32, visible_only: bool) -> Vec<HWND> {
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let state = lp.0 as *mut (u32, bool, Vec<HWND>);
        let mut owner = 0u32;
        // SAFETY: `lp` points at the tuple below while EnumWindows runs.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            if owner == (*state).0 && (!(*state).1 || IsWindowVisible(hwnd).as_bool()) {
                (*state).2.push(hwnd);
            }
        }
        BOOL(1)
    }
    let mut state = (pid, visible_only, Vec::new());
    // SAFETY: the callback only uses `state` during the enumeration.
    unsafe {
        let _ = EnumWindows(
            Some(each),
            LPARAM(&mut state as *mut (u32, bool, Vec<HWND>) as isize),
        );
    }
    state.2
}

/// Whether the foreground window belongs to process `pid`.
fn has_focus(pid: u32) -> bool {
    // SAFETY: plain queries.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut owner = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut owner));
        owner == pid
    }
}

/// Appends `arg` to a Windows command line, quoted the way the C runtime's parser reads it back.
fn push_arg(line: &mut String, arg: &str) {
    if !line.is_empty() {
        line.push(' ');
    }
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '"']) {
        line.push_str(arg);
        return;
    }
    line.push('"');
    let mut slashes = 0usize;
    for c in arg.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        if c == '"' {
            slashes = slashes * 2 + 1;
        }
        line.extend(std::iter::repeat_n('\\', slashes));
        slashes = 0;
        line.push(c);
    }
    line.extend(std::iter::repeat_n('\\', slashes * 2));
    line.push('"');
}

/// A player started so that it cannot take the desktop: STARTUPINFO asks Windows to show its first window
/// without activating it (`SW_SHOWNOACTIVATE`) at a position beyond every monitor (`STARTF_USEPOSITION`,
/// used by windows created at the default position). `std::process::Command` cannot pass these hints on
/// stable Rust (`CommandExt::show_window` is unstable), hence `CreateProcessW`.
pub(crate) struct Quiet {
    pid: u32,
    process: HANDLE,
}

impl Quiet {
    pub(crate) fn spawn(cmd: &[String], envs: &[(String, String)]) -> Result<Quiet, String> {
        let mut line = String::new();
        for a in cmd {
            push_arg(&mut line, a);
        }
        let mut line: Vec<u16> = line.encode_utf16().chain(std::iter::once(0)).collect();
        // With overrides, the environment is this process's own plus them (sorted, as Windows expects).
        let block: Option<Vec<u16>> = (!envs.is_empty()).then(|| {
            let mut vars: Vec<(OsString, OsString)> = std::env::vars_os()
                .filter(|(k, _)| !envs.iter().any(|(e, _)| k.eq_ignore_ascii_case(e)))
                .collect();
            vars.extend(envs.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))));
            vars.sort_by_key(|(k, _)| k.to_ascii_uppercase());
            let mut b = Vec::new();
            for (k, v) in &vars {
                b.extend(k.encode_wide());
                b.push(u16::from(b'='));
                b.extend(v.encode_wide());
                b.push(0);
            }
            b.push(0);
            b
        });
        let (x, y) = offscreen_origin();
        let si = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USESHOWWINDOW | STARTF_USEPOSITION,
            wShowWindow: SW_SHOWNOACTIVATE.0 as u16,
            dwX: x as u32,
            dwY: y as u32,
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        // SAFETY: `line` is a writable, NUL-terminated buffer; `block`, `si` and `pi` outlive the call; the
        // thread handle is closed at once and the process handle by `Drop`.
        unsafe {
            CreateProcessW(
                PCWSTR::null(),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
                block.as_ref().map(|b| b.as_ptr() as *const std::ffi::c_void),
                PCWSTR::null(),
                &si,
                &mut pi,
            )
            .map_err(|e| format!("could not start {}: {e}", cmd[0]))?;
            let _ = CloseHandle(pi.hThread);
        }
        Ok(Quiet {
            pid: pi.dwProcessId,
            process: pi.hProcess,
        })
    }

    pub(crate) fn id(&self) -> u32 {
        self.pid
    }

    fn exited(&self) -> bool {
        // SAFETY: our own process handle.
        unsafe { WaitForSingleObject(self.process, 0) == WAIT_OBJECT_0 }
    }

    fn kill(&self) {
        // SAFETY: our own process handle.
        unsafe {
            let _ = TerminateProcess(self.process, 1);
            let _ = WaitForSingleObject(self.process, 3000);
        }
    }

    /// One pass of the guard: every window of the player, shown or not yet shown, is kept off-screen (on
    /// every pass: a player may position its window again after showing it). Returns true if the player
    /// has the foreground.
    fn guard(&self) -> bool {
        for h in windows_of(self.pid, false) {
            keep_offscreen(h);
        }
        has_focus(self.pid)
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        // SAFETY: our own process handle, closed once.
        unsafe {
            let _ = CloseHandle(self.process);
        }
    }
}

fn focus_taken(exe: &str) -> i32 {
    eprintln!(
        "FOCUS_TAKEN: {exe} became the foreground window; stopping so that no test takes the owner's mouse or keyboard"
    );
    println!("focus_taken=1");
    FOCUS_TAKEN
}

/// The tick count of the last keyboard or mouse input in this session.
fn last_input() -> u32 {
    let mut li = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: a plain query into our own structure.
    unsafe {
        let _ = GetLastInputInfo(&mut li);
    }
    li.dwTime
}

/// Waits until nobody has used the keyboard or mouse for `secs` seconds.
fn wait_until_away(secs: u64) {
    let mut told = false;
    loop {
        // SAFETY: a plain query.
        let idle = unsafe { GetTickCount() }.wrapping_sub(last_input());
        if u64::from(idle) >= secs * 1000 {
            return;
        }
        if !told {
            eprintln!(
                "waiting until the PC has had no keyboard or mouse input for {secs} s (this player takes focus)"
            );
            told = true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// One pass of the guard over a running player. A player started with `--away-secs` (VLC: its interface
/// activates its own window, which no start-up hint prevents) only runs while nobody uses the PC, so it may
/// hold the foreground, but any keyboard or mouse input since its start stops it at once. Every other player
/// must never hold the foreground. Returns the exit code when the run must stop.
fn verdict(child: &Quiet, away_input: Option<u32>, exe: &str) -> Option<i32> {
    let focused = child.guard();
    match away_input {
        Some(t) if last_input() != t => {
            eprintln!("OWNER_BACK: keyboard or mouse input while {exe} ran; stopped it");
            println!("owner_back=1");
            Some(FOCUS_TAKEN)
        }
        Some(_) => None,
        None if focused => Some(focus_taken(exe)),
        None => None,
    }
}

fn offscreen_origin() -> (i32, i32) {
    // SAFETY: plain metrics queries.
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 400,
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        )
    }
}

/// Moves `hwnd` off-screen if any part of it is on the virtual screen. Never activates it.
fn keep_offscreen(hwnd: HWND) {
    let mut r = RECT::default();
    // SAFETY: plain queries on another process's window; the move does not activate it.
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
        let right_of_screen = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN);
        if r.left < right_of_screen {
            let (x, y) = offscreen_origin();
            let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

/// Share of sampled pixels within ±24 of #FF00FF in the window's own image.
fn window_magenta(hwnd: HWND) -> f64 {
    let mut r = RECT::default();
    // SAFETY: GetWindowRect on a window handle; the DIB section is ours, selected into a memory DC for
    // the copy and released in reverse order.
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
        let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut share = 0.0;
        if let Ok(bmp) = CreateDIBSection(Some(mem), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(mem, HGDIOBJ(bmp.0));
            if PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool() {
                let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                let (mut hit, mut n) = (0u64, 0u64);
                let mut y = 2;
                while y < h {
                    let mut x = 2;
                    while x < w {
                        let i = ((y * w + x) * 4) as usize;
                        let (b, g, rr) = (px[i], px[i + 1], px[i + 2]);
                        if rr >= 231 && g <= 24 && b >= 231 {
                            hit += 1;
                        }
                        n += 1;
                        x += 8;
                    }
                    y += 8;
                }
                share = hit as f64 / n.max(1) as f64;
            }
            SelectObject(mem, old);
            let _ = DeleteObject(HGDIOBJ(bmp.0));
        }
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        share
    }
}

fn stop(child: Quiet) {
    for hwnd in process_windows(child.id()) {
        // SAFETY: a posted close request.
        let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if child.exited() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    child.kill();
}

/// `--runs N`, `--watch-ms N`, `--away-secs N` and `--env K=V` options, then `-- <exe> [args]`.
struct Options {
    runs: usize,
    watch_ms: u64,
    away_secs: Option<u64>,
    envs: Vec<(String, String)>,
    cmd: Vec<String>,
}

fn parse(args: &[String]) -> Options {
    let mut o = Options {
        runs: 1,
        watch_ms: 4000,
        away_secs: None,
        envs: Vec::new(),
        cmd: Vec::new(),
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--runs" if i + 1 < args.len() => {
                o.runs = args[i + 1].parse().unwrap_or(1);
                i += 1;
            }
            "--away-secs" if i + 1 < args.len() => {
                o.away_secs = args[i + 1].parse().ok();
                i += 1;
            }
            "--watch-ms" if i + 1 < args.len() => {
                o.watch_ms = args[i + 1].parse().unwrap_or(4000);
                i += 1;
            }
            "--env" if i + 1 < args.len() => {
                if let Some((k, v)) = args[i + 1].split_once('=') {
                    o.envs.push((k.to_string(), v.to_string()));
                }
                i += 1;
            }
            "--" => {
                o.cmd = args[i + 1..].to_vec();
                break;
            }
            _ => {}
        }
        i += 1;
    }
    o
}

/// `mfcheck launch`: starts a player quietly, keeps its windows off-screen for `--watch-ms`, prints its
/// process id and leaves it running (for measurements that attach to a running player).
pub fn launch(args: &[String]) -> i32 {
    let o = parse(args);
    if o.cmd.is_empty() {
        eprintln!("usage: mfcheck launch [--watch-ms N] [--env NAME=VALUE]... -- <exe> [args...]");
        return 2;
    }
    // SAFETY: process-wide setting before any window exists.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    if let Some(s) = o.away_secs {
        wait_until_away(s);
    }
    let away_input = o.away_secs.map(|_| last_input());
    let child = match Quiet::spawn(&o.cmd, &o.envs) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_millis(o.watch_ms) {
        if let Some(code) = verdict(&child, away_input, &o.cmd[0]) {
            stop(child);
            return code;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("pid={}", child.id());
    0
}

pub fn run(args: &[String]) -> i32 {
    let Options {
        runs,
        away_secs,
        envs,
        cmd,
        ..
    } = parse(args);
    if cmd.is_empty() {
        eprintln!("usage: mfcheck firstframe [--runs N] [--env NAME=VALUE]... -- <exe> [args...]");
        return 2;
    }
    // SAFETY: process-wide setting before any window exists.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut times = Vec::new();
    for _ in 0..runs {
        if let Some(s) = away_secs {
            wait_until_away(s);
        }
        let away_input = away_secs.map(|_| last_input());
        let t0 = Instant::now();
        let child = match Quiet::spawn(&cmd, &envs) {
            Ok(ch) => ch,
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        };
        let mut found = None;
        let mut last_capture = Instant::now() - Duration::from_secs(1);
        let mut capture_ms = 0.0;
        while t0.elapsed() < Duration::from_secs(15) {
            if let Some(code) = verdict(&child, away_input, &cmd[0]) {
                stop(child);
                return code;
            }
            let wins = process_windows(child.id());
            // Window positions are checked every pass; pictures are read every ~5 ms.
            if !wins.is_empty() && last_capture.elapsed() >= Duration::from_millis(5) {
                let c0 = Instant::now();
                let share = wins.iter().map(|&h| window_magenta(h)).fold(0.0, f64::max);
                capture_ms = c0.elapsed().as_secs_f64() * 1000.0;
                last_capture = Instant::now();
                if share >= 0.2 {
                    found = Some(t0.elapsed().as_secs_f64() * 1000.0);
                    break;
                }
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        stop(child);
        match found {
            Some(ms) => {
                println!("first_frame_ms={ms:.1} capture_ms={capture_ms:.1}");
                times.push(ms);
            }
            None => println!("first_frame_ms=timeout"),
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    if times.len() > 1 {
        times.sort_by(|a, b| a.total_cmp(b));
        let med = times[times.len() / 2];
        let q1 = times[times.len() / 4];
        let q3 = times[times.len() * 3 / 4];
        println!("median={med:.1} q1={q1:.1} q3={q3:.1} n={}", times.len());
    }
    if times.len() == runs { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::push_arg;

    fn line(args: &[&str]) -> String {
        let mut l = String::new();
        for a in args {
            push_arg(&mut l, a);
        }
        l
    }

    #[test]
    fn command_lines_quote_what_the_c_runtime_would_split() {
        assert_eq!(
            line(&[r"C:\a\vlc.exe", "--aout=adummy"]),
            r"C:\a\vlc.exe --aout=adummy"
        );
        assert_eq!(line(&[r"D:\x y\clip.mp4"]), r#""D:\x y\clip.mp4""#);
        assert_eq!(line(&[""]), r#""""#);
        assert_eq!(line(&[r#"say "hi""#]), r#""say \"hi\"""#);
        // Backslashes are doubled only before a quote, including the closing one.
        assert_eq!(line(&[r"C:\dir with space\"]), r#""C:\dir with space\\""#);
        assert_eq!(line(&[r#"a\"b c"#]), r#""a\\\"b c""#);
    }
}
