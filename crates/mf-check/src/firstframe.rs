//! `mfcheck firstframe`: time from starting a player until its window shows the magenta clip
//! (plans/04-quality.md §4.2), measured entirely off-screen: the player's windows are kept beyond every
//! monitor (moved there, without activation, the moment one appears on a monitor) and read back with
//! `PrintWindow(PW_RENDERFULLCONTENT)`, which works for windows that are not on screen. Nothing appears on
//! the desktop and no window takes focus. The same treatment is applied to every player.
//!
//! usage: mfcheck firstframe [--runs N] [--env NAME=VALUE]... -- <exe> [args...]

use std::collections::HashSet;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetSystemMetrics, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    SM_CXVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowPos, WM_CLOSE,
};
use windows::core::BOOL;

const PW_RENDERFULLCONTENT: u32 = 2;

/// Visible top-level windows of a process.
pub(crate) fn process_windows(pid: u32) -> Vec<HWND> {
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let state = lp.0 as *mut (u32, Vec<HWND>);
        let mut owner = 0u32;
        // SAFETY: `lp` points at the tuple below while EnumWindows runs.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            if owner == (*state).0 && IsWindowVisible(hwnd).as_bool() {
                (*state).1.push(hwnd);
            }
        }
        BOOL(1)
    }
    let mut state = (pid, Vec::new());
    // SAFETY: the callback only uses `state` during the enumeration.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut state as *mut (u32, Vec<HWND>) as isize));
    }
    state.1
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

fn stop(mut child: Child) {
    for hwnd in process_windows(child.id()) {
        // SAFETY: a posted close request.
        let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
}

pub fn run(args: &[String]) -> i32 {
    let mut runs = 1usize;
    let mut envs: Vec<(String, String)> = Vec::new();
    let mut i = 0;
    let mut cmd: Vec<String> = Vec::new();
    while i < args.len() {
        match args[i].as_str() {
            "--runs" if i + 1 < args.len() => {
                runs = args[i + 1].parse().unwrap_or(1);
                i += 1;
            }
            "--env" if i + 1 < args.len() => {
                if let Some((k, v)) = args[i + 1].split_once('=') {
                    envs.push((k.to_string(), v.to_string()));
                }
                i += 1;
            }
            "--" => {
                cmd = args[i + 1..].to_vec();
                break;
            }
            _ => {}
        }
        i += 1;
    }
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
        let mut c = Command::new(&cmd[0]);
        c.args(&cmd[1..])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        for (k, v) in &envs {
            c.env(k, v);
        }
        let t0 = Instant::now();
        let child = match c.spawn() {
            Ok(ch) => ch,
            Err(e) => {
                eprintln!("could not start {}: {e}", cmd[0]);
                return 1;
            }
        };
        let mut found = None;
        let mut seen: HashSet<isize> = HashSet::new();
        let mut last_capture = Instant::now() - Duration::from_secs(1);
        let mut capture_ms = 0.0;
        while t0.elapsed() < Duration::from_secs(15) {
            let wins = process_windows(child.id());
            for &h in &wins {
                if seen.insert(h.0 as isize) {
                    keep_offscreen(h);
                }
            }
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
