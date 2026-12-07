//! The application object: window, composition tree, engine session and state (spike version for
//! M0.3: video under a translucent overlay; the full interface replaces the overlay in M2).

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

use mf_core::{Effect, EngineConfig, OpenMode, Paths, Player, PlayerState, reduce};
use mf_engine::Node;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_F11, VK_LEFT, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::dev;
use crate::engine::{self, EngineReady};
use crate::gfx::{Color, Gfx, Layer, rect};
use crate::msg;
use crate::video::{VideoEvent, VideoOutput};
use crate::win;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub struct Args {
    pub files: Vec<String>,
}

struct Fonts {
    title: IDWriteTextFormat,
    body: IDWriteTextFormat,
}

struct Fullscreen {
    style: isize,
    placement: WINDOWPLACEMENT,
}

pub struct App {
    hwnd: HWND,
    gfx: Gfx,
    background: Layer,
    video_visual: windows::Win32::Graphics::DirectComposition::IDCompositionVisual2,
    overlay: Layer,
    empty: Layer,
    fonts: Fonts,
    dpi: u32,
    size: (u32, u32),
    video: VideoOutput,
    engine_slot: engine::Slot,
    hwnd_slot: Arc<AtomicIsize>,
    wake_posted: Arc<AtomicBool>,
    player: Option<Player>,
    state: PlayerState,
    paths: Paths,
    pending_open: Vec<String>,
    swapchain_attached: bool,
    first_frame_logged: bool,
    fullscreen: Option<Fullscreen>,
    stack: crate::gfx::Stack,
    stats: Vec<(String, String)>,
    started: Instant,
    window_ms: f64,
    loadfile_at: Option<Instant>,
}

const Z_BACKGROUND: u32 = 0;
const Z_VIDEO: u32 = 10;
const Z_EMPTY: u32 = 20;
const Z_OVERLAY: u32 = 30;

fn scale(dpi: u32, v: f32) -> f32 {
    (v * dpi as f32 / 96.0).round()
}

impl App {
    fn fonts(gfx: &Gfx, dpi: u32) -> windows::core::Result<Fonts> {
        Ok(Fonts {
            title: gfx.text_format(
                "Segoe UI Variable Text",
                scale(dpi, 15.0),
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
            )?,
            body: gfx.text_format(
                "Segoe UI Variable Text",
                scale(dpi, 12.0),
                DWRITE_FONT_WEIGHT_NORMAL,
            )?,
        })
    }

    fn layout(&mut self) {
        let (w, h) = self.size;
        // Background: an 8×8 black surface scaled to the client area.
        let _ = self.background.set_size(&self.gfx, 8, 8);
        // SAFETY: composition calls on the UI thread.
        unsafe {
            let m = windows::Foundation::Numerics::Matrix3x2::scale(w as f32 / 8.0, h as f32 / 8.0);
            let _ = self.background.visual.SetTransform2(&m);
            let _ = self.background.visual.SetBitmapInterpolationMode(
                windows::Win32::Graphics::DirectComposition::DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
            );
        }
        let ow = scale(self.dpi, 560.0)
            .min(w as f32 - scale(self.dpi, 32.0))
            .max(1.0) as u32;
        let oh = scale(self.dpi, 72.0) as u32;
        let _ = self.overlay.set_size(&self.gfx, ow, oh);
        self.overlay.set_offset(
            ((w - ow.min(w)) / 2) as f32,
            h.saturating_sub(oh + scale(self.dpi, 24.0) as u32) as f32,
        );
        let _ = self
            .empty
            .set_size(&self.gfx, w.max(1), (scale(self.dpi, 80.0)) as u32);
        self.empty
            .set_offset(0.0, (h as f32 - scale(self.dpi, 80.0)) / 2.0);
        self.overlay.dirty = true;
        self.empty.dirty = true;
        self.background.dirty = true;
        self.video.resize(w.max(1), h.max(1));
    }

    fn flush(&mut self) {
        let has_media =
            !self.state.path.is_empty() || !self.pending_open.is_empty() || self.loadfile_at.is_some();
        self.attach(&self.background.visual.clone(), has_media, Z_BACKGROUND);
        self.attach(&self.empty.visual.clone(), !has_media, Z_EMPTY);
        if self.background.dirty {
            let _ = self
                .background
                .draw(|p| p.fill(rect(0.0, 0.0, 8.0, 8.0), Color::black(1.0)));
        }
        if self.overlay.dirty {
            let title = if self.state.path.is_empty() {
                "MediaForm".to_string()
            } else {
                self.state.display_title()
            };
            let pos = mf_core::format::time(self.state.position, self.state.duration >= 3600.0);
            let dur = mf_core::format::time(self.state.duration, self.state.duration >= 3600.0);
            let mut line = format!("{pos} / {dur}");
            if !self.state.hwdec.is_empty() {
                line.push_str(&format!(" · hw {}", self.state.hwdec));
            }
            for (k, v) in &self.stats {
                line.push_str(&format!(" · {k} {v}"));
            }
            let (w, h) = (self.overlay.w as f32, self.overlay.h as f32);
            let d = self.dpi;
            let fonts = &self.fonts;
            let _ = self.overlay.draw(|p| {
                p.fill_round(
                    rect(0.0, 0.0, w, h),
                    scale(d, 8.0),
                    Color::rgb(0x2b, 0x2b, 0x2b).alpha(0.80),
                );
                p.stroke_round(
                    rect(0.5, 0.5, w - 1.0, h - 1.0),
                    scale(d, 8.0),
                    Color::white(0.08),
                    1.0,
                );
                p.text(
                    &title,
                    &fonts.title,
                    rect(
                        scale(d, 16.0),
                        scale(d, 8.0),
                        w - scale(d, 32.0),
                        h / 2.0 - scale(d, 4.0),
                    ),
                    Color::white(1.0),
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                p.text(
                    &line,
                    &fonts.body,
                    rect(
                        scale(d, 16.0),
                        h / 2.0,
                        w - scale(d, 32.0),
                        h / 2.0 - scale(d, 8.0),
                    ),
                    Color::white(0.7),
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
            });
        }
        if self.empty.dirty {
            let (w, h) = (self.empty.w as f32, self.empty.h as f32);
            let fonts = &self.fonts;
            let _ = self.empty.draw(|p| {
                p.text(
                    "Drop a file here",
                    &fonts.title,
                    rect(0.0, 0.0, w, h),
                    Color::white(0.7),
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                );
            });
        }
        self.gfx.commit();
    }

    /// Shows or hides a root visual at depth `z`.
    fn attach(
        &mut self,
        visual: &windows::Win32::Graphics::DirectComposition::IDCompositionVisual2,
        on: bool,
        z: u32,
    ) {
        let root = self.gfx.root.clone();
        self.stack.set(&root, visual, z, on);
    }

    fn engine_ready(&mut self) {
        let ready = self.engine_slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        match ready {
            Some(Ok(EngineReady {
                mut player,
                loadfile_at,
                render_error,
                load_ms,
                start_ms,
                ..
            })) => {
                player.bind_ui_thread();
                let hwnd = self.hwnd_slot.clone();
                let posted = self.wake_posted.clone();
                player.handle_for_thread().set_wakeup_callback(move || {
                    if !posted.swap(true, Ordering::SeqCst) {
                        let h = hwnd.load(Ordering::SeqCst);
                        // SAFETY: posting to our own window.
                        let _ = unsafe {
                            PostMessageW(Some(HWND(h as *mut _)), msg::ENGINE_WAKE, WPARAM(0), LPARAM(0))
                        };
                    }
                });
                if loadfile_at.is_some() {
                    self.loadfile_at = loadfile_at;
                }
                self.stats
                    .push(("engine".into(), format!("{load_ms:.0}+{start_ms:.0} ms")));
                if let Some(e) = render_error {
                    self.stats.push(("video".into(), e));
                }
                if !self.pending_open.is_empty() {
                    let files = std::mem::take(&mut self.pending_open);
                    self.loadfile_at = Some(Instant::now());
                    player.open(&files, OpenMode::Replace);
                }
                self.player = Some(player);
                self.drain_engine();
            }
            Some(Err(e)) => {
                self.stats.push(("error".into(), e));
            }
            None => {}
        }
        self.overlay.dirty = true;
        self.flush();
    }

    fn drain_engine(&mut self) {
        self.wake_posted.store(false, Ordering::SeqCst);
        let Some(player) = self.player.as_mut() else {
            return;
        };
        let events = player.drain();
        for ev in &events {
            for fx in reduce(&mut self.state, ev) {
                match fx {
                    Effect::FileStarted => {
                        self.video.expect_first_frame();
                    }
                    Effect::PropertyReply { name, value, .. } => {
                        let text = match &value {
                            Node::Int64(v) => v.to_string(),
                            Node::Double(v) => format!("{v:.1}"),
                            Node::String(s) => s.clone(),
                            other => format!("{other:?}"),
                        };
                        if name != "time-pos" {
                            if let Some(slot) = self.stats.iter_mut().find(|(k, _)| *k == name) {
                                slot.1 = text;
                            } else {
                                self.stats.push((name, text));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if !events.is_empty() {
            self.overlay.dirty = true;
        }
    }

    fn video_events(&mut self) {
        for ev in self.video.take_events() {
            match ev {
                VideoEvent::SwapChain {
                    swapchain,
                    adapter,
                    renderer,
                    warp,
                } => {
                    // SAFETY: composition calls on the UI thread.
                    unsafe {
                        let _ = self.video_visual.SetContent(&swapchain.0);
                    }
                    if !self.swapchain_attached {
                        let v = self.video_visual.clone();
                        self.attach(&v, true, Z_VIDEO);
                        self.swapchain_attached = true;
                    }
                    let _ = (adapter, warp);
                    self.stats.push(("renderer".into(), renderer));
                }
                VideoEvent::FirstFrame { at } => {
                    if !self.first_frame_logged {
                        self.first_frame_logged = true;
                        if self.paths.dev.is_some() {
                            let (since, cpu, private_kb, ws_kb) = dev::process_now();
                            let after_loadfile = self
                                .loadfile_at
                                .map(|t| (at - t).as_secs_f64() * 1000.0)
                                .unwrap_or(-1.0);
                            let at_ms = since - at.elapsed().as_secs_f64() * 1000.0;
                            dev::timing_line(
                                &self.paths.dev_timing_log(),
                                &[
                                    ("window_ms", format!("{:.1}", self.window_ms)),
                                    ("first_frame_ms", format!("{at_ms:.1}")),
                                    ("after_loadfile_ms", format!("{after_loadfile:.1}")),
                                    ("cpu_ms", format!("{cpu:.1}")),
                                    ("private_kb", private_kb.to_string()),
                                    ("working_set_kb", ws_kb.to_string()),
                                ],
                            );
                        }
                    }
                }
                VideoEvent::DeviceLost => self.stats.push(("video".into(), "device lost".into())),
                VideoEvent::Failed(e) => self.stats.push(("video".into(), e)),
            }
        }
        self.overlay.dirty = true;
    }

    fn open(&mut self, files: Vec<String>) {
        if files.is_empty() {
            return;
        }
        self.first_frame_logged = true; // only the start-up file is timed
        match self.player.as_mut() {
            Some(p) => p.open(&files, OpenMode::Replace),
            None => self.pending_open = files,
        }
        self.flush();
    }

    fn toggle_fullscreen(&mut self) {
        let hwnd = self.hwnd;
        match self.fullscreen.take() {
            Some(fs) => win::defer(move || unsafe {
                // SAFETY: restoring our own window's style and placement.
                SetWindowLongPtrW(hwnd, GWL_STYLE, fs.style);
                let _ = SetWindowPlacement(hwnd, &fs.placement);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER,
                );
            }),
            None => {
                let mut placement = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                // SAFETY: reading our own window's state.
                let style = unsafe {
                    let _ = GetWindowPlacement(hwnd, &mut placement);
                    GetWindowLongPtrW(hwnd, GWL_STYLE)
                };
                self.fullscreen = Some(Fullscreen { style, placement });
                let (mon, _) = win::monitor_rects(hwnd);
                win::defer(move || unsafe {
                    // SAFETY: changing our own window's style and position.
                    SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
                    let _ = SetWindowPos(
                        hwnd,
                        Some(HWND_TOP),
                        mon.left,
                        mon.top,
                        mon.right - mon.left,
                        mon.bottom - mon.top,
                        SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
                    );
                });
            }
        }
    }

    fn dump(&mut self) {
        if self.paths.dev.is_none() {
            return;
        }
        let mut counters = serde_json::Map::new();
        if let Some(p) = &self.player {
            for name in [
                "frame-drop-count",
                "decoder-frame-drop-count",
                "vo-delayed-frame-count",
                "mistimed-frame-count",
                "hwdec-current",
                "estimated-vf-fps",
                "container-fps",
                "time-pos",
                "duration",
            ] {
                let v = p.blocking_allowed("development dump", |h| h.get_property(name).ok());
                let j = match v {
                    Some(Node::Int64(i)) => serde_json::json!(i),
                    Some(Node::Double(d)) => serde_json::json!(d),
                    Some(Node::String(s)) => serde_json::json!(s),
                    Some(Node::Flag(b)) => serde_json::json!(b),
                    _ => serde_json::Value::Null,
                };
                counters.insert(name.to_string(), j);
            }
        }
        let body = serde_json::json!({
            "phase": format!("{:?}", self.state.phase),
            "path": self.state.path,
            "paused": self.state.paused,
            "video_frames_presented": self.video.frames(),
            "client": [self.size.0, self.size.1],
            "dpi": self.dpi,
            "fullscreen": self.fullscreen.is_some(),
            "counters": counters,
        });
        let _ = std::fs::write(
            self.paths.data.join("state.json"),
            serde_json::to_string_pretty(&body).unwrap_or_default(),
        );
    }

    fn message(&mut self, msg_id: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        match msg_id {
            WM_SIZE => {
                let (w, h) = (
                    win::loword(lp.0 as usize) as u32,
                    win::hiword(lp.0 as usize) as u32,
                );
                self.video.set_hidden(wp.0 as u32 == SIZE_MINIMIZED);
                if wp.0 as u32 != SIZE_MINIMIZED && (w, h) != self.size && w > 0 && h > 0 {
                    self.size = (w, h);
                    self.layout();
                    self.flush();
                }
                Some(LRESULT(0))
            }
            msg::RELAYOUT => {
                let size = win::client_size(self.hwnd);
                if size != self.size && size.0 > 0 && size.1 > 0 {
                    self.size = size;
                    self.layout();
                    self.flush();
                }
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                self.dpi = win::hiword(wp.0) as u32;
                if let Ok(f) = Self::fonts(&self.gfx, self.dpi) {
                    self.fonts = f;
                }
                let r = unsafe { *(lp.0 as *const RECT) };
                let hwnd = self.hwnd;
                // SAFETY: applying the suggested rectangle to our own window.
                win::defer(move || unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                });
                Some(LRESULT(0))
            }
            WM_GETMINMAXINFO => {
                // SAFETY: lParam points at the structure for this message.
                let mmi = unsafe { &mut *(lp.0 as *mut MINMAXINFO) };
                mmi.ptMinTrackSize.x = scale(self.dpi, 480.0) as i32;
                mmi.ptMinTrackSize.y = scale(self.dpi, 270.0) as i32;
                Some(LRESULT(0))
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                // SAFETY: validating our own window; all content comes from composition.
                unsafe {
                    BeginPaint(self.hwnd, &mut ps);
                    let _ = EndPaint(self.hwnd, &ps);
                }
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                let vk = wp.0 as u16;
                if vk == VK_SPACE.0 {
                    let paused = self.state.paused;
                    if let Some(p) = self.player.as_mut() {
                        p.set_pause(!paused);
                    }
                } else if vk == VK_LEFT.0 || vk == VK_RIGHT.0 {
                    let d = if vk == VK_LEFT.0 { -5.0 } else { 5.0 };
                    if let Some(p) = self.player.as_mut() {
                        p.seek_relative(d);
                    }
                } else if vk == VK_UP.0 || vk == VK_DOWN.0 {
                    let v = self.state.volume + if vk == VK_UP.0 { 5.0 } else { -5.0 };
                    if let Some(p) = self.player.as_mut() {
                        p.set_volume(v);
                    }
                } else if vk == VK_F11.0
                    || vk == b'F' as u16
                    || (vk == VK_ESCAPE.0 && self.fullscreen.is_some())
                {
                    self.toggle_fullscreen();
                } else if ctrl && (vk == b'W' as u16 || vk == b'Q' as u16) {
                    let hwnd = self.hwnd;
                    // SAFETY: closing our own window.
                    win::defer(move || unsafe {
                        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                    });
                } else {
                    return None;
                }
                self.flush();
                Some(LRESULT(0))
            }
            WM_LBUTTONDBLCLK => {
                self.toggle_fullscreen();
                Some(LRESULT(0))
            }
            WM_DROPFILES => {
                let hdrop = HDROP(wp.0 as *mut _);
                let mut files = Vec::new();
                // SAFETY: the drop handle from this message, released with DragFinish.
                unsafe {
                    let n = DragQueryFileW(hdrop, u32::MAX, None);
                    for i in 0..n {
                        let len = DragQueryFileW(hdrop, i, None) as usize;
                        let mut buf = vec![0u16; len + 1];
                        DragQueryFileW(hdrop, i, Some(&mut buf));
                        files.push(mf_win::from_wide(&buf));
                    }
                    DragFinish(hdrop);
                }
                files.sort_by_key(|f| f.to_lowercase());
                self.open(files);
                Some(LRESULT(0))
            }
            WM_TIMER => {
                if wp.0 == msg::TIMER_POSITION
                    && let Some(p) = self.player.as_mut()
                {
                    p.request_position();
                    p.request("frame-drop-count");
                    p.request("decoder-frame-drop-count");
                }
                Some(LRESULT(0))
            }
            msg::ENGINE_READY => {
                self.engine_ready();
                Some(LRESULT(0))
            }
            msg::ENGINE_WAKE => {
                self.drain_engine();
                self.flush();
                Some(LRESULT(0))
            }
            msg::VIDEO => {
                self.video_events();
                self.flush();
                Some(LRESULT(0))
            }
            WM_CLOSE => {
                // Hide at once; then stop video before the engine (render context before core).
                let hwnd = self.hwnd;
                // SAFETY: hiding our own window.
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                self.video.shutdown();
                self.player = None;
                win::defer(move || unsafe {
                    // SAFETY: destroying our own window after the app state is released.
                    let _ = DestroyWindow(hwnd);
                });
                Some(LRESULT(0))
            }
            WM_DESTROY => {
                // SAFETY: ends the message loop.
                unsafe { PostQuitMessage(0) };
                Some(LRESULT(0))
            }
            other if other == dump_message() => {
                self.dump();
                Some(LRESULT(1))
            }
            _ => None,
        }
    }
}

fn dump_message() -> u32 {
    thread_local! { static ID: u32 = unsafe { RegisterWindowMessageW(w!("MediaForm.Dump")) }; }
    ID.with(|v| *v)
}

/// Messages that arrive while the app state is borrowed (sent synchronously by a call a handler
/// made). Only what must be answered now is handled; size changes are re-run later.
fn reentrant(hwnd: HWND, msg_id: u32, _wp: WPARAM, _lp: LPARAM) -> Option<LRESULT> {
    if msg_id == WM_SIZE {
        // SAFETY: posting to our own window.
        let _ = unsafe { PostMessageW(Some(hwnd), msg::RELAYOUT, WPARAM(0), LPARAM(0)) };
    }
    None
}

extern "system" fn wndproc(hwnd: HWND, msg_id: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = APP.with(|cell| match cell.try_borrow_mut() {
        Ok(mut slot) => match slot.as_mut() {
            Some(app) => app.message(msg_id, wp, lp),
            None => None,
        },
        Err(_) => reentrant(hwnd, msg_id, wp, lp),
    });
    // SAFETY: default handling for our own window.
    let result = handled.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg_id, wp, lp) });
    win::run_deferred();
    result
}

pub fn run(args: Args) -> i32 {
    let started = Instant::now();
    let paths = Paths::from_env();
    let _ = paths.ensure();
    mf_core::log::init(&paths.logs());
    mf_core::log::info(&format!("MediaForm {} starting", env!("APP_VERSION")));
    let pictures = std::env::var_os("USERPROFILE")
        .map(|p| std::path::PathBuf::from(p).join("Pictures").join("MediaForm"))
        .unwrap_or_else(std::env::temp_dir);
    let cfg = EngineConfig::new(paths.watch_later(), paths.shader_cache(), pictures);

    // The engine and the video device start while the window is being created.
    let (handle_tx, handle_rx) = mpsc::channel();
    let (ctx_tx, ctx_rx) = mpsc::channel();
    let video = VideoOutput::spawn((1280, 720), handle_rx, ctx_tx);
    let slot: engine::Slot = Arc::new(Mutex::new(None));
    let hwnd_slot = Arc::new(AtomicIsize::new(0));
    let has_file = !args.files.is_empty();
    let offscreen = paths.dev.is_some() && std::env::var("MEDIAFORM_DEV_OFFSCREEN").as_deref() == Ok("1");
    win::set_offscreen(offscreen);
    let (x, y) = if offscreen {
        win::offscreen_origin()
    } else {
        (CW_USEDEFAULT, CW_USEDEFAULT)
    };
    let ex_style = if offscreen {
        WS_EX_NOREDIRECTIONBITMAP | WS_EX_ACCEPTFILES | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
    } else {
        WS_EX_NOREDIRECTIONBITMAP | WS_EX_ACCEPTFILES
    };
    engine::spawn(
        cfg,
        args.files.clone(),
        handle_tx,
        ctx_rx,
        slot.clone(),
        hwnd_slot.clone(),
    );

    // SAFETY: standard window creation on the UI thread.
    let hwnd = unsafe {
        let instance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("MediaForm.Main"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let title = match &paths.dev {
            Some(n) => mf_win::to_wide(format!("MediaForm ({n})")),
            None => mf_win::to_wide("MediaForm"),
        };
        match CreateWindowExW(
            ex_style,
            w!("MediaForm.Main"),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            1280,
            720,
            None,
            None,
            Some(instance.into()),
            None,
        ) {
            Ok(h) => h,
            Err(_) => return 1,
        }
    };
    hwnd_slot.store(hwnd.0 as isize, Ordering::SeqCst);
    video.set_hwnd(hwnd);
    // SAFETY: attributes of our own window (ignored on systems without them).
    unsafe {
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const i32).cast(),
            4,
        );
        let backdrop = DWMSBT_MAINWINDOW;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&backdrop as *const windows::Win32::Graphics::Dwm::DWM_SYSTEMBACKDROP_TYPE).cast(),
            4,
        );
        DragAcceptFiles(hwnd, true);
    }
    let gfx = match Gfx::new(hwnd) {
        Ok(g) => g,
        Err(_) => return 1,
    };
    let dpi = win::dpi(hwnd);
    let fonts = match App::fonts(&gfx, dpi) {
        Ok(f) => f,
        Err(_) => return 1,
    };
    let (background, overlay, empty, video_visual) =
        match (Layer::new(&gfx), Layer::new(&gfx), Layer::new(&gfx), gfx.visual()) {
            (Ok(a), Ok(b), Ok(c), Ok(d)) => (a, b, c, d),
            _ => return 1,
        };
    let size = win::client_size(hwnd);
    let mut app = App {
        hwnd,
        gfx,
        background,
        video_visual,
        overlay,
        empty,
        fonts,
        dpi,
        size,
        video,
        engine_slot: slot,
        hwnd_slot,
        wake_posted: Arc::new(AtomicBool::new(false)),
        player: None,
        state: PlayerState::new(),
        paths,
        pending_open: Vec::new(),
        swapchain_attached: false,
        first_frame_logged: !has_file,
        fullscreen: None,
        stack: crate::gfx::Stack::default(),
        stats: Vec::new(),
        started,
        window_ms: 0.0,
        loadfile_at: None,
    };
    if has_file {
        app.loadfile_at = Some(Instant::now());
    }
    app.layout();
    app.attach(&app.overlay.visual.clone(), true, Z_OVERLAY);
    app.flush();
    // SAFETY: the overlay's statistics refresh.
    unsafe { SetTimer(Some(hwnd), msg::TIMER_POSITION, 250, None) };
    APP.with(|c| *c.borrow_mut() = Some(app));
    // SAFETY: showing our own window; the app state is not borrowed.
    unsafe {
        let _ = ShowWindow(
            hwnd,
            if offscreen {
                SW_SHOWNOACTIVATE
            } else {
                SW_SHOWNORMAL
            },
        );
    }
    APP.with(|c| {
        if let Some(app) = c.borrow_mut().as_mut() {
            app.window_ms = dev::process_now().0;
            let _ = app.started;
            // The engine may have finished before the window existed.
            if app.engine_slot.lock().map(|s| s.is_some()).unwrap_or(false) {
                app.engine_ready();
            }
            app.video_events();
            app.flush();
        }
    });

    let mut m = MSG::default();
    // SAFETY: the standard message loop.
    unsafe {
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    APP.with(|c| c.borrow_mut().take());
    0
}
