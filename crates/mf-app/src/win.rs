//! Window plumbing: deferred window operations, DPI and small Win32 helpers.
//!
//! Re-entrancy rule (plans/02-ui.md §2.1): the app state lives in a `RefCell` borrowed for the length
//! of one message. Calls that send messages to our own window synchronously (SetWindowPos,
//! ShowWindow, SetWindowLongPtr, DestroyWindow, SetFocus, ReleaseCapture, modal dialogs) must not
//! run while it is borrowed: handlers queue them with `defer`, and the window procedure runs the
//! queue after the borrow ends.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowPlacement, WINDOWPLACEMENT};

/// Development instances can run entirely off-screen (`MEDIAFORM_DEV_OFFSCREEN=1`): the window sits beyond
/// every monitor, has no taskbar button and is never activated, so tests never appear on the desktop.
static OFFSCREEN: AtomicBool = AtomicBool::new(false);

pub fn set_offscreen(on: bool) {
    OFFSCREEN.store(on, Ordering::SeqCst);
}

pub fn offscreen() -> bool {
    OFFSCREEN.load(Ordering::SeqCst)
}

/// Top-left corner of the off-screen area: to the right of the whole virtual screen.
pub fn offscreen_origin() -> (i32, i32) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };
    // SAFETY: plain metrics queries.
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 400,
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        )
    }
}

thread_local! {
    static DEFERRED: RefCell<Vec<Box<dyn FnOnce()>>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` after the current message's handler has released the app state.
pub fn defer(f: impl FnOnce() + 'static) {
    DEFERRED.with(|d| d.borrow_mut().push(Box::new(f)));
}

pub fn run_deferred() {
    loop {
        let next = DEFERRED.with(|d| {
            let mut v = d.borrow_mut();
            if v.is_empty() { None } else { Some(v.remove(0)) }
        });
        match next {
            Some(f) => f(),
            None => break,
        }
    }
}

pub fn dpi(hwnd: HWND) -> u32 {
    // SAFETY: a window we own.
    let d = unsafe { GetDpiForWindow(hwnd) };
    if d == 0 { 96 } else { d }
}

pub fn client_size(hwnd: HWND) -> (u32, u32) {
    let mut r = RECT::default();
    // SAFETY: out-pointer to a local.
    let _ = unsafe { GetClientRect(hwnd, &mut r) };
    ((r.right - r.left).max(0) as u32, (r.bottom - r.top).max(0) as u32)
}

pub fn placement(hwnd: HWND) -> WINDOWPLACEMENT {
    let mut p = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: out-pointer with its size set.
    let _ = unsafe { GetWindowPlacement(hwnd, &mut p) };
    p
}

/// The monitor rectangle (full and work area) nearest the window. Off-screen instances get a
/// monitor-sized rectangle in the off-screen area, so fullscreen and mini player stay invisible.
pub fn monitor_rects(hwnd: HWND) -> (RECT, RECT) {
    if offscreen() {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
        let (x, y) = offscreen_origin();
        // SAFETY: plain metrics queries.
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let r = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        return (r, r);
    }
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: out-pointer with its size set.
    unsafe {
        let m = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(m, &mut mi);
    }
    (mi.rcMonitor, mi.rcWork)
}

pub fn loword(v: usize) -> u16 {
    (v & 0xffff) as u16
}

pub fn hiword(v: usize) -> u16 {
    ((v >> 16) & 0xffff) as u16
}

/// Signed client coordinates packed in an LPARAM.
pub fn point_from_lparam(lp: isize) -> (i32, i32) {
    ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32)
}

/// `MEDIAFORM_DEV_DPI` (96-480): lay a development instance out at another scale (plans/04-quality.md §5.2).
pub fn dev_dpi() -> Option<u32> {
    std::env::var_os("MEDIAFORM_DEV")?;
    let v: u32 = std::env::var("MEDIAFORM_DEV_DPI").ok()?.parse().ok()?;
    (96..=480).contains(&v).then_some(v)
}

/// The drag rectangle of a window that keeps the picture's aspect (`aspect`: height / width) while `edge` (a `WMSZ_*`
/// value) is dragged: a top or bottom edge sets the width, a side or a corner the height; the edges not dragged stay.
pub fn keep_aspect(r: &mut RECT, edge: u32, aspect: f32) {
    use windows::Win32::UI::WindowsAndMessaging::{WMSZ_BOTTOM, WMSZ_TOP, WMSZ_TOPLEFT, WMSZ_TOPRIGHT};
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    match edge {
        WMSZ_TOP | WMSZ_BOTTOM => r.right = r.left + (h / aspect).round() as i32,
        WMSZ_TOPLEFT | WMSZ_TOPRIGHT => r.top = r.bottom - (w * aspect).round() as i32,
        _ => r.bottom = r.top + (w * aspect).round() as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        WMSZ_BOTTOM, WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_TOP, WMSZ_TOPLEFT,
    };

    #[test]
    fn every_edge_resizes_and_keeps_the_aspect() {
        let r = |l, t, rt, b| RECT {
            left: l,
            top: t,
            right: rt,
            bottom: b,
        };
        let drag = |mut x: RECT, edge| {
            keep_aspect(&mut x, edge, 9.0 / 16.0);
            (x.left, x.top, x.right, x.bottom)
        };
        // Dragging the bottom edge from 180 to 270 high widens the window to 480; it used to snap back to 180.
        assert_eq!(drag(r(100, 100, 420, 370), WMSZ_BOTTOM), (100, 100, 580, 370));
        assert_eq!(drag(r(100, 10, 420, 280), WMSZ_TOP), (100, 10, 580, 280));
        assert_eq!(drag(r(0, 100, 480, 280), WMSZ_LEFT), (0, 100, 480, 370));
        assert_eq!(
            drag(r(100, 100, 580, 280), WMSZ_BOTTOMRIGHT),
            (100, 100, 580, 370)
        );
        assert_eq!(drag(r(100, 100, 580, 280), WMSZ_TOPLEFT), (100, 10, 580, 280));
    }
}
