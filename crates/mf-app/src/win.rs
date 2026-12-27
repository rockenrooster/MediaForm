//! Window plumbing: deferred window operations, DPI and small Win32 helpers.
//!
//! Re-entrancy rule (plans/02-ui.md §2.1): the app state lives in a `RefCell` borrowed for the length
//! of one message. Calls that send messages to our own window synchronously (SetWindowPos,
//! ShowWindow, SetWindowLongPtr, DestroyWindow, SetFocus, ReleaseCapture, modal dialogs) must not
//! run while it is borrowed: handlers queue them with `defer`, and the window procedure runs the
//! queue after the borrow ends.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, IntersectRect, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO,
    MonitorFromRect, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetWindowLongPtrW, GetWindowPlacement, SW_SHOWMAXIMIZED,
    SW_SHOWMINIMIZED, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    SWP_NOZORDER, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, WINDOWPLACEMENT,
    WPF_RESTORETOMAXIMIZED,
};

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

thread_local! {
    static PLACING: Cell<bool> = const { Cell::new(false) };
}

/// Runs a placement of our own (full screen, the mini player and back). When it takes the window to a monitor with
/// another scale, `WM_DPICHANGED` arrives in the middle of it with a rectangle of its own (`is_placing`).
fn placing(f: impl FnOnce()) {
    PLACING.with(|p| p.set(true));
    f();
    PLACING.with(|p| p.set(false));
}

pub fn is_placing() -> bool {
    PLACING.with(|p| p.get())
}

/// Moves and sizes our own window to `r` and nothing else: it neither comes to the front nor takes the keyboard.
pub fn place(hwnd: HWND, r: RECT) {
    placing(|| {
        // SAFETY: moving and sizing our own window.
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
            )
        };
    });
}

/// Makes our own window full screen or the mini player, by its `style`: at `r`, in the z-order after `after`.
pub fn enter(hwnd: HWND, style: u32, after: HWND, r: RECT) {
    placing(|| {
        // SAFETY: changing our own window's style and position.
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
            let _ = SetWindowPos(
                hwnd,
                Some(after),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
            );
        }
    });
}

/// The normal window as it was before full screen or the mini player.
#[derive(Clone, Copy)]
pub struct NormalWindow {
    style: isize,
    ex_style: isize,
    pub placement: WINDOWPLACEMENT,
}

impl NormalWindow {
    pub fn of(hwnd: HWND) -> NormalWindow {
        // SAFETY: plain queries on our own window.
        let (style, ex_style) = unsafe {
            (
                GetWindowLongPtrW(hwnd, GWL_STYLE),
                GetWindowLongPtrW(hwnd, GWL_EXSTYLE),
            )
        };
        NormalWindow {
            style,
            ex_style,
            placement: placement(hwnd),
        }
    }

    pub fn restore(&self, hwnd: HWND) {
        placing(|| {
            // SAFETY: restoring our own window's styles and placement.
            unsafe {
                SetWindowLongPtrW(hwnd, GWL_STYLE, self.style);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, self.ex_style);
                let _ = SetWindowPlacement(hwnd, &self.placement);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER,
                );
            }
        });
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

/// Whether a window of this placement is maximised, or was when it was minimised and comes back so.
pub fn is_maximised(p: &WINDOWPLACEMENT) -> bool {
    p.showCmd == SW_SHOWMAXIMIZED.0 as u32
        || (p.showCmd == SW_SHOWMINIMIZED.0 as u32 && p.flags.contains(WPF_RESTORETOMAXIMIZED))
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
    // SAFETY: plain query.
    rects_of(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })
}

fn rects_of(m: HMONITOR) -> (RECT, RECT) {
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: out-pointer with its size set.
    let _ = unsafe { GetMonitorInfoW(m, &mut mi) };
    (mi.rcMonitor, mi.rcWork)
}

/// The work area of the monitor that most of `r` is on, and that monitor's DPI; none when `r` is on no monitor.
pub fn work_area_of(r: &RECT) -> Option<(RECT, u32)> {
    let (mut dpi, mut same, mut common) = (96, 0, RECT::default());
    // SAFETY: plain queries with pointers to locals.
    unsafe {
        let m = MonitorFromRect(
            r,
            if offscreen() {
                MONITOR_DEFAULTTONEAREST
            } else {
                MONITOR_DEFAULTTONULL
            },
        );
        if m.is_invalid() {
            return None;
        }
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        // Off-screen instances have an area of their own beside every monitor.
        let work = if offscreen() {
            monitor_rects(HWND::default()).1
        } else {
            rects_of(m).1
        };
        IntersectRect(&mut common, r, &work)
            .as_bool()
            .then_some((work, dpi))
    }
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

/// What the mini player's size is limited by, in pixels of its monitor: how wide it is the first time, how far from the
/// corner it opens then, and the smallest it may be.
#[derive(Clone, Copy)]
pub struct MiniLimits {
    pub width: i32,
    pub margin: i32,
    pub min: (i32, i32),
}

/// The mini player's rectangle for a picture of `shape` (height over width) in a monitor's work area: where it was
/// (`at`), else in the bottom-right corner. The width is kept and the height follows the picture. The corner nearest to a
/// corner of the work area stays where it is, so that a window put into a corner stays there; the window never leaves
/// the work area (for a tall picture it gets narrower instead) and is never smaller than the smallest size, at which a
/// picture of an extreme shape gets black bars.
pub fn mini_rect(at: Option<RECT>, work: RECT, shape: f32, limits: MiniLimits) -> RECT {
    let (min_w, min_h) = limits.min;
    let at = at.unwrap_or(RECT {
        left: work.right - limits.margin - limits.width,
        top: work.bottom - limits.margin,
        right: work.right - limits.margin,
        bottom: work.bottom - limits.margin,
    });
    let (w, h) = (at.right - at.left, at.bottom - at.top);
    let inside =
        at.left >= work.left && at.top >= work.top && at.right <= work.right && at.bottom <= work.bottom;
    // Right already, to the pixel that rounding may take or give.
    if inside && w >= min_w && h >= min_h && (h as f32 - w as f32 * shape).abs() <= shape.max(1.0) {
        return at;
    }
    let right = (work.right - at.right).abs() <= (at.left - work.left).abs();
    let bottom = (work.bottom - at.bottom).abs() <= (at.top - work.top).abs();
    let x = if right { at.right } else { at.left }.clamp(work.left, work.right);
    let y = if bottom { at.bottom } else { at.top }.clamp(work.top, work.bottom);
    // The room from the corner that stays to the edges across from it.
    let room_w = if right { x - work.left } else { work.right - x };
    let room_h = if bottom { y - work.top } else { work.bottom - y };
    let wide = (w.max(min_w) as f32)
        .max(min_h as f32 / shape)
        .min(room_w as f32)
        .min(room_h as f32 / shape);
    let w = (wide.round() as i32).max(min_w).min(room_w);
    let h = ((w as f32 * shape).round() as i32).max(min_h).min(room_h);
    RECT {
        left: if right { x - w } else { x },
        top: if bottom { y - h } else { y },
        right: if right { x } else { x + w },
        bottom: if bottom { y } else { y + h },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        WMSZ_BOTTOM, WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_TOP, WMSZ_TOPLEFT,
    };

    #[test]
    fn the_mini_player_keeps_its_corner_and_takes_the_pictures_shape() {
        const WIDE: f32 = 9.0 / 16.0;
        const TALL: f32 = 16.0 / 9.0;
        let r = |l, t, rt, b| RECT {
            left: l,
            top: t,
            right: rt,
            bottom: b,
        };
        let limits = MiniLimits {
            width: 384,
            margin: 16,
            min: (240, 135),
        };
        let mini = |at: Option<RECT>, work: RECT, shape: f32| {
            let m = mini_rect(at, work, shape, limits);
            assert!(
                m.left >= work.left && m.top >= work.top && m.right <= work.right && m.bottom <= work.bottom,
                "{m:?}"
            );
            assert!(m.right - m.left >= 240 && m.bottom - m.top >= 135, "{m:?}");
            // Placed again for the same picture, it stays to the pixel (one that is too tall for the screen has bars).
            if shape < 5.0 {
                assert_eq!(mini_rect(Some(m), work, shape, limits), m);
            }
            m
        };
        let desk = r(0, 0, 1920, 1040);
        // The first time: the bottom-right corner.
        assert_eq!(mini(None, desk, WIDE), r(1520, 808, 1904, 1024));
        assert_eq!(mini(None, desk, TALL), r(1520, 341, 1904, 1024));
        // On a second monitor to the left of the first, where it was left, and not on the one the main window is on.
        let second = r(-2560, -200, 0, 1200);
        assert_eq!(
            mini(Some(r(-500, 900, -116, 1116)), second, WIDE),
            r(-500, 900, -116, 1116)
        );
        // A portrait clip and then a wide one: as wide as before, and the corner by the monitor's corner stays.
        assert_eq!(
            mini(Some(r(1520, 341, 1904, 1024)), desk, WIDE),
            r(1520, 808, 1904, 1024)
        );
        assert_eq!(mini(Some(r(20, 20, 404, 703)), desk, WIDE), r(20, 20, 404, 236));
        assert_eq!(
            mini(Some(r(20, 808, 404, 1024)), desk, TALL),
            r(20, 341, 404, 1024)
        );
        // A wide window that turns to a tall picture gets narrower rather than leaving the screen.
        assert_eq!(
            mini(Some(r(904, 462, 1904, 1024)), desk, TALL),
            r(1328, 0, 1904, 1024)
        );
        // As the user sized it, by any edge, it stays; so does one whose height was rounded.
        for at in [r(700, 300, 1182, 571), r(700, 300, 941, 729)] {
            let shape = if at.right - at.left > at.bottom - at.top {
                WIDE
            } else {
                TALL
            };
            assert_eq!(mini(Some(at), desk, shape), at);
        }
        // Half off the screen (the monitor's size changed): back inside.
        assert_eq!(
            mini(Some(r(1800, 900, 2184, 1116)), desk, WIDE),
            r(1536, 824, 1920, 1040)
        );
        // A panorama is not lower than the smallest window, and a thread of a picture not narrower.
        assert_eq!(
            mini(Some(r(1520, 808, 1904, 1024)), desk, 0.1),
            r(554, 889, 1904, 1024)
        );
        assert_eq!(
            mini(Some(r(1520, 808, 1904, 1024)), desk, 10.0),
            r(1664, 0, 1904, 1024)
        );
    }

    /// The real calls on a real window, on a desktop of its own where nobody sees it.
    #[test]
    fn a_maximised_window_comes_back_as_it_was_through_every_mode() {
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::core::{PCWSTR, w};
        #[link(name = "user32")]
        unsafe extern "system" {
            fn CreateDesktopW(
                name: *const u16,
                device: *const u16,
                mode: *const u8,
                flags: u32,
                access: u32,
                security: *const u8,
            ) -> isize;
            fn SetThreadDesktop(desktop: isize) -> i32;
            fn CloseDesktop(desktop: isize) -> i32;
        }
        const GENERIC_ALL: u32 = 0x1000_0000;
        let test = || {
            let name = mf_win::to_wide(format!("mf-test-{}", std::process::id()));
            // SAFETY: a desktop and a window of this test's own, on a thread of its own; both go at the end.
            unsafe {
                let desktop = CreateDesktopW(
                    name.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    GENERIC_ALL,
                    std::ptr::null(),
                );
                assert!(
                    desktop != 0 && SetThreadDesktop(desktop) != 0,
                    "a desktop for the test"
                );
                let hwnd = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("Static"),
                    PCWSTR::null(),
                    WS_OVERLAPPEDWINDOW & !WS_SYSMENU,
                    100,
                    100,
                    900,
                    600,
                    None,
                    None,
                    None,
                    None,
                )
                .expect("a window");
                let rect = || {
                    let mut r = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut r);
                    r
                };
                let topmost = || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
                let state = || {
                    (
                        rect(),
                        GetWindowLongPtrW(hwnd, GWL_STYLE),
                        IsZoomed(hwnd).as_bool(),
                        placement(hwnd).rcNormalPosition,
                    )
                };
                let popup = (WS_POPUP | WS_VISIBLE).0;
                let (screen, small) = (
                    monitor_rects(hwnd).0,
                    RECT {
                        left: 40,
                        top: 40,
                        right: 424,
                        bottom: 256,
                    },
                );
                for maximised in [false, true] {
                    let _ = ShowWindow(hwnd, if maximised { SW_MAXIMIZE } else { SW_SHOWNOACTIVATE });
                    let before = state();
                    assert_eq!(before.2, maximised);
                    let normal = NormalWindow::of(hwnd);
                    enter(hwnd, popup, HWND_TOP, screen);
                    assert_eq!((rect(), topmost()), (screen, false));
                    enter(hwnd, popup | WS_THICKFRAME.0, HWND_TOPMOST, small);
                    assert_eq!((rect(), topmost()), (small, true));
                    // From the mini player to full screen: above the other windows, but no longer above the topmost ones.
                    enter(hwnd, popup, HWND_NOTOPMOST, screen);
                    assert_eq!((rect(), topmost()), (screen, false));
                    normal.restore(hwnd);
                    assert_eq!(state(), before);
                    // Minimised, it still counts as what it comes back to.
                    assert_eq!(is_maximised(&placement(hwnd)), maximised);
                    let _ = ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
                    assert!(IsIconic(hwnd).as_bool());
                    assert_eq!(is_maximised(&placement(hwnd)), maximised);
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = DestroyWindow(hwnd);
                CloseDesktop(desktop);
            }
        };
        std::thread::spawn(test).join().unwrap();
    }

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
