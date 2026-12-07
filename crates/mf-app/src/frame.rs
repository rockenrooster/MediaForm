//! The custom title area (plans/02-ui.md §2.2): the client area reaches the top edge, the system keeps the
//! border, shadow, rounded corners and resizing, and MediaForm draws the caption buttons. Their hit codes
//! (`HTMINBUTTON`, `HTMAXBUTTON`, `HTCLOSE`) make Windows show snap layouts on the maximise button.
//!
//! Everything here reads `Cell`s, never the app state: these messages also arrive re-entrantly, while a
//! handler is running (SetWindowPos during a mode change sends WM_NCCALCSIZE at once).

use std::cell::Cell;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTCLOSE,
    HTLEFT, HTMAXBUTTON, HTMINBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsZoomed, NCCALCSIZE_PARAMS,
    SM_CXPADDEDBORDER, SM_CYFRAME,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Normal,
    Fullscreen,
    Mini,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameInfo {
    pub mode: Mode,
    pub dpi: u32,
    /// The top bar is showing (otherwise the top strip is part of the picture).
    pub top_visible: bool,
    /// Height of the title area in physical pixels.
    pub top_h: i32,
    /// Width of one caption button in physical pixels.
    pub button_w: i32,
}

thread_local! {
    static FRAME: Cell<FrameInfo> = Cell::new(FrameInfo { dpi: 96, top_h: 32, button_w: 46, top_visible: true, ..Default::default() });
}

pub fn set(info: FrameInfo) {
    FRAME.with(|f| f.set(info));
}

pub fn get() -> FrameInfo {
    FRAME.with(|f| f.get())
}

/// The resize border's thickness at the window's DPI.
pub fn frame_thickness(dpi: u32) -> i32 {
    // SAFETY: plain metrics queries.
    unsafe { GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) }
}

/// WM_NCCALCSIZE with wParam TRUE.
pub fn nccalcsize(hwnd: HWND, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    if wp.0 == 0 {
        return None;
    }
    let info = get();
    match info.mode {
        // Popup styles: the client area is the whole window.
        Mode::Fullscreen | Mode::Mini => Some(LRESULT(0)),
        Mode::Normal => {
            // SAFETY: lParam points at NCCALCSIZE_PARAMS for this message.
            unsafe {
                let params = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
                let top = params.rgrc[0].top;
                DefWindowProcW(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::WM_NCCALCSIZE,
                    wp,
                    lp,
                );
                let params = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
                params.rgrc[0].top = top;
                if IsZoomed(hwnd).as_bool() {
                    // Maximised windows extend past the monitor by the frame; keep the content on screen.
                    params.rgrc[0].top += frame_thickness(info.dpi);
                }
            }
            Some(LRESULT(0))
        }
    }
}

/// WM_NCHITTEST.
pub fn nchittest(hwnd: HWND, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let info = get();
    let screen = POINT {
        x: (lp.0 & 0xffff) as i16 as i32,
        y: ((lp.0 >> 16) & 0xffff) as i16 as i32,
    };
    let mut p = screen;
    let mut wr = RECT::default();
    // SAFETY: conversions and queries on our own window.
    unsafe {
        let _ = ScreenToClient(hwnd, &mut p);
        let _ = GetWindowRect(hwnd, &mut wr);
    }
    let (w, h) = (wr.right - wr.left, wr.bottom - wr.top);
    let _ = h;
    match info.mode {
        Mode::Fullscreen => Some(LRESULT(HTCLIENT as isize)),
        Mode::Mini => {
            let e = frame_thickness(info.dpi).max(6);
            let (left, right, top, bottom) = (p.x < e, p.x >= w - e, p.y < e, p.y >= h - e);
            let code = match (left, right, top, bottom) {
                (true, _, true, _) => HTTOPLEFT,
                (_, true, true, _) => HTTOPRIGHT,
                (true, _, _, true) => HTBOTTOMLEFT,
                (_, true, _, true) => HTBOTTOMRIGHT,
                (true, _, _, _) => HTLEFT,
                (_, true, _, _) => HTRIGHT,
                (_, _, true, _) => HTTOP,
                (_, _, _, true) => HTBOTTOM,
                _ => HTCLIENT,
            };
            Some(LRESULT(code as isize))
        }
        Mode::Normal => {
            // The system answers for the left, right and bottom borders.
            // SAFETY: default hit test for our own window.
            let def = unsafe {
                DefWindowProcW(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::WM_NCHITTEST,
                    wp,
                    lp,
                )
            };
            if def.0 != HTCLIENT as isize {
                return Some(def);
            }
            // SAFETY: plain query.
            let maximized = unsafe { IsZoomed(hwnd).as_bool() };
            let ft = frame_thickness(info.dpi);
            if !maximized && p.y < ft {
                let corner = ft * 2;
                let code = if p.x < corner {
                    HTTOPLEFT
                } else if p.x >= w - corner {
                    HTTOPRIGHT
                } else {
                    HTTOP
                };
                return Some(LRESULT(code as isize));
            }
            if info.top_visible && p.y < info.top_h {
                let mut cr = RECT::default();
                // SAFETY: plain query on our own window.
                let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut cr) };
                let bw = info.button_w;
                let x_from_right = (cr.right - cr.left) - p.x;
                let code = if x_from_right <= bw {
                    HTCLOSE
                } else if x_from_right <= 2 * bw {
                    HTMAXBUTTON
                } else if x_from_right <= 3 * bw {
                    HTMINBUTTON
                } else {
                    HTCAPTION
                };
                return Some(LRESULT(code as isize));
            }
            Some(LRESULT(HTCLIENT as isize))
        }
    }
}
