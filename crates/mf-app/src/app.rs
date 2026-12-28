//! The application object: window, composition tree, engine session, interface state and input
//! (plans/02-ui.md). One `App` lives on the UI thread in a `RefCell`, borrowed for one message at a time;
//! window operations that send messages back are deferred (`win::defer`).

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use mf_core::filetypes::{self, Opening, Sorted};
use mf_core::player::OpenMode;
use mf_core::resume::{self, Leave};
use mf_core::settings::{LoadOutcome, Placement};
use mf_core::state::{LoopMode, MediaKind, Phase};
use mf_core::{Effect, EngineConfig, Paths, Player, PlayerState, Settings, reduce};
use mf_engine::Node;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::DirectComposition::IDCompositionVisual2;
use windows::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::dev;
use crate::engine::{self, EngineReady};
use crate::frame::{self, FrameInfo, Mode};
use crate::gfx::{Color, Gfx, Layer, Stack, rect};
use crate::msg;
use crate::ui::*;
use crate::video::{VideoEvent, VideoOutput};
use crate::views::{self, Ctx};
use crate::win;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub struct Args {
    pub files: Vec<String>,
    pub append: bool,
    pub paths: Paths,
    pub settings: Settings,
    pub outcome: LoadOutcome,
}

/// Width of the bars' scrim surfaces, stretched across the window by the compositor.
const SCRIM_W: u32 = 4;
const Z_BG: u32 = 0;
const Z_VIDEO: u32 = 10;
/// The photo view's picture (plans/05-photos.md §3.4).
const Z_PHOTO: u32 = 11;
const Z_ART_BG: u32 = 12;
const Z_ART: u32 = 14;
/// The replay card (DEC-063) over the dimmed picture, under the bars.
const Z_END_DIM: u32 = 16;
const Z_END: u32 = 17;
const Z_EMPTY: u32 = 20;
const Z_CHROME: u32 = 30;
const Z_MINI: u32 = 35;
const Z_CENTER: u32 = 40;
const Z_TOAST: u32 = 50;
const Z_SHEET: u32 = 60;
const Z_FLYOUT: u32 = 70;
const Z_TOOLTIP: u32 = 80;
const Z_DROP: u32 = 90;
const Z_DROP_TEXT: u32 = 91;

/// The mini player's shape for sound, and while nothing is known of the picture: 16:9.
const MINI_SHAPE: f32 = 9.0 / 16.0;
/// Its smallest size.
const MINI_MIN: (f32, f32) = (240.0, 135.0);

const SPEEDS: [f64; 9] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];

struct Layers {
    bg: Layer,
    video: IDCompositionVisual2,
    /// The photo view's picture at the size it was decoded, placed by its transform (plans/05-photos.md §3.4).
    photo: Layer,
    art_bg: Layer,
    art: Layer,
    /// The replay card (DEC-063) and the dimming under it: a few pixels stretched across the window, like `drop`.
    end_dim: Layer,
    end: Layer,
    empty: Layer,
    chrome: IDCompositionVisual2,
    /// The bars' gradient scrims: a few pixels wide, stretched across the window by the compositor, so that showing
    /// the bars redraws only their controls (B10 with the interface on WARP, DEC-039).
    top_scrim: Layer,
    top: Layer,
    bottom_scrim: Layer,
    bottom: Layer,
    /// The seek row, the one part of the bars that changes while something plays.
    seek: Layer,
    mini: Layer,
    center: Layer,
    toast: Layer,
    sheet: Layer,
    flyout: Layer,
    tooltip: Layer,
    drop: Layer,
    drop_text: Layer,
}

/// Something the interface asks the player or the window to do.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cmd {
    TogglePause,
    SeekBy(f64),
    SeekTo(f64, bool),
    SeekPercent(f64),
    SeekEnd,
    Volume(f64),
    VolumeBy(f64),
    ToggleMute,
    Next,
    Prev,
    Chapter(i64),
    Frame(bool),
    SpeedStep(i32),
    SpeedReset,
    ToggleFullscreen,
    ToggleMini,
    ToggleOnTop,
    Open {
        folder: bool,
    },
    Screenshot,
    /// The frame, cover or photo on screen, onto the clipboard.
    CopyPicture,
    /// The failed file again.
    Retry,
    CycleSub,
    CycleAudio,
    ToggleSubs,
    Flyout(FlyoutKind),
    Sheet(SheetKind),
    Close,
    Minimize,
    MaximizeToggle,
    Escape,
}

impl Cmd {
    /// Goes on for as long as its key is held. Everything else happens once: a held key repeats about 30 times a second,
    /// and each repeat would switch it back again.
    fn runs_on(self) -> bool {
        matches!(
            self,
            Cmd::SeekBy(_) | Cmd::VolumeBy(_) | Cmd::Chapter(_) | Cmd::Frame(_) | Cmd::SpeedStep(_)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reply {
    /// The cover of the file of this number (`PlayerState::file_serial`).
    Cover(u64),
    /// How wide that file's cover came from its decoder; nothing if it cannot be read.
    CoverWidth(u64),
    /// The frame for `Cmd::CopyPicture`, of a film that shows turned by so many degrees (`photos::turned`).
    Copy(i64),
    /// The engine has read the queue's list file of this number; whether a folder plays now (`Player::open_folder`).
    List(u32, bool),
    /// The toast says what the engine did: it saves nothing when the name exists already. Of a turned film like `Copy`.
    Screenshot(i64),
    ResumeCheck,
    FileFormat,
    LossPosition,
    RecoverPosition,
    /// A subtitle file was added to the file of this number (`PlayerState::file_serial`), or could not be: the next one
    /// follows (`add_subtitles`).
    Subtitles(u64),
}

/// What a worker learned from the file system for the UI thread, which never waits on it: a share that does not answer
/// holds a call for the network's timeout (PLAN D8). Taken on `TASK_DONE` 5.
enum Answer {
    /// A failed file, once the file system says why: the engine's sentence, the better one, and whether trying again may
    /// help.
    Failure(String, String, bool),
    /// Open number `u64`, once its folders were looked into (`filetypes::expand`).
    Opened(u64, Opening, OpenMode),
    /// Open number `u64` was a recent file that is no longer there.
    Gone(u64, String),
    /// The photos beside the photo opened alone, for photo view number `u64`.
    Photos(u64, Vec<String>),
    /// A picture for the clipboard (`platform::dib`), or that it could not be made.
    Copied(Option<Vec<u8>>),
    /// The cover of the file of this number, reduced to what can show of it, or that there is none to be had.
    Cover(u64, Option<views::Cover>),
}

/// What the sound view's pictures were drawn from. They are drawn again only when one of these changed: scaling and
/// blurring a cover takes longer than everything else the interface draws.
#[derive(Clone, PartialEq)]
struct ArtLook {
    /// The file whose cover it is.
    cover: Option<u64>,
    mini: bool,
    dpi: u32,
    contrast: Option<crate::gfx::Contrast>,
    size: (u32, u32),
    texts: [String; 3],
}

/// An open that waits its turn (`App::next_open`).
struct Waiting {
    files: Vec<String>,
    mode: OpenMode,
    /// From the list of recent files: it may be gone, which the file system says first.
    recent: bool,
}

const TICKS_PER_MS: u64 = 10_000;

/// A start with a file whose first frame comes later than this leaves the times of its steps in the log.
const SLOW_START_MS: f64 = 500.0;

/// How long the cover of the song before stays at most, and a song's own is waited for before it counts as unreadable.
const COVER_WAIT_MS: u32 = 800;

/// Whether a launch goes on with the set being gathered (times in FILETIME ticks): it started within 1.5 s of the set's
/// first launch, or within a second of its last. The second rule is for a busy PC, where each launch of a selection was
/// seen to take 200 to 500 ms and 1.5 s are over after a few of them (DEC-068). Hand-overs do not arrive in the order of
/// their launches. A double-click is told apart by asking Explorer, not by time (DEC-054).
fn joins_set(first: Option<u64>, last: Option<u64>, launched: u64) -> bool {
    let since = |t: u64| launched.saturating_sub(t) / TICKS_PER_MS;
    first.is_some_and(|t| since(t) < 1500) || last.is_some_and(|t| since(t) < 1000)
}

/// Hands an open to the engine. A folder's files, and more chosen files than a few, go as one list (`list`, removed when
/// the engine answers: `Reply::List`).
fn play(player: &mut Player, open: &Opening, mode: OpenMode, list: &std::path::Path) -> Option<u64> {
    const FEW: usize = 32;
    if open.from_folder() {
        player.open_folder(&open.files, mode, list)
    } else if open.files.len() > FEW {
        player.open_many(&open.files, mode, list)
    } else {
        player.open(&open.files, mode);
        None
    }
}

/// The picture of the engine's `screenshot-raw` (a map with `w`, `h`, `stride` and `data`), its rows packed and opaque.
fn raw_picture(value: &Node) -> Option<(u32, u32, Vec<u8>)> {
    let Node::Map(entries) = value else { return None };
    let get = |k: &str| entries.iter().find(|(n, _)| n == k).map(|(_, v)| v);
    let num = |k: &str| match get(k) {
        Some(Node::Int64(i)) => *i as usize,
        _ => 0,
    };
    let (w, h, stride) = (num("w"), num("h"), num("stride"));
    let Some(Node::ByteArray(data)) = get("data") else {
        return None;
    };
    if w == 0 || h == 0 || stride < w * 4 || data.len() < stride * h {
        return None;
    }
    let mut bgra = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        bgra.extend_from_slice(&data[row * stride..row * stride + w * 4]);
    }
    for a in bgra.iter_mut().skip(3).step_by(4) {
        *a = 255;
    }
    Some((w as u32, h as u32, bgra))
}

pub struct App {
    hwnd: HWND,
    gfx: Gfx,
    m: Metrics,
    fonts: Fonts,
    accent: Color,
    layers: Layers,
    stack: Stack,
    video: VideoOutput,
    engine_slot: engine::Slot,
    hwnd_slot: Arc<AtomicIsize>,
    wake_posted: Arc<AtomicBool>,
    player: Option<Player>,
    state: PlayerState,
    ix: Interaction,
    controls: Vec<Control>,
    settings_rows: Vec<SettingRow>,
    mode: Mode,
    /// The normal window, from the first special mode until the return to normal, whatever lies between.
    saved: Option<win::NormalWindow>,
    /// The picture's shape (height over width) the mini player was last placed for.
    mini_shape: f32,
    /// Whether the pointer shows over this window: it goes with the bars (`show_pointer`).
    pointer_shown: bool,
    maximized: bool,
    size: (u32, u32),
    title: String,
    paths: Paths,
    settings: Settings,
    /// The settings as this window last loaded or saved them: a save writes only what changed since (another window
    /// may have saved meanwhile).
    settings_base: Settings,
    settings_dirty: bool,
    pending_open: Opening,
    /// Opens waiting, in order, behind the one whose folders are being looked into (`Answer::Opened`), and its number.
    open_waiting: VecDeque<Waiting>,
    open_asking: Option<(u64, OpenMode)>,
    open_asks: u64,
    answers: Arc<Mutex<Vec<Answer>>>,
    /// The file that was asked to play, until it plays (`path_loaded`).
    asked: Option<String>,
    /// Subtitles opened together with a video, until that video has loaded: its path, and the files.
    subtitles_for: Vec<(String, Vec<String>)>,
    /// The subtitle files still to add to the file that plays (`add_subtitles`).
    subtitles_next: VecDeque<String>,
    /// Numbers the queue's list files (`list_file`).
    lists: u32,
    /// Numbers the photo views, so the photos beside one arrive only to it.
    photo_gen: u64,
    user_opened: HashSet<String>,
    /// When the entry that remembers the place in this file was last written; none while there is none (`keep_place`).
    place_written: Option<Instant>,
    /// This file was left (`leave_current`), whether or not the engine's news of the next one has come yet.
    left: bool,
    /// The window is closing: everything is saved, and nothing saves again.
    closing: bool,
    /// It closes for an installer, which replaces the program: it must not start again by itself.
    for_setup: bool,
    failed: Option<String>,
    /// Trying the failed file again may help (`errors::explain`).
    failed_again: bool,
    update_dot: bool,
    /// The update banner (DEC-055): what it shows, the version "Later" hid it for until the next start, the last
    /// failure, and the development aid `MEDIAFORM_DEV_FAKE_UPDATE=<version>` that shows it without an update.
    banner: Option<views::Banner>,
    update_later: Option<String>,
    update_error: Option<String>,
    fake_update: Option<String>,
    /// Install now was pressed: the download, its check and the hand-over to the installer are under way.
    update_installing: bool,
    /// The drill asked for "check, then install if newer" (`msg::DEV_UPDATE_NOW`, development instances).
    update_auto_install: bool,
    mini_hover: bool,
    /// The cover, and the file it is of (`PlayerState::file_serial`).
    cover: Option<views::Cover>,
    cover_file: u64,
    /// The engine has this file's picture (`VideoEvent::Picture`); its cover was asked for (`ask_cover`), and could not be
    /// had.
    picture_in: bool,
    /// How many pictures the engine had given when the file before still played.
    picture_base: u64,
    cover_asked: bool,
    cover_failed: bool,
    /// The song names a cover that the engine cannot read: it shows like one without a cover. A large one takes a while to
    /// decode, and is given until then.
    cover_unreadable: bool,
    cover_until: Instant,
    art_look: Option<ArtLook>,
    /// How often they were drawn, for the dump.
    art_draws: u32,
    /// The same for the title bar (`views::top_look`), and for the layers of one colour and the bars' shadings: whether
    /// there is media, and high contrast.
    top_look: u64,
    /// The title bar may have changed: its look tells.
    top_maybe: bool,
    plain_look: Option<(bool, Option<crate::gfx::Contrast>)>,
    /// The position as it was drawn last (`show_position`).
    position_look: views::PositionLook,
    /// How often the engine's picture came to show, for the dump.
    engine_picture_shows: u32,
    pending_replies: Vec<(u64, Reply)>,
    /// The position timer's interval in ms, 0 while stopped.
    position_timer: u32,
    hide_timer: bool,
    spinner_phase: f32,
    dirty_all: bool,
    window_ms: f64,
    /// When the engine was given what was opened last, until that is over; and the number of the last file before it.
    loadfile_at: Option<Instant>,
    loadfile_after: u64,
    first_frame_logged: bool,
    swapchain_attached: bool,
    offscreen: bool,
    last_click: Option<Instant>,
    dbl_pending_pause: bool,
    post_started: bool,
    offscreen_restore: Option<RECT>,
    started_at: Instant,
    /// This process's creation time (FILETIME ticks): bursts are measured on when launches started (DEC-043).
    created_ticks: u64,
    own_files: Vec<String>,
    burst_open: Vec<String>,
    burst_append: Vec<String>,
    burst_anchor: Vec<String>,
    /// Launch time (FILETIME ticks) of the burst's first member.
    burst_started: Option<u64>,
    /// The burst's origin was asked of Explorer (a multi-selection, or not known), and when its last launch started
    /// (FILETIME ticks): the rest of a selection arriving is not asked about again (DEC-054).
    burst_checked: bool,
    burst_last: Option<u64>,
    smtc: Option<crate::smtc::Smtc>,
    entering: Vec<IDCompositionVisual2>,
    updater: Option<Arc<mf_core::update::UpdateService>>,
    update_result: Arc<Mutex<Option<Result<std::path::PathBuf, String>>>>,
    pending_continue: Option<crate::updates::Continue>,
    /// The photo view (plans/05-photos.md), while photos are open instead of media, and its decoders (made on the
    /// first photo and kept). `photo_upload`: the layer needs the shown picture drawn into it.
    photo: Option<crate::photos::PhotoView>,
    photo_pool: Option<crate::photos::Pool>,
    photo_upload: bool,
    /// The last key-down was the keyboard repeating a held key (lParam bit 30).
    key_repeat: bool,
    /// Where the file with a picture was when the video device was lost, and its place in the queue.
    video_resume: Option<(crate::updates::Continue, Option<usize>)>,
    flush_count: u64,
    flush_worst_ms: f64,
    /// How long the last flushes took, for the dump (development instances): one worst value says little on a busy PC.
    flush_recent: VecDeque<f64>,
    /// Seconds after start of the worst flush counted (development dump).
    flush_worst_at: f64,
    input_worst_ms: f64,
    /// When B10's counters start: 2 s after the first frame, or after start-up when nothing was opened.
    interactive_from: Option<Instant>,
    leaving: Vec<(IDCompositionVisual2, Instant)>,
    taskbar: Option<crate::taskbar::Taskbar>,
    taskbar_ready: bool,
    thumbs: Option<crate::thumbs::Thumbs>,
    thumb_img: Option<crate::thumbs::Thumb>,
    thumb_asked: Vec<(f64, Instant)>,
    thumb_latencies: Vec<f64>,
    sub_pos: i64,
    keep: mf_core::power::Keep,
    minimized: bool,
    handover_at: Option<Instant>,
    renderer_requested: bool,
    renderer_slot: Arc<Mutex<Option<(Result<crate::gfx::RendererParts, String>, Option<Color>)>>>,
}

macro_rules! ctx {
    ($s:ident) => {
        Ctx {
            gfx: &$s.gfx,
            m: &$s.m,
            f: &$s.fonts,
            st: &$s.state,
            ix: &$s.ix,
            controls: &$s.controls,
            accent: $s.accent,
            w: $s.size.0 as f32,
            h: $s.size.1 as f32,
            fullscreen: $s.mode == Mode::Fullscreen,
            maximized: $s.maximized,
            mini: $s.mode == Mode::Mini,
            show_remaining: $s.settings.show_remaining,
            title: &$s.title,
            recent: &$s.settings.recent,
            settings_rows: &$s.settings_rows,
            failed: $s.failed.as_deref(),
            retry: $s.failed_again,
            has_media: $s.photo.is_some()
                || has_media(
                    &$s.state,
                    &$s.pending_open.files,
                    $s.loadfile_at.is_some(),
                    $s.failed.is_some(),
                ),
            photo: $s.photo.as_ref().map(|v| views::PhotoInfo {
                index: v.index,
                count: v.list.len(),
                zoom: v.zoom.map(|z| (z * 100.0).round() as u32),
                slideshow: v.slideshow,
                codec_link: v.error(v.index).and_then(crate::photos::codec_link).is_some(),
            }),
            update_dot: $s.update_dot,
            banner: $s.banner.as_ref(),
            cover: $s.cover.as_ref(),
        }
    };
}

fn has_media(st: &PlayerState, pending: &[String], loading: bool, failed: bool) -> bool {
    if failed && st.queue.len() <= 1 {
        return false;
    }
    !st.path.is_empty() || !pending.is_empty() || (loading && st.phase != Phase::Failed)
}

/// The system's high-contrast colours, or a fixed dark set for development instances with`nMEDIAFORM_DEV_HC=1`.
/// After the core's hook has written `error.log`, a panic tells the user where the log is (plans/03-platform-release.md
/// §12), then the process ends. The box runs on its own thread so that it cannot pump this thread's window messages
/// into a half-finished state. Off-screen development instances (the automated runs) only log.
fn install_panic_message(paths: &Paths) {
    let logged = std::panic::take_hook();
    let log = paths.logs().join("error.log");
    let quiet = paths.dev.is_some() && std::env::var_os("MEDIAFORM_DEV_OFFSCREEN").is_some();
    std::panic::set_hook(Box::new(move |info| {
        logged(info);
        if quiet {
            return;
        }
        let text = format!(
            "MediaForm stopped because of an internal error.\n\nThe details are in {}",
            log.display()
        );
        let shown = std::thread::spawn(move || {
            let (t, c) = (mf_win::to_wide(&text), mf_win::to_wide("MediaForm"));
            // SAFETY: NUL-terminated strings that outlive the call; no owner window.
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
                    None,
                    PCWSTR(t.as_ptr()),
                    PCWSTR(c.as_ptr()),
                    windows::Win32::UI::WindowsAndMessaging::MB_OK
                        | windows::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
                )
            };
        });
        let _ = shown.join();
    }));
}

fn read_contrast(dev: bool) -> Option<crate::gfx::Contrast> {
    use windows::Win32::Graphics::Gdi::{
        COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
    };
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    if dev && std::env::var("MEDIAFORM_DEV_HC").as_deref() == Ok("1") {
        return Some(crate::gfx::Contrast {
            back: Color::rgb(0, 0, 0),
            text: Color::rgb(255, 255, 255),
            hot: Color::rgb(26, 235, 255),
            gray: Color::rgb(63, 242, 63),
        });
    }
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: reads a system setting into a local structure.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut _ as *mut std::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok();
    if !ok || (hc.dwFlags.0 & HCF_HIGHCONTRASTON.0) == 0 {
        return None;
    }
    let sys = |i| {
        // SAFETY: plain system colour query.
        let v = unsafe { GetSysColor(i) };
        Color::rgb(
            (v & 0xff) as u8,
            ((v >> 8) & 0xff) as u8,
            ((v >> 16) & 0xff) as u8,
        )
    };
    Some(crate::gfx::Contrast {
        back: sys(COLOR_WINDOW),
        text: sys(COLOR_WINDOWTEXT),
        hot: sys(COLOR_HIGHLIGHT),
        gray: sys(COLOR_GRAYTEXT),
    })
}

fn animations_enabled() -> bool {
    let mut on = windows::core::BOOL(1);
    // SAFETY: reads a system setting into a local.
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut _ as *mut std::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    on.as_bool()
}

/// `WM_COPYDATA` kinds: paths separated by NUL. Open and append come from a second launch (M4.1); the drop
/// is a development hook that stands in for `WM_DROPFILES` (whose handle cannot cross processes).
const COPY_OPEN: usize = 0x4D46_0001;
const COPY_APPEND: usize = 0x4D46_0002;
const COPY_DEV_DROP: usize = 0x4D46_0100;
/// Development instances: a test hook by name (tests/ui; `lose-device`).
const COPY_DEV_COMMAND: usize = 0x4D46_0101;

fn taskbar_created_message() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    // SAFETY: registering a message name.
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) })
}

fn key_message() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    // SAFETY: registering a message name.
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("MediaForm.Key")) })
}

fn dump_message() -> u32 {
    thread_local! {
        // SAFETY: registering a message name.
        static ID: u32 = unsafe { RegisterWindowMessageW(w!("MediaForm.Dump")) };
    }
    ID.with(|v| *v)
}

fn hit_code_id(code: u32) -> Option<Id> {
    match code {
        HTMINBUTTON => Some(Id::Minimize),
        HTMAXBUTTON => Some(Id::Maximize),
        HTCLOSE => Some(Id::Close),
        _ => None,
    }
}

impl App {
    fn px(&self, v: f32) -> f32 {
        self.m.px(v)
    }

    fn has_media(&self) -> bool {
        self.photo.is_some()
            || has_media(
                &self.state,
                &self.pending_open.files,
                self.loadfile_at.is_some(),
                self.failed.is_some(),
            )
    }

    fn picture_shown(&self) -> bool {
        self.photo.is_some() || (self.has_media() && self.state.kind != MediaKind::Audio)
    }

    /// The engine's own picture is what shows: a file with a picture is open, or sound whose cover could not be taken from
    /// the engine. Not for other sound: the surface would still hold the last file's frame.
    fn engine_picture(&self) -> bool {
        self.photo.is_none()
            && self.has_media()
            && self.cover.is_none()
            && (self.state.kind != MediaKind::Audio || (self.has_cover_track() && self.cover_failed))
    }

    /// This is sound with a cover: one that shows, is still to come, or could not be taken from the engine. Not one that
    /// the engine cannot read.
    fn has_cover_track(&self) -> bool {
        self.state.albumart && !self.cover_unreadable
    }

    /// The cover is still that of the song before: it stays, as its view does, until the next one's is there, so that the
    /// view changes once from song to song. It was three times: to the engine's old picture or a note, to its new one, and
    /// to the new cover.
    fn cover_is_old(&self) -> bool {
        self.cover.is_some() && self.cover_file != self.state.file_serial
    }

    /// The engine draws only while its picture can be seen: the window is not minimised and `engine_picture`. Kept in
    /// step on every layout, not only on a resize: a window that was empty (or showed sound) when it was last sized
    /// must draw the video it opens next.
    fn sync_video_hidden(&mut self) {
        let hidden = self.minimized || !self.engine_picture();
        self.engine_picture_shows += u32::from(self.video.set_hidden(hidden) && !hidden);
    }

    /// The video device is back after a driver restart (plans/01-engine.md §5.3): the file that showed a picture
    /// opens again at its place in the queue, where it was and paused or not as it was. The engine had stopped its
    /// video (and moved past a file without sound), so opening it again is what brings the picture back.
    fn resume_video(&mut self) {
        let Some((c, index)) = self.video_resume.take() else {
            return;
        };
        mf_core::log::info(&format!(
            "video: opening the file again at {:.1} s after the device came back",
            c.position
        ));
        if let Some(p) = self.player.as_mut() {
            match index {
                Some(i) => p.command(&["playlist-play-index", &i.to_string()]),
                None => p.command(&["loadfile", &c.path, "replace"]),
            };
        }
        self.pending_continue = Some(c);
        self.toast("The graphics driver restarted; playback continues where it was.");
    }

    fn update_frame_info(&self) {
        frame::set(FrameInfo {
            mode: self.mode,
            dpi: self.m.dpi,
            top_visible: self.mode == Mode::Normal && (self.ix.bars_visible || !self.has_media()),
            top_h: self.px(views::TOP_H) as i32,
            button_w: self.px(46.0) as i32,
        });
    }

    fn compute_title(&mut self) {
        let base = if let Some(v) = &self.photo {
            // The photo view: the file name (plans/05-photos.md §3.5).
            v.path().rsplit(['\\', '/']).next().unwrap_or("").to_string()
        } else if self.state.path.is_empty() {
            String::new()
        } else {
            self.state.display_title()
        };
        if base == self.title && !self.title.is_empty() {
            return;
        }
        self.title = base.clone();
        let suffix = match &self.paths.dev {
            Some(n) => format!("MediaForm ({n})"),
            None => "MediaForm".to_string(),
        };
        let window_title = if base.is_empty() {
            suffix
        } else {
            format!("{base} - {suffix}")
        };
        let wide = mf_win::to_wide(window_title);
        let hwnd = self.hwnd;
        win::defer(move || {
            // SAFETY: setting our own window's text.
            let _ = unsafe { SetWindowTextW(hwnd, PCWSTR(wide.as_ptr())) };
        });
    }

    // ───────────────────────── layout and drawing ─────────────────────────

    /// The audio view's block follows the window and whether there is a cover.
    fn place_art(&mut self) {
        let art = {
            let c = ctx!(self);
            views::art_layout(&c).rect
        };
        let (w, h) = (
            (art.right - art.left).max(1.0) as u32,
            (art.bottom - art.top).max(1.0) as u32,
        );
        // Made when the audio view shows (`flush`); nothing while hidden (B11).
        self.layers.art.set_size_lazy(w, h);
        self.layers.art.set_offset(art.left, art.top);
    }

    fn relayout(&mut self) {
        // Only while they show: one of them asks the registry.
        let settings = self
            .ix
            .sheet
            .as_ref()
            .is_some_and(|s| s.kind == SheetKind::Settings);
        self.settings_rows = if settings {
            self.build_settings_rows()
        } else {
            Vec::new()
        };
        self.refresh_banner();
        self.place_art();
        if let Some(mut f) = self.ix.flyout.take() {
            let c = ctx!(self);
            f.rect = views::place_flyout(&c, f.anchor, f.rows.len(), !f.title.is_empty());
            f.scroll = views::flyout_shown(&c, &f).start;
            self.ix.flyout = Some(f);
        }
        if let Some(s) = self.ix.sheet.take() {
            let c = ctx!(self);
            let r = views::sheet_rect(&c);
            self.ix.sheet = Some(Sheet { rect: r, ..s });
        }
        // The sheet's scroll is clamped before the controls are laid out: rows laid out at a scroll past the end
        // put their hover and click areas off the rows as drawn (the jank at the ends of Settings).
        let max_scroll = self.ix.sheet.as_ref().map(|s| {
            let c = ctx!(self);
            views::sheet_max_scroll(&c, s)
        });
        if let (Some(s), Some(max)) = (self.ix.sheet.as_mut(), max_scroll) {
            s.scroll = s.scroll.clamp(0.0, max);
        }
        let c = ctx!(self);
        self.controls = views::layout(&c);
        // The last file was taken out of the queue: the one before it is the last now, and has the focus.
        let queue = self.ix.sheet.as_ref().is_some_and(|s| s.kind == SheetKind::Queue);
        if let (true, Some(Id::SheetRow(i)), Some(last)) =
            (queue, self.ix.focus, self.state.queue.len().checked_sub(1))
        {
            self.ix.focus = Some(Id::SheetRow(i.min(last as u32)));
        }
        // The focus goes with its control: a row of a closed menu is not the same row of the next one. A row that is only
        // scrolled out of view keeps it.
        if let Some(f) = self.ix.focus {
            if !self.controls.iter().any(|c| c.id == f) && !self.focus_order().contains(&f) {
                self.ix.focus = None;
            }
        }
        self.update_frame_info();
        self.sync_video_hidden();
        self.dirty_all = true;
    }

    fn place_layers(&mut self) {
        let (w, h) = (self.size.0.max(1), self.size.1.max(1));
        let _ = self.layers.bg.set_size(&self.gfx, 8, 8);
        let _ = self.layers.drop.set_size(&self.gfx, 8, 8);
        let _ = self.layers.end_dim.set_size(&self.gfx, 8, 8);
        // SAFETY: composition calls on the UI thread.
        unsafe {
            let m = windows::Foundation::Numerics::Matrix3x2::scale(w as f32 / 8.0, h as f32 / 8.0);
            let nearest =
                windows::Win32::Graphics::DirectComposition::DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
            for v in [
                &self.layers.bg.visual,
                &self.layers.drop.visual,
                &self.layers.end_dim.visual,
            ] {
                let _ = v.SetTransform2(&m);
                let _ = v.SetBitmapInterpolationMode(nearest);
            }
        }
        // The audio view: a quarter-size blurred backdrop scaled up by the compositor, and the cover block. The large
        // layers that are often hidden (audio view, mini player, empty view) only record their size here; `flush`
        // makes their surfaces while they show and lets them go when they do not (budget B11, DEC-033).
        self.layers
            .art_bg
            .set_size_lazy(w.div_ceil(4).max(1), h.div_ceil(4).max(1));
        // SAFETY: composition call on the UI thread.
        unsafe {
            let _ = self
                .layers
                .art_bg
                .visual
                .SetTransform2(&windows::Foundation::Numerics::Matrix3x2::scale(4.0, 4.0));
        }
        self.place_art();
        let top_h = (self.px(views::TOP_SCRIM) as u32).min(h);
        let _ = self.layers.top.set_size(&self.gfx, w, top_h);
        self.layers.top.set_offset(0.0, 0.0);
        let bh = (self.px(views::BOTTOM_SCRIM) as u32).min(h);
        let _ = self.layers.bottom.set_size(&self.gfx, w, bh);
        self.layers.bottom.set_offset(0.0, (h - bh) as f32);
        let strip = {
            let c = ctx!(self);
            views::seek_strip(&c)
        };
        let _ = self
            .layers
            .seek
            .set_size(&self.gfx, w, (strip.bottom - strip.top) as u32);
        self.layers.seek.set_offset(0.0, strip.top);
        // The scrims: SCRIM_W wide, stretched to the window's width (they only change from top to bottom).
        let _ = self.layers.top_scrim.set_size(&self.gfx, SCRIM_W, top_h);
        let _ = self.layers.bottom_scrim.set_size(&self.gfx, SCRIM_W, bh);
        // SAFETY: composition calls on the UI thread.
        unsafe {
            let m = windows::Foundation::Numerics::Matrix3x2::scale(w as f32 / SCRIM_W as f32, 1.0);
            let _ = self.layers.top_scrim.visual.SetTransform2(&m);
            let _ = self.layers.bottom_scrim.visual.SetTransform2(&m);
        }
        self.layers.top_scrim.set_offset(0.0, 0.0);
        self.layers.bottom_scrim.set_offset(0.0, (h - bh) as f32);
        self.layers.mini.set_size_lazy(w, h);
        let cs = self.px(72.0) as u32;
        let _ = self.layers.center.set_size(&self.gfx, cs, cs);
        self.layers.center.set_offset(
            ((w.saturating_sub(cs)) / 2) as f32,
            ((h.saturating_sub(cs)) / 2) as f32,
        );
        self.video.resize(w, h);
        self.dirty_all = true;
    }

    /// Starts making the interface's renderer on a worker thread (DEC-017). Until it is attached the window
    /// shows its backdrop and, once it arrives, the video.
    fn ensure_renderer(&mut self) {
        if self.gfx.has_renderer() || self.renderer_requested {
            return;
        }
        // Development measurement only: leave the interface undrawn to see what its device costs.
        if self.paths.dev.is_some() && std::env::var("MEDIAFORM_DEV_NO_UI").as_deref() == Ok("1") {
            return;
        }
        self.renderer_requested = true;
        let slot = self.renderer_slot.clone();
        let hwnd = self.hwnd_slot.clone();
        let spawned = std::thread::Builder::new()
            .name("mf-ui-device".into())
            .spawn(move || {
                let parts = crate::gfx::create_renderer_parts().map_err(|e| e.to_string());
                // The accent colour comes before the first draw so that it never changes in view.
                let accent = crate::platform::accent_color();
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((parts, accent));
                let h = hwnd.load(Ordering::SeqCst);
                // SAFETY: posting to our own window.
                let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), msg::RENDERER, WPARAM(0), LPARAM(0)) };
            });
        if spawned.is_err() {
            mf_core::log::error("the interface's graphics thread could not start");
        }
    }

    fn renderer_ready(&mut self) {
        let Some((parts, accent)) = self
            .renderer_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        else {
            return;
        };
        match parts.and_then(|p| self.gfx.attach_renderer(p).map_err(|e| e.to_string())) {
            Ok(()) => {}
            Err(e) => {
                mf_core::log::error(&format!("the interface's graphics could not start: {e}"));
                return;
            }
        }
        dev::mark("renderer");
        if self.gfx.warp() {
            mf_core::log::info("interface: drawing with WARP");
        }
        if let Some(a) = accent {
            self.accent = a;
        }
        self.place_layers();
        self.dirty_all = true;
    }

    fn set_attached(&mut self, which: &IDCompositionVisual2, on: bool, z: u32) {
        let root = self.gfx.root.clone();
        let present = self.stack.is_attached(which);
        let leaving = self.leaving.iter().position(|(v, _)| v == which);
        if on {
            if !present || leaving.is_some() {
                if let Some(i) = leaving {
                    self.leaving.remove(i);
                }
                self.stack.set(&root, which, z, true);
                // Animated at the end of this flush, once its position is set.
                self.entering.push(which.clone());
            }
            return;
        }
        if !present {
            return;
        }
        match leaving {
            // Still fading out: detached when the timer says so.
            Some(i) if Instant::now() < self.leaving[i].1 => {}
            Some(i) => {
                self.leaving.remove(i);
                self.stack.set(&root, which, z, false);
                self.forget_offset_of(which);
            }
            None => match self.animate_out(which) {
                Some(ms) => {
                    self.leaving
                        .push((which.clone(), Instant::now() + Duration::from_millis(ms as u64)));
                    // SAFETY: a timer on our own window.
                    unsafe { SetTimer(Some(self.hwnd), msg::TIMER_LEAVE, ms + 15, None) };
                }
                None => self.stack.set(&root, which, z, false),
            },
        }
    }

    fn forget_offset_of(&mut self, v: &IDCompositionVisual2) {
        for l in [
            &mut self.layers.flyout,
            &mut self.layers.sheet,
            &mut self.layers.toast,
        ] {
            if &l.visual == v {
                l.forget_offset();
            }
        }
    }

    /// Entrances (plans/02-ui.md §3.4): flyouts fade in and rise 8, the sheet slides in from the right, toasts fade.
    fn animate_in(&mut self, v: &IDCompositionVisual2) {
        if !animations_enabled() {
            self.gfx.set_opacity(v, 1.0);
            return;
        }
        let rise = self.px(8.0);
        if v == &self.layers.flyout.visual {
            let (_, y) = self.layers.flyout.offset();
            self.gfx.fade(v, 0.0, 1.0, 120);
            self.gfx.slide(v, false, y + rise, y, 120);
        } else if v == &self.layers.sheet.visual {
            let (x, _) = self.layers.sheet.offset();
            self.gfx.fade(v, 0.0, 1.0, 200);
            self.gfx.slide(v, true, x + self.layers.sheet.w as f32, x, 200);
        } else if v == &self.layers.toast.visual {
            self.gfx.fade(v, 0.0, 1.0, 120);
        }
    }

    /// Exits: how long the visual stays attached while it leaves, or None to detach at once.
    fn animate_out(&mut self, v: &IDCompositionVisual2) -> Option<u32> {
        if !animations_enabled() {
            return None;
        }
        if v == &self.layers.flyout.visual {
            self.gfx.fade(v, 1.0, 0.0, 80);
            Some(80)
        } else if v == &self.layers.sheet.visual {
            let (x, _) = self.layers.sheet.offset();
            self.gfx.fade(v, 1.0, 0.0, 150);
            self.gfx.slide(v, true, x, x + self.layers.sheet.w as f32, 150);
            Some(150)
        } else if v == &self.layers.toast.visual {
            self.gfx.fade(v, 1.0, 0.0, 200);
            Some(200)
        } else {
            None
        }
    }

    /// Redraws what changed and commits once (timed for budget B10).
    fn flush(&mut self) {
        let t0 = Instant::now();
        self.flush_inner();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.flush_count += 1;
        if self.paths.dev.is_some() {
            self.flush_recent.push_back(ms);
            if self.flush_recent.len() > 64 {
                self.flush_recent.pop_front();
            }
        }
        // B10 is about the interface in use: start-up's first draws (surfaces made, fonts loaded) are B1 and B2's.
        if self.interactive() && ms > self.flush_worst_ms {
            self.flush_worst_ms = ms;
            self.flush_worst_at = self.started_at.elapsed().as_secs_f64();
        }
    }

    /// From 2 s after the first frame (or after start-up when nothing was opened): the interface in use (B10).
    fn interactive(&self) -> bool {
        self.interactive_from
            .map(|t| Instant::now() >= t)
            .unwrap_or(false)
    }

    fn flush_inner(&mut self) {
        let has_media = self.has_media();
        let picture = self.picture_shown();
        let mini = self.mode == Mode::Mini;
        let spinner_up = self
            .ix
            .spinner_since
            .map(|t| t.elapsed() >= Duration::from_millis(tokens::SPINNER_DELAY))
            .unwrap_or(false);
        let chrome_on = !mini && (self.ix.bars_visible || !has_media || self.chrome_fading());
        let photo = self.photo.is_some();
        if photo && self.photo_upload && self.gfx.has_renderer() {
            self.upload_photo();
        }
        let end = {
            let c = ctx!(self);
            views::end_card(&c)
        };
        let center_on = (self.ix.center.is_some() || spinner_up) && picture;
        let art_bg_on = has_media && !photo && self.cover.is_some();
        // Without a cover the mini player's note and its text give way to the controls.
        let mini_controls = mini && (self.mini_hover || self.focus_shown().is_some());
        let art_on = has_media
            && !photo
            && self.state.kind == MediaKind::Audio
            && (self.cover.is_some() || !(self.has_cover_track() || mini_controls));
        let attach = [
            (
                self.layers.bg.visual.clone(),
                has_media && (photo || self.state.kind != MediaKind::Audio),
                Z_BG,
            ),
            (
                self.layers.photo.visual.clone(),
                photo && self.layers.photo.has_surface(),
                Z_PHOTO,
            ),
            (
                self.layers.video.clone(),
                self.swapchain_attached && self.engine_picture(),
                Z_VIDEO,
            ),
            (self.layers.art_bg.visual.clone(), art_bg_on, Z_ART_BG),
            (self.layers.art.visual.clone(), art_on, Z_ART),
            (self.layers.end_dim.visual.clone(), end.is_some(), Z_END_DIM),
            (self.layers.end.visual.clone(), end.is_some(), Z_END),
            (self.layers.empty.visual.clone(), !has_media && !mini, Z_EMPTY),
            (self.layers.chrome.clone(), chrome_on, Z_CHROME),
            (self.layers.mini.visual.clone(), mini, Z_MINI),
            (self.layers.center.visual.clone(), center_on, Z_CENTER),
            (self.layers.toast.visual.clone(), self.ix.toast.is_some(), Z_TOAST),
            (self.layers.sheet.visual.clone(), self.ix.sheet.is_some(), Z_SHEET),
            (
                self.layers.flyout.visual.clone(),
                self.ix.flyout.is_some(),
                Z_FLYOUT,
            ),
            (
                self.layers.tooltip.visual.clone(),
                self.ix.tooltip.is_some(),
                Z_TOOLTIP,
            ),
            (
                self.layers.drop.visual.clone(),
                self.ix.drop_hover.is_some(),
                Z_DROP,
            ),
            (
                self.layers.drop_text.visual.clone(),
                self.ix.drop_hover.is_some(),
                Z_DROP_TEXT,
            ),
        ];
        for (v, on, z) in attach {
            self.set_attached(&v, on, z);
        }
        // The large, often hidden layers hold a surface only while they show (budget B11, DEC-033). They have no
        // exit animation, so they are detached at once and their surfaces can go with them.
        let empty_on = !has_media && !mini;
        if empty_on {
            // The empty view's surface covers its content column only.
            let (w, h) = (self.size.0.max(1), self.size.1.max(1));
            let ew = (self.px(views::empty_width(self.failed.is_some())) as u32).min(w);
            self.layers.empty.set_size_lazy(ew, h);
            self.layers.empty.set_offset(((w - ew) / 2) as f32, 0.0);
        }
        let gfx = &self.gfx;
        for (layer, on) in [
            (&mut self.layers.mini, mini),
            (&mut self.layers.empty, empty_on),
            (&mut self.layers.art_bg, art_bg_on),
            (&mut self.layers.art, art_on),
        ] {
            if on {
                let _ = layer.ensure(gfx);
            } else {
                layer.release();
            }
        }

        let all = std::mem::take(&mut self.dirty_all);
        // Whatever else a layout changes, these stay as they are.
        let look = (has_media, crate::gfx::contrast());
        let plain = self.plain_look.replace(look) != Some(look);
        if plain || self.layers.bg.dirty {
            let _ = self
                .layers
                .bg
                .draw(|p| p.fill(rect(0.0, 0.0, 8.0, 8.0), Color::black(1.0)));
        }
        if plain || self.layers.drop.dirty {
            let _ = self
                .layers
                .drop
                .draw(|p| p.fill(rect(0.0, 0.0, 8.0, 8.0), Color::black(0.55)));
        }
        if plain || self.layers.end_dim.dirty {
            // White under the card's text stays at or below #737373 (contrast 4.7:1).
            let _ = self
                .layers
                .end_dim
                .draw(|p| p.fill(rect(0.0, 0.0, 8.0, 8.0), Color::black(0.55)));
        }
        let c = ctx!(self);
        if let Some(e) = &end {
            let (ew, eh) = (
                (e.rect.right - e.rect.left).max(1.0) as u32,
                (e.rect.bottom - e.rect.top).max(1.0) as u32,
            );
            if (ew, eh) != (self.layers.end.w, self.layers.end.h) {
                let _ = self.layers.end.set_size(&self.gfx, ew, eh);
            }
            self.layers.end.set_offset(e.rect.left, e.rect.top);
            if all || self.layers.end.dirty {
                let (ox, oy) = (e.rect.left, e.rect.top);
                let _ = self.layers.end.draw(|p| {
                    // Drawn in window coordinates, like the empty view.
                    // SAFETY: transform changes inside BeginDraw/EndDraw.
                    unsafe {
                        let mut cur = windows::Foundation::Numerics::Matrix3x2::default();
                        p.dc.GetTransform(&mut cur);
                        let t = windows::Foundation::Numerics::Matrix3x2::translation(-ox, -oy);
                        p.dc.SetTransform(&(t * cur));
                    }
                    views::draw_end(p, &c, e);
                });
            }
        }
        if art_bg_on || art_on {
            let md = &self.state.metadata;
            let before = self.art_look.as_ref().filter(|_| self.cover_is_old());
            let look = ArtLook {
                cover: self.cover.as_ref().map(|_| self.cover_file),
                mini,
                dpi: self.m.dpi,
                contrast: crate::gfx::contrast(),
                size: self.size,
                // The names change with the cover.
                texts: before.map_or_else(
                    || [self.title.clone(), md.artist.clone(), md.album.clone()],
                    |b| b.texts.clone(),
                ),
            };
            let new = self.art_look.as_ref() != Some(&look);
            self.art_draws += u32::from(new);
            if art_bg_on && (new || self.layers.art_bg.dirty) {
                let (bw, bh) = (self.layers.art_bg.w as f32, self.layers.art_bg.h as f32);
                let _ = self
                    .layers
                    .art_bg
                    .draw(|p| views::draw_art_backdrop(p, &c, bw, bh));
            }
            if art_on && (new || self.layers.art.dirty) {
                let l = views::art_layout(&c);
                let _ = self.layers.art.draw(|p| views::draw_art(p, &c, &l));
            }
            self.art_look = Some(look);
        }
        // Also while the bars are hidden: they are ready when those come back.
        if plain || self.layers.top_scrim.dirty || self.layers.bottom_scrim.dirty {
            let (sw, th, bh) = (
                SCRIM_W as f32,
                self.layers.top_scrim.h as f32,
                self.layers.bottom_scrim.h as f32,
            );
            let _ = self
                .layers
                .top_scrim
                .draw(|p| views::draw_top_scrim(p, &c, sw, th));
            let _ = self
                .layers
                .bottom_scrim
                .draw(|p| views::draw_bottom_scrim(p, &c, sw, bh));
        }
        self.top_maybe |= all;
        if chrome_on && (self.top_maybe || self.layers.top.dirty) {
            self.top_maybe = false;
            let look = views::top_look(&c);
            if self.layers.top.dirty || look != self.top_look {
                self.top_look = look;
                let _ = self.layers.top.draw(|p| views::draw_top(p, &c));
            }
        }
        if chrome_on && (all || self.layers.bottom.dirty) {
            let oy = c.h - self.layers.bottom.h as f32;
            if !has_media {
                // Nothing to control: the bar of the film before goes.
                let _ = self.layers.bottom.draw(|_| {});
            } else if photo {
                let _ = self.layers.bottom.draw(|p| views::draw_photo_bar(p, &c, oy));
            } else {
                let _ = self.layers.bottom.draw(|p| views::draw_bottom(p, &c, oy));
            }
        }
        if chrome_on && (all || self.layers.seek.dirty) {
            let oy = views::seek_strip(&c).top;
            let shows = has_media && !photo;
            let _ = self.layers.seek.draw(|p| {
                if shows {
                    views::draw_seek_row(p, &c, oy);
                }
            });
        }
        if !has_media && !mini && (all || self.layers.empty.dirty) {
            let ox = self.layers.empty.offset().0;
            let _ = self.layers.empty.draw(|p| {
                // Draw in window coordinates: compose a translation by the layer's origin.
                // SAFETY: transform changes inside BeginDraw/EndDraw.
                unsafe {
                    let mut cur = windows::Foundation::Numerics::Matrix3x2::default();
                    p.dc.GetTransform(&mut cur);
                    let t = windows::Foundation::Numerics::Matrix3x2::translation(-ox, 0.0);
                    p.dc.SetTransform(&(t * cur));
                }
                views::draw_empty(p, &c);
            });
        }
        if mini && (all || self.layers.mini.dirty) {
            // The keyboard's focus shows the controls as the pointer does.
            let _ = self.layers.mini.draw(|p| views::draw_mini(p, &c, mini_controls));
        }
        // Drawn when it shows; until then it stays to be drawn.
        self.layers.center.dirty |= all;
        if center_on && self.layers.center.dirty {
            let size = self.layers.center.w as f32;
            let phase = self.spinner_phase;
            let _ = self
                .layers
                .center
                .draw(|p| views::draw_center(p, &c, size, phase));
        }
        if self.ix.toast.is_some() {
            let r = views::toast_rect(&c);
            let (tw, th) = (
                (r.right - r.left).max(1.0) as u32,
                (r.bottom - r.top).max(1.0) as u32,
            );
            if (tw, th) != (self.layers.toast.w, self.layers.toast.h) {
                let _ = self.layers.toast.set_size(&self.gfx, tw, th);
            }
            self.layers.toast.set_offset(r.left, r.top);
            if all || self.layers.toast.dirty {
                let _ = self.layers.toast.draw(|p| views::draw_toast(p, &c, r));
            }
        }
        if let Some(f) = &self.ix.flyout {
            let r = f.rect;
            let (fw, fh) = (
                (r.right - r.left).max(1.0) as u32,
                (r.bottom - r.top).max(1.0) as u32,
            );
            if (fw, fh) != (self.layers.flyout.w, self.layers.flyout.h) {
                let _ = self.layers.flyout.set_size(&self.gfx, fw, fh);
            }
            self.layers.flyout.set_offset(r.left, r.top);
            if all || self.layers.flyout.dirty {
                let _ = self.layers.flyout.draw(|p| views::draw_flyout(p, &c));
            }
        }
        if let Some(s) = &self.ix.sheet {
            let r = s.rect;
            let (sw, sh) = (
                (r.right - r.left).max(1.0) as u32,
                (r.bottom - r.top).max(1.0) as u32,
            );
            if (sw, sh) != (self.layers.sheet.w, self.layers.sheet.h) {
                let _ = self.layers.sheet.set_size(&self.gfx, sw, sh);
            }
            self.layers.sheet.set_offset(r.left, r.top);
            if all || self.layers.sheet.dirty {
                let _ = self.layers.sheet.draw(|p| views::draw_sheet(p, &c));
            }
        }
        if let Some((id, text, anchor)) = &self.ix.tooltip {
            let label_w = (self.gfx.measure(text, &self.fonts.caption) + self.px(16.0)).ceil();
            // Over the seek bar the newest thumbnail sits above the time (plans/02-ui.md §10).
            let thumb = self.thumb_img.as_ref().filter(|_| *id == Id::Seek);
            let (pw, ph) = thumb
                .map(|t| (t.w as f32, t.h as f32 + self.px(6.0)))
                .unwrap_or((0.0, 0.0));
            let tw = label_w.max(pw).min(c.w - self.px(8.0));
            let label_w = label_w.min(tw);
            let th = self.px(28.0) + ph;
            let x = ((anchor.left + anchor.right) / 2.0 - tw / 2.0)
                .round()
                .clamp(self.px(4.0), (c.w - tw - self.px(4.0)).max(0.0));
            let mut y = anchor.top - th - self.px(6.0);
            if y < self.px(4.0) {
                y = anchor.bottom + self.px(6.0);
            }
            if (tw as u32, th as u32) != (self.layers.tooltip.w, self.layers.tooltip.h) {
                let _ = self
                    .layers
                    .tooltip
                    .set_size(&self.gfx, tw.max(1.0) as u32, th as u32);
            }
            self.layers.tooltip.set_offset(x, y);
            if all || self.layers.tooltip.dirty {
                let text = text.clone();
                let _ = self.layers.tooltip.draw(|p| match thumb {
                    Some(t) => views::draw_seek_preview(p, &c, &text, label_w, tw, th, t),
                    None => views::draw_tooltip(p, &c, &text, tw, th),
                });
            }
        }
        if let Some(append) = self.ix.drop_hover {
            let tw = self.px(300.0);
            let th = self.px(56.0);
            let _ = self.layers.drop_text.set_size(&self.gfx, tw as u32, th as u32);
            self.layers
                .drop_text
                .set_offset(((c.w - tw) / 2.0).round(), ((c.h - th) / 2.0).round());
            let msg = if append {
                "Drop to add to the queue"
            } else {
                "Drop to play"
            };
            let font = &self.fonts.title;
            let accent = self.accent;
            let _ = self.layers.drop_text.draw(|p| {
                p.fill_round(rect(0.0, 0.0, tw, th), th / 2.0, tokens::SURFACE);
                p.stroke_round(rect(1.0, 1.0, tw - 2.0, th - 2.0), th / 2.0, accent, 2.0);
                p.text(
                    msg,
                    font,
                    rect(0.0, 0.0, tw, th),
                    tokens::TEXT,
                    windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER,
                );
            });
        }
        // Entrances start now that every layer has its position.
        for v in std::mem::take(&mut self.entering) {
            self.animate_in(&v);
        }
        self.gfx.commit();
    }

    /// The bars are fading out (kept in the tree until the fade ends).
    fn chrome_fading(&self) -> bool {
        self.ix.last_activity.elapsed()
            < Duration::from_millis(tokens::BARS_IDLE_HIDE + tokens::BARS_OUT as u64 + 50)
    }

    fn mark_bottom(&mut self) {
        self.layers.bottom.dirty = true;
        self.layers.seek.dirty = true;
        self.layers.mini.dirty = true;
    }

    /// What shows a control is drawn again: its hover, press or focus changed.
    fn mark_control(&mut self, id: Id) {
        let Some(layer) = self.controls.iter().find(|c| c.id == id).map(|c| c.layer) else {
            return;
        };
        let l = &mut self.layers;
        let layer = match layer {
            LayerId::Bottom if matches!(id, Id::Seek | Id::TimeRight) => &mut l.seek,
            LayerId::Bottom => &mut l.bottom,
            LayerId::Top => &mut l.top,
            LayerId::Empty => &mut l.empty,
            LayerId::Toast => &mut l.toast,
            LayerId::Flyout => &mut l.flyout,
            LayerId::Sheet => &mut l.sheet,
            LayerId::Mini => &mut l.mini,
            LayerId::End => &mut l.end,
        };
        layer.dirty = true;
    }

    /// The position moved on: the seek row, or the mini player's line, is drawn again once that can be seen. Whether it
    /// was.
    fn show_position(&mut self) -> bool {
        let mini = self.mode == Mode::Mini;
        if !mini && !self.ix.bars_visible {
            return false;
        }
        let look = views::position_look(&ctx!(self));
        if self.position_look == look {
            return false;
        }
        self.position_look = look;
        if mini {
            self.layers.mini.dirty = true;
        } else {
            self.layers.seek.dirty = true;
        }
        true
    }

    fn mark_ui(&mut self) {
        self.top_maybe = true;
        for l in [
            &mut self.layers.bottom,
            &mut self.layers.seek,
            &mut self.layers.end,
            &mut self.layers.empty,
            &mut self.layers.flyout,
            &mut self.layers.sheet,
            &mut self.layers.mini,
            &mut self.layers.toast,
        ] {
            l.dirty = true;
        }
    }

    // ───────────────────────── bars, timers, toasts ─────────────────────────

    fn bars_should_show(&self) -> bool {
        if !self.has_media() || self.mode == Mode::Mini {
            return true;
        }
        let st = &self.state;
        let stays = match &self.photo {
            // The engine's state behind a photo is what the last film or song left. A photo that cannot be shown says so.
            Some(v) => v.error(v.index).is_some(),
            None => {
                matches!(
                    st.phase,
                    Phase::Paused
                        | Phase::Loading
                        | Phase::Ended
                        | Phase::Failed
                        | Phase::Idle
                        | Phase::Starting
                ) || st.kind == MediaKind::Audio
                    || st.paused
            }
        };
        if stays
            || self.ix.flyout.is_some()
            || self.ix.sheet.is_some()
            || self.ix.drag.is_some()
            || self.focus_shown().is_some()
        {
            return true;
        }
        if self.ix.pointer_in_window && self.hit(self.ix.pointer.0, self.ix.pointer.1).is_some() {
            return true;
        }
        let limit = if self.ix.pointer_in_window {
            tokens::BARS_IDLE_HIDE
        } else {
            tokens::BARS_LEAVE_HIDE
        };
        self.ix.last_activity.elapsed() < Duration::from_millis(limit)
    }

    /// The pointer goes with the bars over a picture.
    fn pointer_hides(&self) -> bool {
        !self.ix.bars_visible && self.picture_shown() && self.mode != Mode::Mini
    }

    /// Shows or hides the pointer while it is over this window. Windows asks which pointer to show (`WM_SETCURSOR`) only
    /// when the mouse moves, so for bars that hide after a rest it is told.
    fn show_pointer(&mut self, on: bool) {
        if !self.ix.pointer_in_window || self.pointer_shown == on {
            return;
        }
        self.pointer_shown = on;
        // Off-screen test instances only think that the pointer is over them.
        if !self.offscreen {
            // SAFETY: the pointer over our own window; the arrow is the system's own.
            unsafe {
                let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
                SetCursor(on.then_some(arrow));
            }
        }
    }

    /// Subtitles move up while the transport bar covers the bottom of the picture (M3.4).
    fn lift_subtitles(&mut self) {
        let lift = self.ix.bars_visible && self.picture_shown() && self.mode != Mode::Mini;
        let pos = if lift {
            (100.0 - self.px(views::BOTTOM_H) / self.size.1.max(1) as f32 * 100.0)
                .clamp(50.0, 100.0)
                .round() as i64
        } else {
            100
        };
        if pos != self.sub_pos {
            if let Some(p) = self.player.as_mut() {
                p.set("sub-pos", Node::Double(pos as f64));
                self.sub_pos = pos;
            }
        }
    }

    fn update_bars(&mut self) {
        let show = self.bars_should_show();
        if show != self.ix.bars_visible {
            self.ix.bars_visible = show;
            // Bars that come back without recent input (playback ended by itself) appear at once: a fade started while
            // nothing else in the window moved stayed at its start, so they were not seen (DEC-063; seen off-screen).
            let unprompted =
                show && self.ix.last_activity.elapsed() >= Duration::from_millis(tokens::BARS_IDLE_HIDE);
            let reduced = !animations_enabled() || unprompted;
            let chrome = self.layers.chrome.clone();
            // The bars also move 8 on their axis (plans/02-ui.md §3.4).
            let d = self.px(8.0);
            let base = self.size.1.saturating_sub(self.layers.bottom.h) as f32;
            let strip = {
                let c = ctx!(self);
                views::seek_strip(&c).top
            };
            let ms = if reduced {
                0
            } else if show {
                tokens::BARS_IN
            } else {
                tokens::BARS_OUT
            };
            // Each bar and its scrim move together.
            for (layer, at, away) in [
                (&mut self.layers.top, 0.0, -d),
                (&mut self.layers.top_scrim, 0.0, -d),
                (&mut self.layers.bottom, base, base + d),
                (&mut self.layers.bottom_scrim, base, base + d),
                (&mut self.layers.seek, strip, strip + d),
            ] {
                let (from, to) = if show { (away, at) } else { (at, away) };
                self.gfx.slide(&layer.visual, false, from, to, ms);
                layer.forget_offset();
            }
            if show {
                self.gfx
                    .fade(&chrome, 0.0, 1.0, if reduced { 0 } else { tokens::BARS_IN });
                self.top_maybe = true;
                self.layers.bottom.dirty = true;
                self.layers.seek.dirty = true;
            } else {
                self.gfx
                    .fade(&chrome, 1.0, 0.0, if reduced { 0 } else { tokens::BARS_OUT });
                self.ix.tooltip = None;
            }
            self.update_frame_info();
            self.sync_position_timer();
        }
        self.lift_subtitles();
        self.show_pointer(!self.pointer_hides());
        let still = self.photo.is_none() && (self.state.paused || self.state.kind == MediaKind::Audio);
        let want_timer = self.has_media()
            && !still
            && self.mode != Mode::Mini
            && (self.ix.bars_visible || self.chrome_fading());
        if want_timer != self.hide_timer {
            self.hide_timer = want_timer;
            // SAFETY: timers on our own window.
            unsafe {
                if want_timer {
                    SetTimer(Some(self.hwnd), msg::TIMER_HIDE, 250, None);
                } else {
                    let _ = KillTimer(Some(self.hwnd), msg::TIMER_HIDE);
                }
            }
        }
    }

    /// The position is asked for every 100 ms while something shows it, and once a second while playback runs unseen
    /// (bars hidden over video, the window minimised): what reads it then (the resume policy when leaving a file,
    /// previous restarting a file past its first 3 s, the media overlay's timeline) was otherwise left with the
    /// position from when the bars hid.
    fn sync_position_timer(&mut self) {
        let playing = self.has_media()
            && !self.state.paused
            && matches!(self.state.phase, Phase::Playing | Phase::Loading);
        let shown = !self.minimized && (self.ix.bars_visible || self.mode == Mode::Mini);
        let every = match (playing, shown) {
            (false, _) => 0,
            (true, true) => 100,
            (true, false) => 1000,
        };
        if every != self.position_timer {
            self.position_timer = every;
            // SAFETY: timers on our own window (a new interval replaces the old).
            unsafe {
                if every > 0 {
                    SetTimer(Some(self.hwnd), msg::TIMER_POSITION, every, None);
                } else {
                    let _ = KillTimer(Some(self.hwnd), msg::TIMER_POSITION);
                }
            }
            // Also asked for at once: bars that come back show where playback is now, not where it was up to a second
            // ago until the timer's first tick (after their 120 ms fade), and a pause shows where it stopped.
            if let Some(p) = self.player.as_mut() {
                p.request_position();
            }
        }
    }

    fn toast(&mut self, text: impl Into<String>) {
        self.toast_with(text, None);
    }

    fn toast_with(&mut self, text: impl Into<String>, action: Option<(String, ToastAction)>) {
        let hold = if action.is_some() {
            5000
        } else {
            tokens::TOAST_HOLD
        };
        self.ix.toast = Some(Toast {
            text: text.into(),
            action,
            until: Instant::now() + Duration::from_millis(hold),
        });
        self.layers.toast.dirty = true;
        self.relayout();
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(Some(self.hwnd), msg::TIMER_TOAST, hold as u32, None) };
    }

    fn center_ack(&mut self, g: char) {
        if !self.picture_shown() {
            return;
        }
        self.ix.center = Some((g, Instant::now()));
        self.layers.center.dirty = true;
        let cv = self.layers.center.visual.clone();
        self.gfx
            .fade(&cv, 1.0, 0.0, if animations_enabled() { 350 } else { 0 });
        // Grows from 0.8 to 1.0 while it fades (plans/02-ui.md §3.4).
        let half = self.layers.center.w as f32 / 2.0;
        self.gfx.scale(
            &cv,
            half,
            half,
            0.8,
            1.0,
            if animations_enabled() { 350 } else { 0 },
        );
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(Some(self.hwnd), msg::TIMER_MISC, 360, None) };
    }

    fn set_spinner(&mut self, on: bool) {
        match (on, self.ix.spinner_since.is_some()) {
            (true, false) => {
                self.ix.spinner_since = Some(Instant::now());
                // SAFETY: a timer on our own window.
                unsafe { SetTimer(Some(self.hwnd), msg::TIMER_SPINNER, 80, None) };
            }
            (false, true) => {
                self.ix.spinner_since = None;
                self.layers.center.dirty = true;
                // SAFETY: as above.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_SPINNER) };
            }
            _ => {}
        }
    }

    // ───────────────────────── engine ─────────────────────────

    fn engine_ready(&mut self) {
        let ready = self.engine_slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        match ready {
            Some(Ok(EngineReady {
                mut player,
                loadfile_at,
                render_error,
                load_ms,
                start_ms,
                rejected,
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
                mf_core::log::info(&format!(
                    "engine ready: load {load_ms:.1} ms, start {start_ms:.1} ms"
                ));
                // One line: MediaForm's own engine lacks the features most of these switch off, on every start.
                if !rejected.is_empty() {
                    let all: Vec<String> = rejected
                        .iter()
                        .map(|(n, e)| format!("{n} ({})", e.code))
                        .collect();
                    mf_core::log::info(&format!("engine options not accepted: {}", all.join(", ")));
                }
                if let Some(e) = render_error {
                    mf_core::log::error(&e);
                    self.toast(e);
                }
                if loadfile_at.is_some() {
                    self.loadfile_at = loadfile_at;
                }
                if !self.pending_open.files.is_empty() {
                    let open = std::mem::take(&mut self.pending_open);
                    self.loadfile_at = Some(Instant::now());
                    self.lists += 1;
                    let id = play(&mut player, &open, OpenMode::Replace, &self.list_file(self.lists));
                    let plays = open.from_folder();
                    self.pending_replies
                        .extend(id.map(|id| (id, Reply::List(self.lists, plays))));
                }
                self.player = Some(player);
                self.drain_engine();
            }
            Some(Err(e)) => {
                mf_core::log::error(&e);
                self.failed = Some(e);
                self.ensure_renderer();
                self.relayout();
            }
            None => {}
        }
        self.flush();
    }

    /// Sound with a cover: takes the picture once, and the view is drawn without the engine (M5.3). Once the engine has it:
    /// before that it would refuse, or give the picture of the file before.
    fn ask_cover(&mut self) {
        if !self.picture_in || !self.state.has_cover() || self.cover_asked {
            return;
        }
        if let Some(p) = self.player.as_mut() {
            self.cover_asked = true;
            let id = p.command(&["screenshot-raw", "video", "bgra"]);
            self.pending_replies
                .push((id, Reply::Cover(self.state.file_serial)));
        }
    }

    /// Takes the engine's news in. Returns whether there may be something to draw.
    fn drain_engine(&mut self) -> bool {
        self.wake_posted.store(false, Ordering::SeqCst);
        let Some(player) = self.player.as_mut() else {
            return true;
        };
        let events = player.drain();
        if events.is_empty() {
            return true;
        }
        if events.len() >= mf_core::player::DRAIN_MAX && !self.wake_posted.swap(true, Ordering::SeqCst) {
            // More are waiting, and the engine's wake-up comes only with a new event: drain again after the messages
            // already queued (input, painting).
            // SAFETY: posting to our own window.
            let _ = unsafe { PostMessageW(Some(self.hwnd), msg::ENGINE_WAKE, WPARAM(0), LPARAM(0)) };
        }
        let before = (
            self.state.phase,
            self.state.paused,
            self.state.queue.len(),
            self.state.kind,
            self.state.albumart,
            self.state.path.clone(),
        );
        let mut effects = Vec::new();
        for ev in &events {
            effects.extend(reduce(&mut self.state, ev));
        }
        let mut relayout = false;
        let mut changed = false;
        let (mut heard_position, mut changed_position) = (false, false);
        // While something plays the engine answers ten times a second where it is, and nothing else happens.
        let only_position = effects
            .iter()
            .all(|e| matches!(e, Effect::PropertyReply { name, .. } if name == "time-pos"));
        let bars = self.ix.bars_visible;
        // The engine's log lines go to the file in one write, not one each.
        let mut log_lines = Vec::new();
        for fx in effects {
            match fx {
                Effect::FileStarted => {
                    self.left = false;
                    self.place_written = None;
                    self.subtitles_next.clear();
                    self.drop_thumbs();
                    if self.cover.is_some() {
                        // SAFETY: a one-shot timer on our own window. A file that takes long to open does not keep it.
                        unsafe { SetTimer(Some(self.hwnd), msg::TIMER_OLD_COVER, COVER_WAIT_MS, None) };
                    }
                    self.cover_until = Instant::now() + Duration::from_millis(COVER_WAIT_MS as u64);
                    // The next song's picture is often there before the news of the song. (Only a song before it gives no
                    // more pictures of its own by then.)
                    self.picture_in = self.cover.is_some() && self.video.pictures() > self.picture_base;
                    self.cover_asked = false;
                    self.cover_failed = false;
                    self.cover_unreadable = false;
                    self.video.expect_first_frame();
                    self.failed = None;
                    self.set_spinner(true);
                    relayout = true;
                }
                Effect::FileLoaded => {
                    let path = self.path_loaded();
                    // Continues where playback was (after an update, or a driver restart) only in that file: another
                    // that was already on its way loads as it is.
                    let continued = match self.pending_continue.take() {
                        Some(c) if mf_core::paths::same(&c.path, &path) => {
                            if let Some(p) = self.player.as_mut() {
                                p.seek_absolute(c.position, true);
                                if c.paused {
                                    p.set("pause", Node::Flag(true));
                                }
                            }
                            true
                        }
                        other => {
                            self.pending_continue = other;
                            false
                        }
                    };
                    // Media keys and the overlay, made on the first loaded file. Off-screen test instances
                    // leave the owner's overlay alone unless MEDIAFORM_DEV_SMTC=1 (the smtc-probe gate).
                    if self.smtc.is_none()
                        && (!self.offscreen || std::env::var("MEDIAFORM_DEV_SMTC").as_deref() == Ok("1"))
                    {
                        self.smtc = crate::smtc::Smtc::new(self.hwnd);
                    }
                    if self.user_opened.remove(&path.to_lowercase()) {
                        self.settings.add_recent(&path);
                        self.settings_dirty = true;
                        // Off-screen test instances leave the owner's recent files and jump list alone, as they leave
                        // the media overlay (every interface run opened its test files into them).
                        if !self.offscreen {
                            crate::platform::add_recent_doc(&path);
                        }
                    }
                    if let Some(p) = self.player.as_mut() {
                        let id = p.request("file-format");
                        self.pending_replies.push((id, Reply::FileFormat));
                        // A continued file was not resumed by the engine: no "Resumed from" notice.
                        if self.settings.resume && !continued {
                            let id = p.request_position();
                            self.pending_replies.push((id, Reply::ResumeCheck));
                        }
                    }
                    relayout = true;
                }
                Effect::PlaybackRestarted => {
                    if !self.left {
                        self.asked = None;
                    }
                    self.set_spinner(false);
                    if !self.picture_in {
                        // After a film, its picture can have come before this window knew of the new file, unreported.
                        // SAFETY: a one-shot timer on our own window.
                        unsafe { SetTimer(Some(self.hwnd), msg::TIMER_COVER, 80, None) };
                    }
                    // The position is polled only while playing; after a seek it is asked for once.
                    if let Some(p) = self.player.as_mut() {
                        p.request_position();
                    }
                    // The queue moved on by itself: a video names what plays now, since its bars are usually hidden
                    // (DEC-063). The audio view shows the title anyway; "Resumed from" and its button stay.
                    if std::mem::take(&mut self.state.auto_started)
                        && self.state.kind != MediaKind::Audio
                        && self.mode != Mode::Mini
                        && self.ix.toast.as_ref().is_none_or(|t| t.action.is_none())
                    {
                        self.toast(format!("Now playing: {}", self.state.display_title()));
                    }
                    changed = true;
                }
                Effect::Failed { code, entry_id } => {
                    let (message, path) = self.state.failure(code, entry_id, self.asked.as_deref());
                    if !self.left {
                        self.asked = None;
                    }
                    mf_core::log::warn(&message);
                    self.explain_failure(&message, &path);
                    self.set_spinner(false);
                    let more = self
                        .state
                        .queue_pos
                        .map(|p| p + 1 < self.state.queue.len())
                        .unwrap_or(false);
                    if more {
                        self.toast(message);
                    } else {
                        self.failed = Some(message);
                        self.failed_again = false;
                    }
                    relayout = true;
                }
                Effect::PlayedToEnd { entry_id } => {
                    // Seen to its end, it starts from its beginning the next time. By name, since the engine may be at
                    // the next file already, and before that one's own entry, which shares the notes on their folders.
                    let entry = self.state.queue.iter().find(|e| e.id == entry_id);
                    if let (Some(_), Some(e), Some(p)) =
                        (self.place_written.take(), entry, self.player.as_mut())
                    {
                        p.command(&["delete-watch-later-config", &e.path]);
                    }
                }
                Effect::QueueEnded => {
                    // The position is not polled while the bars are hidden: the seek bar shows the end.
                    if let Some(p) = self.player.as_mut() {
                        p.request_position();
                    }
                    changed = true;
                }
                // Said as an error on every start; MediaForm asks for no colour profiles, which is what it is about.
                Effect::LogLine { text, .. }
                    if text.ends_with("libplacebo compiled without LittleCMS 2 support!") => {}
                Effect::LogLine { level, text } => log_lines.push((level, text)),
                Effect::CommandFailed { reply, error } => {
                    mf_core::log::warn(&format!("command {reply} failed ({error})"));
                    let i = self.pending_replies.iter().position(|(id, _)| *id == reply);
                    let what = i.map(|i| self.pending_replies.remove(i).1);
                    if matches!(what, None | Some(Reply::List(..))) {
                        // If that was a move to another file, this one goes on.
                        self.left = false;
                    }
                    match what {
                        Some(Reply::Screenshot(_)) => self.toast("The screenshot could not be saved"),
                        Some(Reply::Copy(_)) => self.toast("The picture could not be copied"),
                        Some(Reply::List(n, _)) => {
                            // Nothing of it starts.
                            self.loadfile_at = None;
                            relayout = true;
                            self.list_read(n, false);
                        }
                        Some(Reply::Subtitles(file)) => self.next_subtitles(file),
                        Some(Reply::Cover(file)) if file == self.state.file_serial => {
                            self.cover_failed = true;
                            relayout = true;
                        }
                        _ => {}
                    }
                }
                Effect::PropertyReply { reply, name, value } => {
                    if let Some(i) = self.pending_replies.iter().position(|(id, _)| *id == reply) {
                        let (_, what) = self.pending_replies.remove(i);
                        match what {
                            Reply::FileFormat => {
                                if let (Some(fmt), Some(p)) = (value.as_str(), self.player.as_mut()) {
                                    p.apply_format_quirks(fmt);
                                }
                            }
                            Reply::ResumeCheck => {
                                let pos = value.as_f64().unwrap_or(0.0);
                                if pos > 1.0 {
                                    let t = mf_core::format::time(pos, false);
                                    self.toast_with(
                                        format!("Resumed from {t}"),
                                        Some(("Start over".into(), ToastAction::StartOver)),
                                    );
                                }
                            }
                            Reply::CoverWidth(file) => {
                                if file == self.state.file_serial && !self.picture_in {
                                    if value.as_i64().is_some() {
                                        self.picture_in = true;
                                    } else if Instant::now() < self.cover_until {
                                        // SAFETY: a one-shot timer on our own window.
                                        unsafe { SetTimer(Some(self.hwnd), msg::TIMER_COVER, 80, None) };
                                    } else {
                                        self.cover_unreadable = true;
                                        self.cover = None;
                                        relayout = true;
                                    }
                                }
                            }
                            // Answered as a command result, never as a property.
                            Reply::Cover(_)
                            | Reply::Screenshot(_)
                            | Reply::Copy(_)
                            | Reply::List(..)
                            | Reply::Subtitles(_) => {}
                            // The position the engine had when the video device was lost, and again once it was
                            // back: the latest one in the same file is where it opens again (the position held here
                            // is not kept up while the bars are hidden).
                            Reply::LossPosition | Reply::RecoverPosition => {
                                if let (Some((c, _)), Some(pos)) =
                                    (self.video_resume.as_mut(), value.as_f64())
                                {
                                    if c.path.eq_ignore_ascii_case(&self.state.path) {
                                        c.position = pos.max(0.0);
                                    }
                                }
                                if matches!(what, Reply::RecoverPosition) {
                                    self.resume_video();
                                }
                            }
                        }
                    }
                    if name == "time-pos" {
                        changed_position |= self.show_position();
                        heard_position = true;
                    }
                }
                Effect::CommandResult { reply, value } => {
                    let i = self.pending_replies.iter().position(|(id, _)| *id == reply);
                    match i.map(|i| self.pending_replies.remove(i).1) {
                        // Reduced beside the window: a cover can have 36 MB.
                        Some(Reply::Cover(file)) => self.ask(move || {
                            Some(Answer::Cover(file, raw_picture(&value).map(views::Cover::new)))
                        }),
                        Some(Reply::Screenshot(turn)) => {
                            // The engine saves the frame as it is stored.
                            if let (true, Some(file)) = (turn != 0, value.get_str("filename")) {
                                let file = file.to_string();
                                self.ask(move || {
                                    if let Err(e) = crate::photos::turn_file(&file, turn) {
                                        mf_core::log::warn(&format!("a screenshot could not be turned: {e}"));
                                    }
                                    None
                                });
                            }
                            self.toast("Screenshot saved to Pictures\\MediaForm");
                        }
                        Some(Reply::Copy(turn)) => self.copy_picture(move || {
                            let (w, h, bgra) = raw_picture(&value)?;
                            Some(crate::photos::turned(bgra, w, h, turn))
                        }),
                        Some(Reply::List(n, plays)) => self.list_read(n, plays),
                        Some(Reply::Subtitles(file)) => self.next_subtitles(file),
                        _ => {}
                    }
                }
                Effect::Changed => changed = true,
                Effect::Shutdown => {}
            }
        }
        mf_core::log::write_lines(&log_lines);
        let after = (
            self.state.phase,
            self.state.paused,
            self.state.queue.len(),
            self.state.kind,
            self.state.albumart,
            self.state.path.clone(),
        );
        if before != after {
            relayout = true;
        }
        self.compute_title();
        if self.loadfile_at.is_some() && self.state.nothing_open(self.loadfile_after) {
            self.loadfile_at = None;
            relayout = true;
        }
        if self.state.seeking || self.state.buffering {
            self.set_spinner(true);
        } else if matches!(self.state.phase, Phase::Playing | Phase::Paused | Phase::Ended) {
            self.set_spinner(false);
        }
        // The last item failed and the engine went idle: the error view, not only a toast.
        if self.state.phase == Phase::Failed && self.state.idle && self.failed.is_none() {
            if let Some((code, entry_id)) = self.state.error {
                let (m, path) = self.state.failure(code, entry_id, self.asked.as_deref());
                self.explain_failure(&m, &path);
                self.failed = Some(m);
                self.failed_again = false;
                relayout = true;
            }
        }
        // The interface's device is made as soon as a file has loaded, while its first frame is being prepared: that
        // costs the frame nothing and brings the controls about 40 ms sooner than waiting for it (DEC-068). Failures
        // and messages need it before that.
        if !self.gfx.has_renderer()
            && (self.failed.is_some()
                || self.ix.toast.is_some()
                || matches!(self.state.phase, Phase::Playing | Phase::Paused | Phase::Ended))
        {
            self.ensure_renderer();
        }
        self.ask_cover();
        // The song before had a cover, and this file has none (once its own tracks are known), or nothing plays any more.
        let st = &self.state;
        let told = st.started && st.tracks.iter().any(|t| t.selected);
        if self.cover_is_old() && (told && !st.has_cover() || matches!(st.phase, Phase::Idle | Phase::Failed))
        {
            self.cover = None;
            relayout = true;
        }
        if self.state.started {
            self.picture_base = self.video.pictures();
        }
        self.join_subtitles();
        let paused = self.state.paused && !before.1;
        if paused || heard_position {
            self.keep_place(paused);
        }
        if relayout {
            self.relayout();
        } else if changed {
            // The controls carry state of their own: the seek bar works only once the file is known to be seekable
            // and long, previous and next follow the queue and its chapters. They are laid out again with every
            // change, or a seek bar whose facts arrived after the last full layout stayed dead (an audio file's
            // always did) until something else happened to lay the bars out.
            let c = ctx!(self);
            self.controls = views::layout(&c);
            self.mark_ui();
        }
        if self.mini_misfits() {
            // The engine tells the width and the height one after the other: a moment later both are there.
            // SAFETY: a one-shot timer on our own window.
            unsafe { SetTimer(Some(self.hwnd), msg::TIMER_FIT_MINI, 30, None) };
        }
        if let Some(s) = self.smtc.as_mut() {
            s.update(&self.state);
        }
        self.sync_shell();
        self.update_bars();
        self.sync_position_timer();
        !only_position || changed_position || relayout || self.ix.bars_visible != bars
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
                    // SAFETY: composition call on the UI thread.
                    unsafe {
                        let _ = self.layers.video.SetContent(&swapchain.0);
                    }
                    self.swapchain_attached = true;
                    mf_core::log::info(&format!(
                        "video: {adapter}, renderer {renderer}{}",
                        if warp { " (WARP)" } else { "" }
                    ));
                }
                // Not that of a file that has gone meanwhile.
                VideoEvent::Picture(file) if file != self.video.file() => {}
                VideoEvent::Picture(_) => {
                    self.picture_in = true;
                    self.cover_unreadable = false;
                    // Again, if it was asked for without this news: that may have been the picture before.
                    self.cover_asked = false;
                    self.ask_cover();
                }
                VideoEvent::FirstFrame { at } => {
                    if let Some(t) = self.handover_at.take() {
                        if self.paths.dev.is_some() {
                            dev::timing_line(
                                &self.paths.dev_timing_log(),
                                &[(
                                    "handover_first_frame_ms",
                                    format!("{:.1}", at.saturating_duration_since(t).as_secs_f64() * 1000.0),
                                )],
                            );
                        }
                    }
                    if !self.first_frame_logged {
                        self.first_frame_logged = true;
                        self.interactive_from = Some(at + Duration::from_secs(2));
                        // A moved portable copy registers itself again (plans/03 §4.2); never a development instance.
                        if self.paths.dev.is_none() {
                            std::thread::spawn(|| {
                                if let Some(m) = crate::platform::repair_if_moved() {
                                    mf_core::log::info(&m);
                                }
                            });
                        }
                        let (since, cpu, private_kb, ws_kb) = dev::process_now();
                        let at_ms = since - at.elapsed().as_secs_f64() * 1000.0;
                        // One start in twenty took a quarter to half a second more in the owner's log, which did not say
                        // where (DEC-069).
                        if at_ms > SLOW_START_MS {
                            mf_core::log::info(&format!(
                                "slow start: the first frame came after {at_ms:.0} ms [{}]",
                                dev::marks_text()
                            ));
                        }
                        if self.paths.dev.is_some() {
                            let after = self
                                .loadfile_at
                                .map(|t| (at - t).as_secs_f64() * 1000.0)
                                .unwrap_or(-1.0);
                            dev::timing_line(
                                &self.paths.dev_timing_log(),
                                &[
                                    ("window_ms", format!("{:.1}", self.window_ms)),
                                    ("first_frame_ms", format!("{at_ms:.1}")),
                                    ("after_loadfile_ms", format!("{after:.1}")),
                                    ("cpu_ms", format!("{cpu:.1}")),
                                    ("private_kb", private_kb.to_string()),
                                    ("working_set_kb", ws_kb.to_string()),
                                    ("marks", format!("[{}]", dev::marks_text())),
                                ],
                            );
                        }
                        // The interface's renderer and other work kept off the start-up path run once the
                        // picture is committed (this message's flush), from the posted message.
                        // SAFETY: a posted message to our own window.
                        let _ =
                            unsafe { PostMessageW(Some(self.hwnd), msg::TASK_DONE, WPARAM(1), LPARAM(0)) };
                    }
                }
                VideoEvent::DeviceLost => {
                    // The engine stops the video of the file that plays when its context goes (and with it a file
                    // that has no sound). Where it was is kept, to open it there again once the device is back
                    // (plans/01-engine.md §5.3). A loss while one is being kept keeps the first.
                    self.ensure_renderer();
                    mf_core::log::warn("video: the graphics device was lost");
                    if self.video_resume.is_none()
                        && self.has_media()
                        && self.state.kind != MediaKind::Audio
                        && !self.state.path.is_empty()
                    {
                        self.video_resume = Some((
                            crate::updates::Continue {
                                path: self.state.path.clone(),
                                position: self.state.position,
                                paused: self.state.paused,
                            },
                            self.state.queue_pos,
                        ));
                        if let Some(p) = self.player.as_mut() {
                            let id = p.request_position();
                            self.pending_replies.push((id, Reply::LossPosition));
                        }
                    }
                }
                VideoEvent::Recovered => {
                    // The file opens again once the engine has said where it is now (a file with sound kept
                    // playing meanwhile).
                    if self.video_resume.is_some() {
                        if let Some(p) = self.player.as_mut() {
                            let id = p.request_position();
                            self.pending_replies.push((id, Reply::RecoverPosition));
                        }
                    }
                }
                VideoEvent::Failed(e) => {
                    self.ensure_renderer();
                    mf_core::log::error(&e);
                    self.toast(e);
                }
            }
        }
    }

    // ───────────────────────── commands ─────────────────────────

    fn run(&mut self, cmd: Cmd) {
        self.ix.last_activity = Instant::now();
        // The photo view: previous and next move through the photos; what only media does is ignored there
        // (plans/05-photos.md §3.5), so the engine is never paused, muted or sped up behind a photo.
        if self.photo.is_some() {
            match cmd {
                Cmd::Next => return self.photo_key(1, false),
                Cmd::Prev => return self.photo_key(-1, false),
                Cmd::Flyout(FlyoutKind::More) => return self.open_flyout(FlyoutKind::Photo, None),
                Cmd::TogglePause
                | Cmd::SeekBy(_)
                | Cmd::SeekTo(..)
                | Cmd::SeekPercent(_)
                | Cmd::SeekEnd
                | Cmd::Volume(_)
                | Cmd::VolumeBy(_)
                | Cmd::ToggleMute
                | Cmd::Chapter(_)
                | Cmd::Frame(_)
                | Cmd::SpeedStep(_)
                | Cmd::SpeedReset
                | Cmd::ToggleMini
                | Cmd::Screenshot
                | Cmd::CycleSub
                | Cmd::CycleAudio
                | Cmd::ToggleSubs
                | Cmd::Flyout(_)
                | Cmd::Sheet(SheetKind::Queue) => return,
                _ => {}
            }
        }
        match cmd {
            Cmd::TogglePause => {
                if self.failed.is_some() && self.failed_again {
                    self.run(Cmd::Retry);
                } else if self.state.queue_finished() {
                    // The queue of several played to its end: it starts again from its first item (DEC-063).
                    self.leave_current();
                    if let Some(p) = self.player.as_mut() {
                        p.play_index(0);
                    }
                    self.center_ack(glyph::PLAY);
                } else if self.state.phase == Phase::Ended {
                    if let Some(p) = self.player.as_mut() {
                        p.seek_absolute(0.0, true);
                        p.set_pause(false);
                    }
                    self.center_ack(glyph::PLAY);
                } else if let Some(p) = self.player.as_mut() {
                    let pause = !self.state.paused;
                    p.set_pause(pause);
                    self.center_ack(if pause { glyph::PAUSE } else { glyph::PLAY });
                }
            }
            Cmd::SeekBy(d) => {
                if let Some(p) = self.player.as_mut() {
                    p.seek_relative(d);
                }
            }
            Cmd::SeekTo(t, exact) => {
                if let Some(p) = self.player.as_mut() {
                    p.seek_absolute(t, exact);
                }
            }
            Cmd::SeekPercent(pc) => {
                if let Some(p) = self.player.as_mut() {
                    p.seek_percent(pc);
                }
            }
            Cmd::SeekEnd => {
                let t = (self.state.duration - 5.0).max(0.0);
                // Nothing for a file whose length is not known: 5 s before it would be its start.
                if let Some(p) = self.player.as_mut().filter(|_| self.state.duration > 0.0) {
                    p.seek_absolute(t, true);
                }
            }
            Cmd::Volume(v) => {
                let v = v.clamp(0.0, 100.0);
                let unmute = self.state.muted && v > 0.0;
                if let Some(p) = self.player.as_mut() {
                    p.set_volume(v);
                    if unmute {
                        p.set_mute(false);
                    }
                }
                if unmute {
                    self.settings.muted = false;
                }
                self.state.volume = v;
                self.settings.volume = v;
                self.settings_dirty = true;
            }
            Cmd::VolumeBy(d) => {
                let v = (self.state.volume + d).clamp(0.0, 100.0);
                self.run(Cmd::Volume(v));
                if !self.ix.bars_visible {
                    self.toast(format!("Volume {}%", v.round()));
                }
            }
            Cmd::ToggleMute => {
                let m = !self.state.muted;
                if let Some(p) = self.player.as_mut() {
                    p.set_mute(m);
                }
                self.settings.muted = m;
                self.settings_dirty = true;
                if !self.ix.bars_visible {
                    self.toast(if m { "Muted" } else { "Sound on" });
                }
            }
            Cmd::Next | Cmd::Prev => {
                let next = cmd == Cmd::Next;
                let pos = self.state.queue_pos.unwrap_or(0);
                let n = self.state.queue.len();
                let at_end = if next { pos + 1 >= n } else { pos == 0 };
                if !next && self.state.position > 3.0 {
                    if let Some(p) = self.player.as_mut() {
                        p.seek_absolute(0.0, true);
                    }
                } else if at_end && self.state.loop_mode != LoopMode::All {
                    if !self.state.chapters.is_empty() {
                        self.run(Cmd::Chapter(if next { 1 } else { -1 }));
                    } else {
                        self.toast(if next { "End of queue" } else { "Start of queue" });
                    }
                } else {
                    self.leave_current();
                    if let Some(p) = self.player.as_mut() {
                        if next { p.next() } else { p.prev() }
                    }
                }
            }
            Cmd::Chapter(d) => {
                if let Some(p) = self.player.as_mut() {
                    p.command(&["add", "chapter", &d.to_string()]);
                }
            }
            Cmd::Frame(fwd) => {
                // Only once the file has started: a step while it is still starting can crash the engine (a
                // backward step with the graphics card decoding, DEC-024).
                let started = self.state.loaded
                    && !self.state.seeking
                    && matches!(self.state.phase, Phase::Playing | Phase::Paused | Phase::Ended);
                if let (true, Some(p)) = (started, self.player.as_mut()) {
                    p.frame_step(fwd);
                }
            }
            Cmd::SpeedStep(d) => {
                let cur = SPEEDS
                    .iter()
                    .position(|s| (s - self.state.speed).abs() < 0.01)
                    .unwrap_or(3) as i32;
                let i = (cur + d).clamp(0, SPEEDS.len() as i32 - 1) as usize;
                if let Some(p) = self.player.as_mut() {
                    p.set_speed(SPEEDS[i]);
                }
                // Taken at once, so that quick presses step from the requested value (the engine confirms).
                self.state.speed = SPEEDS[i];
                if !self.ix.bars_visible {
                    self.toast(format!("Speed {}", mf_core::format::speed(SPEEDS[i])));
                }
            }
            Cmd::SpeedReset => {
                if let Some(p) = self.player.as_mut() {
                    p.set_speed(1.0);
                }
                self.state.speed = 1.0;
                if !self.ix.bars_visible {
                    self.toast("Speed 1×");
                }
            }
            Cmd::ToggleFullscreen => self.set_mode(if self.mode == Mode::Fullscreen {
                Mode::Normal
            } else {
                Mode::Fullscreen
            }),
            Cmd::ToggleMini => self.set_mode(if self.mode == Mode::Mini {
                Mode::Normal
            } else {
                Mode::Mini
            }),
            Cmd::ToggleOnTop => {
                self.settings.always_on_top = !self.settings.always_on_top;
                self.settings_dirty = true;
                self.apply_topmost();
                self.toast(if self.settings.always_on_top {
                    "Always on top"
                } else {
                    "No longer on top"
                });
            }
            Cmd::Open { folder } => self.open_dialog(folder),
            Cmd::Screenshot => {
                if self.picture_shown() {
                    if let Some(p) = self.player.as_mut() {
                        let id = p.command(&["screenshot", "video"]);
                        self.pending_replies
                            .push((id, Reply::Screenshot(self.state.rotate)));
                    }
                }
            }
            Cmd::CopyPicture => {
                if let Some(path) = self.photo.as_ref().map(|v| v.path().to_string()) {
                    // The photo itself in all its pixels, not the picture made for this window.
                    self.ask(move || {
                        let p = crate::photos::decode_whole(&path);
                        Some(Answer::Copied(p.map(|p| crate::platform::dib(p.w, p.h, &p.bgra))))
                    });
                } else if self.picture_shown() || (self.has_media() && self.cover.is_some()) {
                    // A cover too: the engine still has it in its full size.
                    if let Some(p) = self.player.as_mut() {
                        let id = p.command(&["screenshot-raw", "video", "bgra"]);
                        self.pending_replies.push((id, Reply::Copy(self.state.rotate)));
                    }
                }
            }
            Cmd::Retry => {
                let entry = self.state.error.map(|(_, id)| id);
                let at = self.state.queue.iter().position(|e| Some(e.id) == entry);
                if let (Some(i), Some(p)) = (at, self.player.as_mut()) {
                    p.play_index(i);
                }
            }
            Cmd::CycleSub | Cmd::ToggleSubs if self.state.tracks_of("sub").next().is_none() => {
                if self.has_media() {
                    self.toast("No subtitles in this file");
                }
            }
            Cmd::CycleSub | Cmd::CycleAudio => self.cycle_track(cmd == Cmd::CycleSub),
            Cmd::ToggleSubs => {
                let next = if self.state.sid.is_some() {
                    None
                } else {
                    self.state.subtitles_on()
                };
                if let Some(p) = self.player.as_mut() {
                    p.set_track("sub", next);
                }
                self.toast(if next.is_some() {
                    "Subtitles on"
                } else {
                    "Subtitles off"
                });
            }
            Cmd::Flyout(kind) => self.open_flyout(kind, None),
            Cmd::Sheet(kind) => self.toggle_sheet(kind),
            Cmd::Close => {
                let hwnd = self.hwnd;
                win::defer(move || {
                    // SAFETY: a posted close to our own window.
                    let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                });
            }
            Cmd::Minimize => {
                let hwnd = self.hwnd;
                win::defer(move || {
                    // SAFETY: minimising our own window.
                    let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
                });
            }
            Cmd::MaximizeToggle if self.offscreen => {
                // Test instances never touch a real monitor: maximising is emulated on the off-screen one.
                let hwnd = self.hwnd;
                let to = if self.maximized {
                    self.offscreen_restore.take()
                } else {
                    let mut r = RECT::default();
                    // SAFETY: plain query.
                    let _ = unsafe { GetWindowRect(hwnd, &mut r) };
                    self.offscreen_restore = Some(r);
                    Some(win::monitor_rects(hwnd).1)
                };
                self.maximized = !self.maximized;
                if let Some(r) = to {
                    win::defer(move || {
                        // SAFETY: moving our own window without activating it.
                        let _ = unsafe {
                            SetWindowPos(
                                hwnd,
                                None,
                                r.left,
                                r.top,
                                r.right - r.left,
                                r.bottom - r.top,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                            )
                        };
                    });
                }
                self.update_frame_info();
                self.relayout();
            }
            Cmd::MaximizeToggle => {
                let hwnd = self.hwnd;
                let max = self.maximized;
                win::defer(move || {
                    // SAFETY: as above.
                    let _ = unsafe { ShowWindow(hwnd, if max { SW_RESTORE } else { SW_MAXIMIZE }) };
                });
            }
            Cmd::Escape => {
                if self.ix.flyout.is_some() {
                    self.close_flyout_or_page();
                } else if self.ix.sheet.is_some() {
                    self.ix.sheet = None;
                    self.relayout();
                } else if self.mode != Mode::Normal {
                    self.set_mode(Mode::Normal);
                }
            }
        }
        self.mark_ui();
        self.update_bars();
    }

    fn cycle_track(&mut self, subs: bool) {
        let kind = if subs { "sub" } else { "audio" };
        let tracks: Vec<_> = self.state.tracks_of(kind).cloned().collect();
        let cur = if subs { self.state.sid } else { self.state.aid };
        let idx = tracks.iter().position(|t| Some(t.id) == cur);
        let next = match idx {
            Some(i) if subs && i + 1 >= tracks.len() => None,
            Some(i) => tracks.get((i + 1) % tracks.len().max(1)).map(|t| t.id),
            None => tracks.first().map(|t| t.id),
        };
        if let Some(p) = self.player.as_mut() {
            p.set_track(kind, next);
        }
        let label = match next.and_then(|id| tracks.iter().find(|t| t.id == id)) {
            Some(t) => format!("{}: {}", if subs { "Subtitles" } else { "Audio" }, t.label()),
            None if subs => "Subtitles off".into(),
            None => "No audio tracks".into(),
        };
        self.toast(label);
    }

    fn toggle_sheet(&mut self, kind: SheetKind) {
        // There is no room for one in the mini player (plans/02-ui.md §9).
        if self.mode == Mode::Mini {
            return;
        }
        self.end_tooltip();
        if self.ix.sheet.as_ref().map(|s| s.kind) == Some(kind) {
            self.ix.sheet = None;
        } else {
            self.ix.flyout = None;
            let c = ctx!(self);
            let r = views::sheet_rect(&c);
            let mut sheet = Sheet {
                kind,
                scroll: 0.0,
                rect: r,
            };
            if kind == SheetKind::Queue {
                if let Some(pos) = self.state.queue_pos {
                    let row = self.px(44.0);
                    let visible = (r.bottom - r.top) - self.px(104.0);
                    sheet.scroll = (row * pos as f32 - visible / 2.0).max(0.0);
                }
            }
            self.ix.sheet = Some(sheet);
        }
        self.relayout();
    }

    /// The resume policy when a file is left: by next, previous, the queue, another open or photos (plans/01-engine.md
    /// §7.4). Once for each file: left again before the engine's news of the next one has come, it is no longer the file
    /// that the engine would write about.
    fn leave_current(&mut self) {
        self.asked = None;
        if std::mem::replace(&mut self.left, true) {
            return;
        }
        self.place(resume::on_leave(
            self.settings.resume,
            self.state.loaded && self.state.seekable,
            self.state.duration,
            self.state.position,
        ));
    }

    /// The same for a file that goes on playing, whenever its position is known anew or it was `paused`: a crash or a
    /// power cut then costs a minute at most (`resume::while_playing`).
    fn keep_place(&mut self, paused: bool) {
        if self.left {
            return;
        }
        self.place(resume::while_playing(
            self.settings.resume,
            self.state.loaded && self.state.seekable,
            self.state.duration,
            self.state.position,
            paused,
            self.place_written.map(|t| t.elapsed()),
        ));
    }

    /// Writes or deletes the entry of the file that plays; the engine does it beside its other work.
    fn place(&mut self, action: Leave) {
        let Some(p) = self.player.as_mut() else { return };
        match action {
            Leave::Write => {
                p.command(&["write-watch-later-config"]);
                self.place_written = Some(Instant::now());
            }
            Leave::Forget => {
                p.command(&["delete-watch-later-config"]);
                self.place_written = None;
            }
            Leave::Nothing => {}
        }
    }

    /// The same when the window closes or Windows shuts down, done before this returns (DEC-021). The engine itself is
    /// asked where it is: what this window last heard can be a second old, or be about the file before. It gives no
    /// position while a file is still loading, and that file's entry is then left as it is.
    fn keep_place_now(&self) {
        let Some(p) = self.player.as_ref() else { return };
        p.blocking_allowed("saving the position", |h| {
            let ask = |name| h.get_property(name).ok();
            let number = |name| ask(name).and_then(|v| v.as_f64());
            let position = number("time-pos");
            let seekable = ask("seekable").and_then(|v| v.as_bool()).unwrap_or(false);
            let command = match resume::on_leave(
                self.settings.resume,
                position.is_some() && seekable,
                number("duration").unwrap_or(0.0),
                position.unwrap_or(0.0),
            ) {
                Leave::Write => "write-watch-later-config",
                Leave::Forget => "delete-watch-later-config",
                Leave::Nothing => return,
            };
            if let Err(e) = h.command(&[command]) {
                mf_core::log::warn(&format!("the position could not be saved: {e}"));
            }
        });
    }

    fn apply_topmost(&self) {
        let hwnd = self.hwnd;
        let on = self.settings.always_on_top || self.mode == Mode::Mini;
        win::defer(move || {
            // SAFETY: z-order change of our own window.
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
        });
    }

    fn set_mode(&mut self, to: Mode) {
        if to == self.mode {
            return;
        }
        let hwnd = self.hwnd;
        if self.mode == Mode::Mini {
            self.keep_mini_place();
        }
        let from = std::mem::replace(&mut self.mode, to);
        if from == Mode::Normal {
            self.saved = Some(win::NormalWindow::of(hwnd));
        }
        self.update_frame_info();
        let corners = if to == Mode::Mini {
            DWMWCP_ROUND
        } else {
            DWMWCP_DEFAULT
        };
        win::defer(move || {
            // SAFETY: an attribute of our own window (ignored on systems without it).
            let _ = unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &corners as *const _ as *const std::ffi::c_void,
                    4,
                )
            };
        });
        if to == Mode::Normal {
            if let Some(normal) = self.saved.take() {
                win::defer(move || normal.restore(hwnd));
            }
            self.apply_topmost();
        } else {
            let (style, r) = if to == Mode::Fullscreen {
                (WS_POPUP | WS_VISIBLE, win::monitor_rects(hwnd).0)
            } else {
                self.mini_shape = self.picture_shape().unwrap_or(MINI_SHAPE);
                let last = self.settings.mini_placement.map(|p| RECT {
                    left: p.left,
                    top: p.top,
                    right: p.right,
                    bottom: p.bottom,
                });
                (WS_POPUP | WS_VISIBLE | WS_THICKFRAME, self.mini_rect(last))
            };
            let after = if to == Mode::Mini || self.settings.always_on_top {
                HWND_TOPMOST
            } else if from == Mode::Mini {
                // Only this ends the mini player's place above every window (`HWND_TOP` leaves it there).
                HWND_NOTOPMOST
            } else {
                HWND_TOP
            };
            win::defer(move || win::enter(hwnd, style.0, after, r));
        }
        self.mini_hover = false;
        self.ix.flyout = None;
        self.ix.sheet = None;
        self.ix.tooltip = None;
        self.relayout();
    }

    /// The mini player's own place, for the next time it opens.
    fn keep_mini_place(&mut self) {
        let r = self.window_rect();
        self.settings.mini_placement = Some(Placement {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
            maximized: false,
        });
        self.settings_dirty = true;
    }

    /// The window's rectangle on the screen; while it is minimised, the one it comes back to.
    fn window_rect(&self) -> RECT {
        if self.minimized {
            return win::placement(self.hwnd).rcNormalPosition;
        }
        let mut r = RECT::default();
        // SAFETY: reading our own window's rectangle.
        let _ = unsafe { GetWindowRect(self.hwnd, &mut r) };
        r
    }

    /// The mini player's rectangle for `mini_shape` (`win::mini_rect`): from its place `at`, if that is still on a
    /// monitor, else in the corner of the monitor this window is on.
    fn mini_rect(&self, at: Option<RECT>) -> RECT {
        let there = at.and_then(|r| win::work_area_of(&r).map(|m| (r, m)));
        let (at, work, dpi) = match there {
            Some((r, (work, dpi))) => (Some(r), work, win::dev_dpi().unwrap_or(dpi)),
            None => (None, win::monitor_rects(self.hwnd).1, self.m.dpi),
        };
        let m = Metrics::new(dpi);
        let limits = win::MiniLimits {
            width: m.px(384.0) as i32,
            margin: m.px(16.0) as i32,
            min: (m.px(MINI_MIN.0) as i32, m.px(MINI_MIN.1) as i32),
        };
        win::mini_rect(at, work, self.mini_shape, limits)
    }

    /// The shape (height over width) the mini player should have: the picture's, 16:9 for sound, whose cover is shown
    /// inside. None until a file has started: what is known of the picture till then is still about the file before.
    fn picture_shape(&self) -> Option<f32> {
        let st = &self.state;
        if !st.loaded {
            None
        } else if st.kind == MediaKind::Audio {
            Some(MINI_SHAPE)
        } else if !st.started {
            None
        } else {
            let (w, h) = st.picture_size();
            (w > 0 && h > 0).then(|| h as f32 / w as f32)
        }
    }

    /// The picture has another shape than the mini player.
    fn mini_misfits(&self) -> bool {
        self.mode == Mode::Mini
            && !self.minimized
            && self
                .picture_shape()
                .is_some_and(|s| (s - self.mini_shape).abs() > 0.001)
    }

    /// Gives the mini player the shape of the picture that plays now. A window whose picture has the shape it had is
    /// never touched: the user may have placed and sized it.
    fn fit_mini(&mut self) {
        if !self.mini_misfits() {
            return;
        }
        self.mini_shape = self.picture_shape().unwrap_or(MINI_SHAPE);
        let r = self.mini_rect(Some(self.window_rect()));
        let hwnd = self.hwnd;
        win::defer(move || win::place(hwnd, r));
    }

    // ───────────────────────── flyouts and sheets ─────────────────────────

    fn open_flyout(&mut self, kind: FlyoutKind, at: Option<(f32, f32)>) {
        if self.ix.flyout.as_ref().map(|f| f.kind) == Some(kind) && at.is_none() {
            self.ix.flyout = None;
            self.relayout();
            return;
        }
        let anchor_id = match kind {
            FlyoutKind::Tracks => Some(Id::Tracks),
            FlyoutKind::Speed => Some(Id::Speed),
            FlyoutKind::More | FlyoutKind::Photo => Some(Id::More),
            _ => None,
        };
        let anchor = match (
            at,
            anchor_id.and_then(|id| self.controls.iter().find(|c| c.id == id)),
        ) {
            (Some((x, y)), _) => rect(x, y, 0.0, 0.0),
            (None, Some(c)) => c.rect,
            (None, None) => rect(self.size.0 as f32 / 2.0, self.size.1 as f32 / 2.0, 0.0, 0.0),
        };
        let page = if kind == FlyoutKind::Speed {
            Page::Speed
        } else {
            Page::Main
        };
        self.ix.flyout = None;
        self.show_page(kind, page, anchor);
    }

    fn set_flyout_page(&mut self, page: Page) {
        if let Some((kind, anchor)) = self.ix.flyout.as_ref().map(|f| (f.kind, f.anchor)) {
            self.show_page(kind, page, anchor);
        }
    }

    /// Shows a menu, or another page of the one that is open. A choice opens with what is in force in view, and going back
    /// with the row the page was opened from; the keyboard, if that opened the page, goes on there.
    fn show_page(&mut self, kind: FlyoutKind, page: Page, anchor: crate::gfx::Rect) {
        let by_key = self.focus_shown().is_some();
        let before = self.ix.flyout.take().map(|f| f.page);
        let rows = self.flyout_rows(kind, page);
        let title = match page {
            // The Speed button's own menu is this page alone.
            _ if before.is_none() => "",
            Page::Main => "",
            Page::Speed => "Speed",
            Page::Loop => "Loop",
            Page::Tracks => "Subtitles and audio",
        };
        let choice = page != Page::Main || kind == FlyoutKind::Tracks;
        let start = rows
            .iter()
            .position(|r| before.is_some_and(|b| r.action == Action::Page(b)))
            .or_else(|| rows.iter().rposition(|r| choice && r.checked));
        let c = ctx!(self);
        let mut f = Flyout {
            kind,
            page,
            anchor,
            rect: views::place_flyout(&c, anchor, rows.len(), !title.is_empty()),
            rows,
            scroll: 0,
            wheel: 0.0,
            title: title.into(),
        };
        if let Some(i) = start {
            f.scroll = i.saturating_sub(views::flyout_shown(&c, &f).len() / 2);
        }
        if before.is_some() {
            if by_key {
                let first = f.rows.iter().position(|r| r.enabled);
                self.ix.focus = start.or(first).map(|i| Id::FlyRow(i as u32));
            }
            // Another page shows at once, also while the menu is still fading in.
            self.gfx.set_opacity(&self.layers.flyout.visual, 1.0);
            self.layers.flyout.forget_offset();
        }
        self.ix.flyout = Some(f);
        self.end_tooltip();
        self.relayout();
    }

    fn close_flyout_or_page(&mut self) {
        let back = self
            .ix
            .flyout
            .as_ref()
            .map(|f| !f.title.is_empty())
            .unwrap_or(false);
        if back {
            self.set_flyout_page(Page::Main);
        } else {
            self.ix.flyout = None;
            self.relayout();
        }
    }

    fn flyout_rows(&self, kind: FlyoutKind, page: Page) -> Vec<Row> {
        let st = &self.state;
        let full_screen = Row::item(
            if self.mode == Mode::Fullscreen {
                "Exit full screen"
            } else {
                "Full screen"
            },
            Action::Fullscreen,
        )
        .detail("F");
        match (kind, page) {
            (_, Page::Speed) => SPEEDS
                .iter()
                .map(|s| {
                    let label = if *s == 1.0 {
                        "Normal".to_string()
                    } else {
                        mf_core::format::speed(*s)
                    };
                    Row::item(label, Action::Speed(*s)).checked((st.speed - s).abs() < 0.01)
                })
                .collect(),
            (_, Page::Loop) => vec![
                Row::item("Off", Action::Loop(LoopMode::Off)).checked(st.loop_mode == LoopMode::Off),
                Row::item("This item", Action::Loop(LoopMode::One)).checked(st.loop_mode == LoopMode::One),
                Row::item("Whole queue", Action::Loop(LoopMode::All)).checked(st.loop_mode == LoopMode::All),
            ],
            (FlyoutKind::Tracks, _) | (_, Page::Tracks) => {
                let mut rows = vec![Row::header("Audio")];
                let audio: Vec<_> = st.tracks_of("audio").collect();
                if audio.is_empty() {
                    rows.push(Row::item("No audio", Action::None).enabled(false));
                }
                for t in &audio {
                    rows.push(Row::item(t.label(), Action::SetAudio(t.id)).checked(st.aid == Some(t.id)));
                }
                rows.push(Row::header("Subtitles"));
                rows.push(Row::item("Off", Action::SetSub(None)).checked(st.sid.is_none()));
                for t in st.tracks_of("sub") {
                    rows.push(Row::item(t.label(), Action::SetSub(Some(t.id))).checked(st.sid == Some(t.id)));
                }
                rows.push(Row::item("Add subtitle file…", Action::AddSubtitle));
                rows
            }
            (FlyoutKind::More, _) => {
                let mut rows = vec![
                    Row::item("Open file…", Action::OpenFile).detail("Ctrl+O"),
                    Row::item("Open folder…", Action::OpenFolder),
                    Row::item("Loop", Action::Page(Page::Loop))
                        .chevron()
                        .detail(match st.loop_mode {
                            LoopMode::Off => "Off",
                            LoopMode::One => "This item",
                            LoopMode::All => "Queue",
                        }),
                    Row::item("Shuffle", Action::Shuffle).checked(st.shuffle),
                    Row::item("Always on top", Action::OnTop)
                        .checked(self.settings.always_on_top)
                        .detail("Ctrl+T"),
                    Row::item("Take screenshot", Action::Screenshot)
                        .detail("Ctrl+S")
                        .enabled(self.picture_shown()),
                    Row::item("Copy picture", Action::CopyPicture)
                        .detail("Ctrl+C")
                        .enabled(self.picture_shown() || self.cover.is_some()),
                    Row::item("Show in folder", Action::ShowInFolder)
                        .enabled(!st.path.is_empty() && !st.path.contains("://")),
                    Row::item("Settings", Action::Settings).detail("Ctrl+,"),
                ];
                // What the narrow transport bar left out is offered here (plans/02-ui.md §6.2).
                let shown = |id: Id| self.controls.iter().any(|c| c.id == id);
                if !shown(Id::Speed) {
                    rows.insert(
                        2,
                        Row::item("Speed", Action::Page(Page::Speed))
                            .chevron()
                            .detail(mf_core::format::speed(st.speed)),
                    );
                }
                if !shown(Id::Mini) {
                    rows.insert(2, Row::item("Mini player", Action::Mini).detail("Ctrl+M"));
                }
                if !shown(Id::Queue) {
                    rows.insert(2, Row::item("Queue", Action::Queue).detail("Q"));
                }
                rows
            }
            (FlyoutKind::Context, _) => vec![
                Row::item(if st.paused { "Play" } else { "Pause" }, Action::PlayPause).detail("Space"),
                Row::item("Subtitles and audio", Action::Page(Page::Tracks)).chevron(),
                Row::item("Speed", Action::Page(Page::Speed))
                    .chevron()
                    .detail(mf_core::format::speed(st.speed)),
                Row::item("Loop", Action::Page(Page::Loop)).chevron(),
                full_screen,
                Row::item("Mini player", Action::Mini).detail("Ctrl+M"),
                Row::item("Always on top", Action::OnTop).checked(self.settings.always_on_top),
                Row::item("Open file…", Action::OpenFile).detail("Ctrl+O"),
                Row::item("Settings", Action::Settings),
            ],
            (FlyoutKind::Mini, _) => vec![
                Row::item(if st.paused { "Play" } else { "Pause" }, Action::PlayPause),
                Row::item("Next", Action::Next),
                Row::item("Previous", Action::Prev),
                Row::item("Back to full window", Action::BackToWindow),
                Row::item("Close", Action::Close),
            ],
            (FlyoutKind::Photo, _) => {
                let (shown, zoomed, slideshow) = self.photo.as_ref().map_or((false, false, false), |v| {
                    (v.error(v.index).is_none(), v.zoom.is_some(), v.slideshow)
                });
                vec![
                    Row::item("Copy picture", Action::CopyPicture)
                        .detail("Ctrl+C")
                        .enabled(shown),
                    Row::item("Show in folder", Action::ShowInFolder),
                    Row::item("Turn right", Action::Turn(1))
                        .detail("R")
                        .enabled(shown),
                    Row::item("Turn left", Action::Turn(-1))
                        .detail("Shift+R")
                        .enabled(shown),
                    if zoomed {
                        Row::item("Fit to window", Action::Zoom(None)).detail("0")
                    } else {
                        Row::item("Actual size", Action::Zoom(Some(1.0)))
                            .detail("1")
                            .enabled(shown)
                    },
                    Row::item(
                        if slideshow {
                            "Stop the slideshow"
                        } else {
                            "Slideshow"
                        },
                        Action::Slideshow,
                    )
                    .detail("S"),
                    full_screen,
                    Row::item("Always on top", Action::OnTop)
                        .checked(self.settings.always_on_top)
                        .detail("Ctrl+T"),
                    Row::item("Open file…", Action::OpenFile).detail("Ctrl+O"),
                    Row::item("Open folder…", Action::OpenFolder).detail("Ctrl+Shift+O"),
                    Row::item("Settings", Action::Settings).detail("Ctrl+,"),
                ]
            }
            (FlyoutKind::Speed, _) => Vec::new(),
        }
    }

    /// The menu of a right-click and of the menu key.
    fn context_menu(&self) -> FlyoutKind {
        if self.photo.is_some() {
            FlyoutKind::Photo
        } else if self.mode == Mode::Mini {
            FlyoutKind::Mini
        } else {
            FlyoutKind::Context
        }
    }

    fn flyout_action(&mut self, action: Action) {
        if !matches!(action, Action::Page(_) | Action::Back) {
            self.ix.flyout = None;
        }
        match action {
            Action::None => {}
            Action::Back => self.set_flyout_page(Page::Main),
            Action::Page(p) => self.set_flyout_page(p),
            Action::SetAudio(id) => {
                if let Some(p) = self.player.as_mut() {
                    p.set_track("audio", Some(id));
                }
            }
            Action::SetSub(id) => {
                if let Some(p) = self.player.as_mut() {
                    p.set_track("sub", id);
                }
            }
            Action::AddSubtitle => self.add_subtitle_dialog(),
            Action::Speed(s) => {
                if let Some(p) = self.player.as_mut() {
                    p.set_speed(s);
                }
            }
            Action::Loop(m) => {
                if let Some(p) = self.player.as_mut() {
                    p.set(
                        "loop-file",
                        Node::str(if m == LoopMode::One { "inf" } else { "no" }),
                    );
                    p.set(
                        "loop-playlist",
                        Node::str(if m == LoopMode::All { "inf" } else { "no" }),
                    );
                }
            }
            Action::Shuffle => {
                let on = !self.state.shuffle;
                if let Some(p) = self.player.as_mut() {
                    p.command(&[if on {
                        "playlist-shuffle"
                    } else {
                        "playlist-unshuffle"
                    }]);
                    p.set("shuffle", Node::Flag(on));
                }
            }
            Action::Queue => self.toggle_sheet(SheetKind::Queue),
            Action::OnTop => self.run(Cmd::ToggleOnTop),
            Action::Screenshot => self.run(Cmd::Screenshot),
            Action::CopyPicture => self.run(Cmd::CopyPicture),
            Action::ShowInFolder => {
                let photo = self.photo.as_ref().map(|v| v.path());
                crate::platform::show_in_folder(photo.unwrap_or(&self.state.path));
            }
            Action::Turn(by) => self.photo_rotate(by),
            Action::Zoom(z) => self.photo_zoom_to(z),
            Action::Slideshow => self.activate(Id::Slideshow),
            Action::OpenFile => self.run(Cmd::Open { folder: false }),
            Action::OpenFolder => self.run(Cmd::Open { folder: true }),
            Action::Settings => self.toggle_sheet(SheetKind::Settings),
            Action::Fullscreen => self.run(Cmd::ToggleFullscreen),
            Action::Mini => self.run(Cmd::ToggleMini),
            Action::PlayPause => self.run(Cmd::TogglePause),
            Action::Next => self.run(Cmd::Next),
            Action::Prev => self.run(Cmd::Prev),
            Action::BackToWindow => self.set_mode(Mode::Normal),
            Action::Close => self.run(Cmd::Close),
        }
        self.relayout();
    }

    fn build_settings_rows(&self) -> Vec<SettingRow> {
        let s = &self.settings;
        let mut rows = vec![
            SettingRow::Section("Playback"),
            SettingRow::Toggle {
                label: "Use the graphics card to decode video",
                key: SettingKey::Hwdec,
                on: s.hwdec,
            },
            SettingRow::Toggle {
                label: "Remember where I stopped",
                key: SettingKey::Resume,
                on: s.resume,
            },
            SettingRow::Toggle {
                label: "Queue the other files in the folder",
                key: SettingKey::QueueFolder,
                on: s.queue_folder,
            },
            SettingRow::Toggle {
                label: "Play the next file automatically",
                key: SettingKey::Autoplay,
                on: s.autoplay,
            },
            SettingRow::Toggle {
                label: "Open files in the window already open",
                key: SettingKey::SingleWindow,
                on: s.single_window,
            },
            SettingRow::Section("Photos"),
            SettingRow::Choice {
                label: "Slideshow: next photo every",
                value: format!("{} seconds", s.slideshow_seconds),
                key: SettingKey::SlideshowInterval,
            },
            SettingRow::Section("Subtitles"),
            SettingRow::Toggle {
                label: "Load subtitle files named like the video",
                key: SettingKey::SubAuto,
                on: s.sub_auto_load,
            },
            SettingRow::Toggle {
                label: "Show subtitles automatically",
                key: SettingKey::SubsAutomatic,
                on: s.subs_automatic,
            },
            SettingRow::Section("File types"),
            SettingRow::Text {
                text: crate::platform::registration_status(),
            },
            SettingRow::Button {
                label: "Register MediaForm for media files".into(),
                key: SettingKey::Register,
                primary: true,
            },
            SettingRow::Button {
                label: "Choose defaults in Windows Settings".into(),
                key: SettingKey::Defaults,
                primary: false,
            },
            SettingRow::Button {
                label: "Remove registration".into(),
                key: SettingKey::Unregister,
                primary: false,
            },
            SettingRow::Section("Updates"),
            SettingRow::Text {
                text: format!("MediaForm {}", env!("APP_VERSION")),
            },
        ];
        rows.extend(self.update_rows());
        rows.extend([
            SettingRow::Toggle {
                label: "Check for updates automatically",
                key: SettingKey::AutoCheck,
                on: s.check_updates,
            },
            SettingRow::Section("About"),
            SettingRow::Text {
                text: format!("Engine: {}", engine_version()),
            },
            SettingRow::Button {
                label: "Copy details".into(),
                key: SettingKey::CopyDetails,
                primary: false,
            },
            SettingRow::Button {
                label: "Open log folder".into(),
                key: SettingKey::OpenLogs,
                primary: false,
            },
        ]);
        if let Some(n) = &self.paths.dev {
            rows.push(SettingRow::Text {
                text: format!("Development instance “{n}”"),
            });
        }
        rows
    }

    /// The update rows of Settings (plans/03-platform-release.md §8).
    fn update_rows(&self) -> Vec<SettingRow> {
        let Some(u) = &self.updater else {
            return vec![SettingRow::Text {
                text: "Updates are not checked in a development instance.".into(),
            }];
        };
        let mut rows = Vec::new();
        if u.is_checking() {
            rows.push(SettingRow::Text {
                text: "Checking for updates…".into(),
            });
        } else if u.is_downloading() {
            rows.push(SettingRow::Text {
                text: format!("Downloading the update… {:.0}%", u.progress() * 100.0),
            });
        } else if let Some(r) = u.last() {
            if r.can_download {
                rows.push(SettingRow::Button {
                    label: format!(
                        "Download and install {}",
                        r.latest_version.map(|v| v.to_string()).unwrap_or_default()
                    ),
                    key: SettingKey::UpdateNow,
                    primary: true,
                });
            } else if r.can_install && !crate::updates::is_installed() {
                rows.push(SettingRow::Button {
                    label: "Install MediaForm".into(),
                    key: SettingKey::UpdateNow,
                    primary: true,
                });
            }
            rows.push(SettingRow::Text {
                text: r.message.clone(),
            });
        }
        if !u.is_checking() && !u.is_downloading() {
            rows.push(SettingRow::Button {
                label: "Check now".into(),
                key: SettingKey::CheckNow,
                primary: false,
            });
        }
        rows
    }

    /// The updater, made the first time it is needed. A development instance stands down unless
    /// `MEDIAFORM_DEV_UPDATE_URL` points it at the drill's host (`updates::service_for`).
    fn ensure_updater(&mut self) {
        if self.updater.is_some() {
            return;
        }
        self.updater = crate::updates::service_for(&self.paths).map(Arc::new);
    }

    /// Checks off the UI thread; the answer comes back as `TASK_DONE` 3.
    fn start_update_check(&mut self) {
        self.ensure_updater();
        let Some(u) = self.updater.clone() else { return };
        let h = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            u.check();
            // SAFETY: posting to our own window.
            let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), msg::TASK_DONE, WPARAM(3), LPARAM(0)) };
        });
        self.relayout();
    }

    /// The update banner's state (DEC-055): shown while the last check found an update this copy can install, unless
    /// "Later" hid that version until the next start; with the download's progress while it runs.
    fn refresh_banner(&mut self) {
        let fake = self.fake_update.clone().map(|version| views::Banner {
            version,
            progress: None,
            error: self.update_error.clone(),
            notes: false,
        });
        self.banner = match &self.updater {
            Some(u) => u.last().filter(|r| r.can_download).and_then(|r| {
                let version = r.latest_version.map(|v| v.to_string()).unwrap_or_default();
                let downloading = self.update_installing || u.is_downloading();
                (downloading || self.update_later.as_deref() != Some(version.as_str())).then(|| {
                    views::Banner {
                        version,
                        progress: downloading.then(|| u.progress()),
                        error: self.update_error.clone(),
                        notes: r.release_url.is_some(),
                    }
                })
            }),
            None => fake.filter(|b| self.update_later.as_deref() != Some(b.version.as_str())),
        };
    }

    /// The update could not be downloaded, checked or started: the banner says why and offers it again.
    fn update_failed(&mut self, e: String) {
        self.update_installing = false;
        if self.banner.is_none() {
            self.toast(e.clone());
        }
        self.update_error = Some(e);
    }

    /// Downloads and verifies the installer off the UI thread; `TASK_DONE` 4 then installs it (silently: the
    /// installer closes MediaForm, installs and starts it again where playback was, plans/03 §8). The banner shows
    /// the progress meanwhile.
    fn start_update_install(&mut self) {
        let Some(u) = self.updater.clone() else { return };
        if self.update_installing {
            return;
        }
        self.update_installing = true;
        self.update_error = None;
        let (h, slot) = (self.hwnd.0 as isize, self.update_result.clone());
        std::thread::spawn(move || {
            let r = u.download();
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            // SAFETY: posting to our own window.
            let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), msg::TASK_DONE, WPARAM(4), LPARAM(0)) };
        });
        // SAFETY: a repeating timer on our own window, stopped when the download ends.
        unsafe { SetTimer(Some(self.hwnd), msg::TIMER_DOWNLOAD, 250, None) };
        self.relayout();
    }

    fn setting_action(&mut self, key: SettingKey) {
        match key {
            SettingKey::CheckNow => self.start_update_check(),
            SettingKey::UpdateNow => self.start_update_install(),
            SettingKey::Hwdec => {
                self.settings.hwdec = !self.settings.hwdec;
                let on = self.settings.hwdec;
                if let Some(p) = self.player.as_mut() {
                    p.set_hwdec(on);
                }
            }
            SettingKey::Resume => {
                self.settings.resume = !self.settings.resume;
                let on = self.settings.resume;
                if let Some(p) = self.player.as_mut() {
                    p.set("resume-playback", Node::Flag(on));
                }
                self.place_written = None;
                if !on {
                    let _ = std::fs::remove_dir_all(self.paths.watch_later());
                    let _ = std::fs::create_dir_all(self.paths.watch_later());
                }
            }
            SettingKey::QueueFolder => {
                self.settings.queue_folder = !self.settings.queue_folder;
                let on = self.settings.queue_folder;
                if let Some(p) = self.player.as_mut() {
                    p.set_str("autocreate-playlist", if on { "same" } else { "no" });
                }
            }
            SettingKey::Autoplay => {
                self.settings.autoplay = !self.settings.autoplay;
                let on = self.settings.autoplay;
                if let Some(p) = self.player.as_mut() {
                    p.set_str("keep-open", mf_core::options::keep_open(on));
                }
            }
            SettingKey::SingleWindow => self.settings.single_window = !self.settings.single_window,
            SettingKey::SubAuto => {
                self.settings.sub_auto_load = !self.settings.sub_auto_load;
                let on = self.settings.sub_auto_load;
                if let Some(p) = self.player.as_mut() {
                    p.set_str("sub-auto", if on { "fuzzy" } else { "no" });
                }
            }
            SettingKey::SubsAutomatic => {
                self.settings.subs_automatic = !self.settings.subs_automatic;
                let on = self.settings.subs_automatic;
                if let Some(p) = self.player.as_mut() {
                    // Also for the file that plays; "auto" is the engine's own choice.
                    p.set_str("sid", if on { "auto" } else { "no" });
                }
            }
            SettingKey::AutoCheck => self.settings.check_updates = !self.settings.check_updates,
            SettingKey::Register => {
                let m = crate::platform::register();
                self.toast(m);
            }
            SettingKey::Unregister => {
                let m = crate::platform::unregister();
                self.toast(m);
            }
            SettingKey::Defaults => crate::platform::open_default_apps(),
            SettingKey::OpenLogs => crate::platform::open_folder(&self.paths.logs()),
            SettingKey::SlideshowInterval => {
                self.settings.slideshow_seconds = match self.settings.slideshow_seconds {
                    0..=2 => 4,
                    3..=4 => 8,
                    5..=8 => 15,
                    _ => 2,
                };
                self.settings_dirty = true;
                self.save_settings();
                // A running slideshow takes the new pace at once.
                if self.photo.as_ref().is_some_and(|v| v.slideshow) {
                    let ms = self.settings.slideshow_seconds * 1000;
                    // SAFETY: restarting our own timer.
                    unsafe { SetTimer(Some(self.hwnd), msg::TIMER_SLIDESHOW, ms, None) };
                }
            }
            SettingKey::CopyDetails => {
                let text = format!(
                    "MediaForm {}\r\nEngine: {}\r\nWindows build: {}\r\nVideo decoding: {}\r\n",
                    env!("APP_VERSION"),
                    engine_version(),
                    crate::platform::windows_build(),
                    if self.state.hwdec.is_empty() {
                        "-".to_string()
                    } else {
                        self.state.hwdec.clone()
                    }
                );
                crate::platform::copy_text(self.hwnd, &text);
                self.toast("Details copied");
            }
            _ => {}
        }
        self.settings_dirty = true;
        self.save_settings();
        self.relayout();
    }

    fn save_settings(&mut self) {
        if self.settings_dirty {
            match self
                .settings
                .save_changes(&self.settings_base, &self.paths.settings_file())
            {
                Ok(()) => self.settings_base = self.settings.clone(),
                Err(e) => mf_core::log::warn(&format!("settings could not be saved: {e}")),
            }
            self.settings_dirty = false;
        }
    }

    // ───────────────────────── opening files ─────────────────────────

    /// Opens files and folders. A folder opens as the videos and music of its whole tree, or as its photos when it holds
    /// nothing else (`filetypes::expand`), and a shortcut as what it points to; so a path that may be either is looked
    /// into first, off the UI thread (`Answer::Opened`). Adding to the queue meanwhile waits behind it, in order;
    /// anything that replaces it goes ahead, so a folder on a share that does not answer holds up nothing.
    fn open(&mut self, files: Vec<String>, mode: OpenMode) {
        self.open_as(files, mode, false);
    }

    fn open_as(&mut self, mut files: Vec<String>, mode: OpenMode, recent: bool) {
        if files.is_empty() {
            return;
        }
        for f in files.iter_mut() {
            *f = mf_core::paths::plain(f);
        }
        // Several become exactly that set, in natural order of path (plans/01-engine.md §7.1); what a folder among them
        // holds keeps its own order (a film before its extras).
        if files.len() > 1 {
            mf_core::natural::sort_unique(&mut files);
        }
        // Subtitles alone join the video that plays; they replace nothing.
        let subtitles = files.iter().all(|f| filetypes::is_subtitle(f));
        if mode == OpenMode::Replace && !subtitles {
            if let Some((_, OpenMode::Replace)) = self.open_asking.take() {
                self.set_spinner(false);
            }
            self.open_waiting.clear();
        }
        self.open_waiting.push_back(Waiting { files, mode, recent });
        self.next_open();
    }

    fn next_open(&mut self) {
        // The engine reads a long queue's list beside its other commands: an open sent meanwhile would get the list's
        // files added to it. It is a matter of milliseconds, and its answer comes back here.
        let reading = |r: &[(u64, Reply)]| r.iter().any(|(_, what)| matches!(what, Reply::List(..)));
        while self.open_asking.is_none() && !reading(&self.pending_replies) {
            let Some(Waiting { files, mode, recent }) = self.open_waiting.pop_front() else {
                return;
            };
            if !recent && !files.iter().any(|f| filetypes::may_be_folder(f)) {
                self.open_now(files.into(), mode);
                continue;
            }
            self.open_asks += 1;
            let id = self.open_asks;
            self.open_asking = Some((id, mode));
            // Something new is on its way: the spinner, after its delay, while a slow folder is read.
            if mode == OpenMode::Replace {
                self.set_spinner(true);
            }
            self.ask(move || {
                if recent && !files[0].contains("://") && !std::path::Path::new(&files[0]).exists() {
                    return files.into_iter().next().map(|f| Answer::Gone(id, f));
                }
                let files = crate::platform::follow_shortcuts(files);
                Some(Answer::Opened(id, filetypes::expand(files), mode))
            });
        }
    }

    fn open_now(&mut self, open: Opening, mode: OpenMode) {
        let set = open.sort();
        if set.media.files.is_empty() {
            // Photos go to the photo view (plans/05-photos.md); subtitles join the video that is open.
            if set.photos.is_empty() {
                self.open_subtitles(set.subtitles);
            } else {
                self.open_photos(set.photos, None);
            }
            return;
        }
        if mode == OpenMode::Replace {
            self.subtitles_for.clear();
        }
        self.keep_subtitles(&set);
        let open = set.media;
        self.leave_photos();
        for f in &open.chosen {
            self.user_opened.insert(f.to_lowercase());
        }
        // Anything opened after start-up ends the chance of a hand-over joining the first launch, and ends a burst:
        // a late member of an earlier selection must not replace what was opened since (DEC-043). A hand-over
        // that begins a new set sets the burst again after this.
        self.reset_open_state();
        if mode == OpenMode::Replace {
            self.leave_current();
            // Of a folder's files the engine starts with the one it kept a position for.
            self.asked = (!open.from_folder()).then(|| open.files[0].clone());
        }
        self.lists += 1;
        let list = self.list_file(self.lists);
        match self.player.as_mut() {
            Some(p) => {
                let id = play(p, &open, mode, &list);
                let plays = open.from_folder() && mode == OpenMode::Replace;
                self.pending_replies
                    .extend(id.map(|id| (id, Reply::List(self.lists, plays))));
            }
            None => self.pending_open = open,
        }
        self.loadfile_at = Some(Instant::now());
        // Added to what plays, it is over with that.
        if mode == OpenMode::Replace || !self.state.file_open {
            self.loadfile_after = self.state.file_serial;
        }
        self.relayout();
    }

    /// The path of the file that has just loaded: the one that was asked for, if the engine has not told it yet. (While
    /// that file was `left` already for another, it is the other one that is asked for.)
    fn path_loaded(&self) -> String {
        let asked = self.asked.clone().filter(|_| !self.state.path_told && !self.left);
        asked.unwrap_or_else(|| self.state.path.clone())
    }

    /// Subtitles opened by themselves: they join the video that is open, or that is on its way.
    fn open_subtitles(&mut self, files: Vec<String>) {
        let st = &self.state;
        let loading = (st.phase == Phase::Loading && st.path_told).then(|| st.path.clone());
        let coming = self.asked.clone().or(loading);
        let plays = coming.is_none() && st.loaded && st.vid.is_some() && st.kind != MediaKind::Audio;
        let coming = coming.filter(|f| filetypes::kind_of(f) != Some(filetypes::Kind::Audio));
        if self.photo.is_some() || !(plays || coming.is_some()) {
            self.toast("Open a video first, then its subtitles");
            return;
        }
        match coming {
            Some(video) => {
                self.subtitles_for.push((video, files));
                self.join_subtitles();
            }
            None => self.add_subtitles(files),
        }
        self.toast("Subtitles added");
    }

    /// Subtitles opened together with one video wait until it has loaded.
    fn keep_subtitles(&mut self, set: &Sorted) {
        if let Some(video) = set.video() {
            self.subtitles_for.push((video.clone(), set.subtitles.clone()));
        }
    }

    /// The video that subtitles wait for has loaded: they are added to it, and to no other file that is open meanwhile.
    fn join_subtitles(&mut self) {
        if self.left || !self.state.loaded {
            return;
        }
        let here = |(video, _): &(String, Vec<String>)| mf_core::paths::same(video, &self.state.path);
        if let Some(i) = self.subtitles_for.iter().position(here) {
            let (_, files) = self.subtitles_for.remove(i);
            self.add_subtitles(files);
        }
    }

    /// Adds subtitle files to the video that plays and shows the first of them. One after the other: the engine opens
    /// each beside its other work, and the last to be ready would be the one that shows. The first is named again at the
    /// end for that.
    fn add_subtitles(&mut self, files: Vec<String>) {
        let again = files.first().filter(|_| files.len() > 1).cloned();
        self.subtitles_next = files.into_iter().chain(again).collect();
        self.next_subtitles(self.state.file_serial);
    }

    fn next_subtitles(&mut self, file: u64) {
        // The file they are for was left meanwhile: the engine would add them to the next one.
        if self.left || file != self.state.file_serial {
            return;
        }
        if let (Some(f), Some(p)) = (self.subtitles_next.pop_front(), self.player.as_mut()) {
            // "cached": one that is there already, loaded because of its name, is shown and not added again.
            let id = p.command(&["sub-add", &f, "cached"]);
            self.pending_replies.push((id, Reply::Subtitles(file)));
        }
    }

    /// Where a long queue is written for the engine to read (`play`): a file for each open, there for a moment.
    fn list_file(&self, n: u32) -> std::path::PathBuf {
        self.paths
            .local
            .join(format!("queue-{}-{n}.m3u8", std::process::id()))
    }

    /// The engine has read the list (or could not): it goes, the folder plays, and an open that waited for it follows.
    fn list_read(&mut self, n: u32, plays: bool) {
        let _ = std::fs::remove_file(self.list_file(n));
        if let Some(p) = self.player.as_mut().filter(|_| plays) {
            p.set_pause(false);
        }
        self.next_open();
    }

    /// Runs `f` on a worker thread; what it learns comes back through `TASK_DONE` 5 (`take_answers`).
    fn ask(&self, f: impl FnOnce() -> Option<Answer> + Send + 'static) {
        let (h, slot) = (self.hwnd.0 as isize, self.answers.clone());
        let _ = std::thread::Builder::new().name("mf-ask".into()).spawn(move || {
            if let Some(a) = f() {
                slot.lock().unwrap_or_else(|e| e.into_inner()).push(a);
                // SAFETY: posting to our own window.
                let _ =
                    unsafe { PostMessageW(Some(HWND(h as *mut _)), msg::TASK_DONE, WPARAM(5), LPARAM(0)) };
            }
        });
    }

    /// Asks the file system why `path` failed (`errors::explain`). The engine's sentence shows at once and the better one
    /// replaces it while it is still shown.
    fn explain_failure(&self, message: &str, path: &str) {
        let (engine, path) = (message.to_string(), path.to_string());
        self.ask(move || {
            let (better, again) = mf_core::errors::explain(&path)?;
            mf_core::log::warn(&better);
            Some(Answer::Failure(engine, better, again))
        });
    }

    /// Puts a picture (width, height, BGRA) on the clipboard, made ready off the UI thread (`Answer::Copied`).
    fn copy_picture(&self, make: impl FnOnce() -> Option<(u32, u32, Vec<u8>)> + Send + 'static) {
        self.ask(move || {
            Some(Answer::Copied(
                make().map(|(w, h, bgra)| crate::platform::dib(w, h, &bgra)),
            ))
        });
    }

    fn take_answers(&mut self) {
        let answers = std::mem::take(&mut *self.answers.lock().unwrap_or_else(|e| e.into_inner()));
        for a in answers {
            match a {
                Answer::Failure(engine, better, again) => {
                    if self.failed.as_deref() == Some(engine.as_str()) {
                        self.failed = Some(better.clone());
                        self.failed_again = again;
                    }
                    if let Some(t) = self.ix.toast.as_mut().filter(|t| t.text == engine) {
                        t.text = better;
                        self.layers.toast.dirty = true;
                    }
                    self.relayout();
                }
                Answer::Opened(id, files, mode) => {
                    // Not when something opened since replaced it.
                    if self.open_asking.map(|(n, _)| n) != Some(id) {
                        continue;
                    }
                    self.open_asking = None;
                    if mode == OpenMode::Replace {
                        self.set_spinner(false);
                    }
                    self.open_now(files, mode);
                    self.next_open();
                }
                Answer::Gone(id, path) => {
                    if self.open_asking.map(|(n, _)| n) != Some(id) {
                        continue;
                    }
                    self.open_asking = None;
                    self.set_spinner(false);
                    self.settings.recent.retain(|r| !mf_core::paths::same(r, &path));
                    self.settings_dirty = true;
                    self.toast("That file is no longer there.");
                    self.next_open();
                }
                Answer::Photos(view, list) => {
                    if view != self.photo_gen {
                        continue;
                    }
                    if let Some(v) = self.photo.as_mut() {
                        v.grow(list);
                    }
                    self.photo_requests();
                    self.compute_title();
                    self.relayout();
                }
                Answer::Cover(file, cover) => {
                    // Not when its file has gone meanwhile, or a photo shows in its place.
                    if file == self.state.file_serial && self.photo.is_none() {
                        self.cover_failed = cover.is_none();
                        self.cover = cover;
                        self.cover_file = file;
                        self.relayout();
                    }
                }
                Answer::Copied(picture) => {
                    let done = picture.is_some_and(|dib| {
                        // Off-screen test instances leave the owner's clipboard alone, as they do the recent files.
                        if self.offscreen {
                            std::fs::write(self.paths.data.join("clipboard.dib"), dib).is_ok()
                        } else {
                            crate::platform::copy_dib(self.hwnd, &dib)
                        }
                    });
                    self.toast(if done {
                        "Picture copied"
                    } else {
                        "The picture could not be copied"
                    });
                }
            }
        }
    }

    // ───────────────────────── photos ─────────────────────────

    /// What every open resets, media or photos: the chance of a hand-over joining the first launch, a burst, a
    /// continue still waiting, the error view (DEC-043).
    fn reset_open_state(&mut self) {
        self.own_files.clear();
        self.burst_started = None;
        self.burst_anchor.clear();
        self.burst_checked = false;
        self.burst_last = None;
        // What the user opens replaces a continue still waiting for its file.
        self.pending_continue = None;
        self.video_resume = None;
        self.failed = None;
        self.first_frame_logged = true;
    }

    /// Opens still pictures in the photo view (plans/05-photos.md §1): one photo brings the photos of its folder,
    /// several are exactly that set. `keep`: the photo to stay on when the list grows (a selection arriving).
    /// Whatever played stops.
    fn open_photos(&mut self, mut files: Vec<String>, keep: Option<String>) {
        if files.is_empty() {
            return;
        }
        // The mini player is for media: its buttons do nothing for a photo.
        if self.mode == Mode::Mini {
            self.set_mode(Mode::Normal);
        }
        mf_core::natural::sort_unique(&mut files);
        let list = files.clone();
        let index = keep
            .and_then(|k| list.iter().position(|f| f.eq_ignore_ascii_case(&k)))
            .unwrap_or(0);
        self.settings.add_recent(&files[0]);
        self.settings_dirty = true;
        self.reset_open_state();
        self.asked = None;
        self.subtitles_for.clear();
        if self.photo.is_none() {
            // Media stops: its resume position is kept as for any other leave.
            if !self.state.path.is_empty() || self.loadfile_at.is_some() {
                self.leave_current();
                if let Some(p) = self.player.as_mut() {
                    p.command(&["stop"]);
                }
            }
            self.pending_open = Opening::default();
            self.loadfile_at = None;
            self.cover = None;
            self.set_spinner(false);
        }
        if self.photo_pool.is_none() {
            self.photo_pool = Some(crate::photos::Pool::new(self.hwnd));
        }
        let box_bytes = self.size.0 as usize * self.size.1 as usize * 4;
        self.photo = Some(crate::photos::PhotoView::new(list, index, box_bytes));
        self.photo_gen += 1;
        if files.len() == 1 {
            // The photos beside it are read off the UI thread (a share may not answer, PLAN D8): it shows alone until
            // they arrive and the list grows around it.
            let (view, path) = (self.photo_gen, files[0].clone());
            self.ask(move || Some(Answer::Photos(view, mf_core::filetypes::photos_beside(&path).0)));
        }
        self.photo_requests();
        self.show_photo();
        self.compute_title();
        self.relayout();
        // They show for a moment, as over a film that starts.
        self.ix.last_activity = Instant::now();
        self.update_bars();
    }

    /// Leaves the photo view for media: its pictures and the layer's surface go; the decoders stay for next time.
    fn leave_photos(&mut self) {
        if self.photo.take().is_none() {
            return;
        }
        if let Some(pool) = self.photo_pool.as_ref() {
            pool.want(Vec::new());
            let _ = pool.take();
        }
        self.layers.photo.release();
        self.photo_upload = false;
        self.title.clear();
        self.compute_title();
    }

    /// Gives the decoders what the photo view wants now.
    fn photo_requests(&mut self) {
        let (bw, bh) = self.size;
        if let (Some(v), Some(pool)) = (self.photo.as_ref(), self.photo_pool.as_ref()) {
            pool.want(v.jobs((bw, bh), v.current_box(bw, bh)));
        }
    }

    /// Puts the best picture of the current photo on the layer (§3.4): full for this window, else full for another
    /// size, else quick; the photo's error sentence if it has one; else the last picture stays until one comes.
    fn show_photo(&mut self) {
        let Some(v) = self.photo.as_mut() else { return };
        let (bw, bh) = v.current_box(self.size.0, self.size.1);
        let i = v.index;
        let next = match v.best(i, bw, bh) {
            Some((q, pic)) => Some((Some(q), pic.w, pic.h, Some(pic))),
            None if v.error(i).is_some() => Some((None, 0, 0, None)),
            None => None,
        };
        if let Some((q, w, h, pic)) = next {
            if v.shown != Some((i, q, w, h)) {
                if v.shown.map(|s| s.0) != Some(i) {
                    v.shown_count += 1;
                    let now = Instant::now();
                    if let (Some(_), Some(t)) = (v.held, v.last_shown_at) {
                        v.held_max_gap_ms = v.held_max_gap_ms.max((now - t).as_secs_f32() * 1000.0);
                    }
                    v.last_shown_at = Some(now);
                    if v.first_shown_ms.is_none() {
                        // Since the process started (a cold start with a photo, G9.2).
                        v.first_shown_ms = Some(dev::process_now().0 as f32);
                    }
                    if let Some(t) = v.stepped_at.take() {
                        v.show_delay_ms = t.elapsed().as_secs_f32() * 1000.0;
                    }
                }
                v.shown = Some((i, q, w, h));
                v.on_layer = pic;
                self.photo_upload = true;
            }
        }
        self.place_photo();
    }

    /// Draws the picture (or the error sentence) into the photo layer; timed for the dump (§3.4, S9.1's open
    /// question: the upload on the interface's WARP device).
    fn upload_photo(&mut self) {
        self.photo_upload = false;
        let t = Instant::now();
        let Some(v) = self.photo.as_mut() else { return };
        match v.on_layer.clone() {
            Some(pic) => {
                let _ = self.layers.photo.set_size(&self.gfx, pic.w, pic.h);
                let _ = self
                    .layers
                    .photo
                    .draw(|p| p.bitmap_exact(&pic.bgra, pic.w, pic.h));
            }
            None => {
                let (w, h) = self.size;
                let message = v.error(v.index).unwrap_or("").to_string();
                let _ = self.layers.photo.set_size(&self.gfx, w.max(1), h.max(1));
                let font = &self.fonts.subtitle;
                let pad = self.m.px(48.0);
                let _ = self.layers.photo.draw(|p| {
                    p.text(
                        &message,
                        font,
                        rect(pad, 0.0, (w as f32 - 2.0 * pad).max(1.0), h as f32),
                        tokens::TEXT2,
                        windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER,
                    )
                });
            }
        }
        v.last_upload_ms = t.elapsed().as_secs_f32() * 1000.0;
        self.place_photo();
    }

    /// Places the picture (§3.4): fitted to the window (never above actual size) unless zoomed, turned by the view,
    /// panned; the compositor scales it, so a picture decoded smaller (quick, or for a smaller window) fills the same
    /// place. The error sentence is drawn at the window's size and stays where it is.
    fn place_photo(&mut self) {
        let Some(v) = self.photo.as_ref() else { return };
        let (cw, ch) = (self.size.0 as f32, self.size.1 as f32);
        let (lw, lh) = (self.layers.photo.w as f32, self.layers.photo.h as f32);
        if lw <= 0.0 || lh <= 0.0 {
            return;
        }
        let m = match &v.on_layer {
            Some(p) => {
                // Screen pixels per photo pixel, then per pixel of the decoded picture.
                let z = v.scale(cw, ch);
                let s = z * p.src_w as f32 / lw;
                let (mut tx, mut ty) = (cw / 2.0 + v.pan.0, ch / 2.0 + v.pan.1);
                // Whole pixels at 1:1 upright, so the picture stays sharp.
                if (s - 1.0).abs() < 0.001 && v.rotation == 0 {
                    tx = (tx - lw / 2.0).round() + lw / 2.0;
                    ty = (ty - lh / 2.0).round() + lh / 2.0;
                }
                crate::photos::placement(lw, lh, s, v.rotation, tx, ty)
            }
            None => crate::photos::placement(lw, lh, 1.0, 0, lw / 2.0, lh / 2.0),
        };
        // SAFETY: composition call on the UI thread.
        unsafe {
            let _ = self.layers.photo.visual.SetTransform2(&m);
        }
    }

    /// The decoders finished some pictures: take them, step on if an arrow is held and the next photo is ready,
    /// show the best picture and ask for what is wanted next.
    fn photo_results(&mut self) {
        let Some(done) = self.photo_pool.as_ref().map(|p| p.take()) else {
            return;
        };
        let Some(v) = self.photo.as_mut() else { return };
        v.take(done);
        let stepped = self.photo_advance();
        self.show_photo();
        self.photo_requests();
        if stepped {
            self.photo_moved();
        } else {
            self.update_bars();
        }
    }

    /// A held arrow steps when it is due and the next photo is ready; when only time stands between, a timer
    /// steps it on the dot (keys repeat every 33 ms or so, between the 50-ms steps).
    fn photo_advance(&mut self) -> bool {
        let Some(v) = self.photo.as_mut() else {
            return false;
        };
        if let Some(d) = v.may_step_held() {
            return v.step_held(d);
        }
        if let Some(wait) = v.held_wait() {
            let ms = (wait.as_millis() as u32).max(1);
            // SAFETY: a one-shot timer on our own window.
            unsafe { SetTimer(Some(self.hwnd), msg::TIMER_PHOTO_STEP, ms, None) };
        }
        false
    }

    /// An arrow, Page Up/Down, Home or End in the photo view (§1). A held arrow (the keyboard repeating) steps at
    /// most 20 times a second and only onto a photo that is ready; a single press always steps.
    fn photo_key(&mut self, by: i64, repeat: bool) {
        let Some(v) = self.photo.as_mut() else { return };
        let moved = if repeat && by.abs() == 1 {
            if v.held.is_none() {
                // A hold begins: its schedule and its longest wait start afresh (G9.1).
                v.held_max_gap_ms = 0.0;
                v.last_shown_at = Some(Instant::now());
                v.next_due = None;
            }
            v.held = Some(by as i32);
            self.photo_advance()
        } else {
            v.held = None;
            match by {
                i64::MIN => v.step(-(v.list.len() as i64)),
                i64::MAX => v.step(v.list.len() as i64),
                _ => v.step(by),
            }
        };
        if moved {
            self.show_photo();
            self.photo_moved();
        }
        self.photo_requests();
    }

    /// The held arrow was let go: the current photo is decoded sharp (§3.2).
    fn photo_release(&mut self) {
        if let Some(v) = self.photo.as_mut() {
            if v.held.take().is_some() {
                self.photo_requests();
                self.show_photo();
            }
        }
    }

    /// The view's zoom, turn or pan changed (§1): placed at once by the compositor; once the zoom has rested for
    /// 150 ms the photo is decoded sharp for it; the bar shows the new zoom level.
    fn photo_view_changed(&mut self, zoomed: bool) {
        self.place_photo();
        if zoomed {
            // SAFETY: a one-shot timer on our own window (restarted by each change).
            unsafe { SetTimer(Some(self.hwnd), msg::TIMER_PHOTO_ZOOM, 150, None) };
        } else {
            self.photo_requests();
            self.show_photo();
        }
        self.photo_bar_changed();
    }

    /// What the photo bar shows changed by the user's doing: it comes back to show it.
    fn photo_bar_changed(&mut self) {
        self.ix.last_activity = Instant::now();
        let c = ctx!(self);
        self.controls = views::layout(&c);
        self.layers.bottom.dirty = true;
        self.update_bars();
    }

    /// Zooms by `factor` about a window point (the pointer), or about the centre.
    fn photo_zoom(&mut self, factor: f32, about: Option<(f32, f32)>) {
        let (cw, ch) = (self.size.0 as f32, self.size.1 as f32);
        let (ax, ay) = about.unwrap_or((cw / 2.0, ch / 2.0));
        if let Some(v) = self.photo.as_mut() {
            v.zoom_about(factor, ax, ay, cw, ch);
            self.photo_view_changed(true);
        }
    }

    /// Fits (`None`) or shows the photo at `z` (1.0: actual size).
    fn photo_zoom_to(&mut self, z: Option<f32>) {
        let (cw, ch) = (self.size.0 as f32, self.size.1 as f32);
        if let Some(v) = self.photo.as_mut() {
            v.zoom_to(z, cw, ch);
            self.photo_view_changed(true);
        }
    }

    fn photo_rotate(&mut self, by: i32) {
        if let Some(v) = self.photo.as_mut() {
            v.rotate(by);
            // Turned a quarter, the photo is decoded for the window's sides swapped.
            self.photo_view_changed(false);
        }
    }

    fn photo_pan(&mut self, dx: f32, dy: f32) {
        let (cw, ch) = (self.size.0 as f32, self.size.1 as f32);
        if let Some(v) = self.photo.as_mut() {
            v.pan_by(dx, dy, cw, ch);
            self.place_photo();
        }
    }

    /// Starts or stops the slideshow (§1): the next photo every `slideshow_seconds`, from the first again after the
    /// last; the screen stays on while it runs.
    fn photo_slideshow(&mut self, on: bool) {
        let Some(v) = self.photo.as_mut() else { return };
        if v.slideshow == on {
            return;
        }
        v.slideshow = on;
        let ms = self.settings.slideshow_seconds.clamp(1, 60) * 1000;
        // SAFETY: our own window's timer.
        unsafe {
            if on {
                SetTimer(Some(self.hwnd), msg::TIMER_SLIDESHOW, ms, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), msg::TIMER_SLIDESHOW);
            }
        }
        self.sync_shell();
        self.photo_bar_changed();
    }

    /// The slideshow's next photo, or the first after the last.
    fn slideshow_tick(&mut self) {
        let Some(v) = self.photo.as_mut() else {
            // SAFETY: stopping our own timer.
            let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_SLIDESHOW) };
            return;
        };
        let moved = if v.index + 1 >= v.list.len() {
            v.step(-(v.list.len() as i64))
        } else {
            v.step(1)
        };
        if moved {
            v.dir = 1;
            self.show_photo();
            self.photo_moved();
        }
        self.photo_requests();
    }

    /// The photo changed: title, the bar's counter and its buttons' states, without redrawing everything.
    fn photo_moved(&mut self) {
        if self.paths.dev.is_some() && std::env::var_os("MEDIAFORM_DEV_PHOTO_TIMING").is_some() {
            if let Some(v) = &self.photo {
                mf_core::log::info(&format!("photo step to {} (held {:?})", v.index, v.held));
            }
        }
        self.compute_title();
        let c = ctx!(self);
        self.controls = views::layout(&c);
        self.top_maybe = true;
        self.layers.bottom.dirty = true;
        // Steps do not bring the bars back, but a photo that cannot be shown keeps them.
        self.update_bars();
    }

    /// Where a handed-over file was selected in Explorer (DEC-054): the launch's own hint (development instances,
    /// standing in for Explorer), else Explorer's answer within 250 ms. Development instances never ask the
    /// owner's Explorer.
    fn origin_of(&self, f: &crate::instance::Forwarded) -> crate::selection::Origin {
        use crate::selection::Origin;
        if f.selection != 0 {
            return Origin::from_hint(f.selection);
        }
        if f.paths.len() != 1 || self.paths.dev.is_some() {
            return Origin::Unknown;
        }
        crate::selection::origin(&f.paths[0], Duration::from_millis(250))
    }

    /// Takes hand-overs (plans/03-platform-release.md §1). A double-click in Explorer (the file is the only item
    /// selected) always opens at once and replaces what plays, however soon after another open (DEC-054). Launches of a
    /// multi-selection, and launches whose origin is not known, are grouped by time: a new set opens at once; launches
    /// that started within 1.5 s of the burst's first, or 1 s of its last, belong to the same selection and are folded
    /// into it once 250 ms pass without another, so the queue becomes exactly the selection. The times are when the
    /// launches started (their processes' creation times), not when their messages arrived, and a gap between two
    /// launches does not end a burst: a launch held up on a busy PC, a stalled process creation or a moment when this
    /// window was busy no longer splits a selection (DEC-043). Explorer is asked only about a launch that time would
    /// gather into a set, and not about one that follows the set's last launch within 300 ms once the set's origin is
    /// known (the rest of a selection arriving).
    fn take_forwarded(&mut self) {
        for f in crate::instance::take() {
            if f.paths.is_empty() {
                self.bring_to_front();
                continue;
            }
            if f.append {
                self.burst_append.extend(f.paths);
                self.arm_burst();
                continue;
            }
            let launched = f.created.unwrap_or_else(crate::instance::now_ticks);
            let since = |t: u64| launched.saturating_sub(t) / TICKS_PER_MS;
            // Membership is the 1.5 s from the burst's first launch; the 250 ms of quiet only decide when the set is
            // folded in (the timer). A stalled process creation (0.4 s in a clean clone) delays every launch after
            // it, so a gap between launches does not end a selection (DEC-043).
            let in_burst = joins_set(self.burst_started, self.burst_last, launched);
            let joins_own_launch = !self.own_files.is_empty() && since(self.created_ticks) < 1500;
            if in_burst || joins_own_launch {
                let chained = self.burst_checked && self.burst_last.is_some_and(|t| since(t) < 300);
                let origin = if f.selection == 0 && chained {
                    crate::selection::Origin::Unknown
                } else {
                    self.origin_of(&f)
                };
                if origin == crate::selection::Origin::Single {
                    // A double-click: this file, now. Whatever an earlier selection still had on its way is
                    // dropped, and nothing later joins this open by time.
                    if self.paths.dev.is_some() {
                        mf_core::log::info(
                            "hand-over: a double-click (the only item selected); opens at once",
                        );
                    }
                    self.burst_open.clear();
                    self.open(f.paths, OpenMode::Replace);
                    self.handover_at = Some(f.at);
                    self.bring_to_front();
                    continue;
                }
                self.burst_checked = true;
                // Hand-overs do not arrive in the order of their launches.
                self.burst_last = self.burst_last.max(Some(launched));
            }
            if self.paths.dev.is_some() {
                // Development instances: how each hand-over was grouped, to tell a slow launch from a busy window.
                mf_core::log::info(&format!(
                    "hand-over: launched {} ms after this process, arrived {:.0} ms after it started; {}",
                    since(self.created_ticks),
                    f.at.duration_since(self.started_at).as_secs_f64() * 1000.0,
                    if in_burst {
                        "joins the burst"
                    } else if joins_own_launch {
                        "joins this launch"
                    } else {
                        "a new set"
                    }
                ));
            }
            if in_burst || joins_own_launch {
                if !in_burst {
                    self.burst_anchor = std::mem::take(&mut self.own_files);
                    self.burst_started = Some(self.created_ticks);
                }
                self.burst_open.extend(f.paths);
                self.arm_burst();
            } else {
                let mut files = f.paths;
                mf_core::natural::sort_unique(&mut files);
                self.open(files.clone(), OpenMode::Replace);
                self.handover_at = Some(f.at);
                self.burst_anchor = files;
                self.burst_started = Some(launched);
                self.burst_last = Some(launched);
                self.arm_burst();
                self.bring_to_front();
            }
        }
    }

    /// The taskbar's play button and the power request follow the player (M4.3, M4.5).
    fn sync_shell(&mut self) {
        let playing = self.state.phase == Phase::Playing;
        if let Some(t) = self.taskbar.as_mut() {
            t.update(self.hwnd, playing);
        }
        let keep = if self.photo.as_ref().is_some_and(|v| v.slideshow) && !self.minimized {
            // A slideshow keeps the screen on like a film.
            mf_core::power::Keep::Display
        } else {
            mf_core::power::keep_awake(self.state.phase, self.state.kind, self.minimized)
        };
        if keep != self.keep {
            use windows::Win32::System::Power::{
                ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
            };
            let flags = match keep {
                mf_core::power::Keep::Nothing => ES_CONTINUOUS,
                mf_core::power::Keep::System => ES_CONTINUOUS | ES_SYSTEM_REQUIRED,
                mf_core::power::Keep::Display => ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
            };
            // SAFETY: a power request for this (the UI) thread; replaced on the next change.
            unsafe { SetThreadExecutionState(flags) };
            self.keep = keep;
        }
    }

    fn make_taskbar(&mut self) {
        if self.taskbar.is_some() || !self.taskbar_ready || !self.post_started {
            return;
        }
        crate::platform::com_sta();
        // SAFETY: plain metrics query.
        let size = unsafe { windows::Win32::UI::HiDpi::GetSystemMetricsForDpi(SM_CXSMICON, self.m.dpi) }
            .max(16) as u32;
        self.taskbar = crate::taskbar::Taskbar::new(self.hwnd, size);
        self.sync_shell();
    }

    fn arm_burst(&self) {
        // SAFETY: (re)starting our own timer.
        unsafe { SetTimer(Some(self.hwnd), msg::TIMER_COALESCE, 250, None) };
    }

    /// The burst is quiet: fold its later arrivals into the set that is playing. The burst's launch times and its
    /// whole set are kept, so a member that arrives later still (its launch was held up) is folded in by the same
    /// steps, in order; a launch that started well after the burst begins a new set (DEC-043).
    fn flush_burst(&mut self) {
        // The engine is still starting: the set waits for it, and is then folded in around the file it was given first.
        if self.player.is_none() && self.failed.is_none() {
            self.arm_burst();
            return;
        }
        // Whether that file has loaded meanwhile makes a difference (`fold_in`).
        self.drain_engine();
        let anchor = std::mem::take(&mut self.burst_anchor);
        let arrivals = std::mem::take(&mut self.burst_open);
        let mut append = std::mem::take(&mut self.burst_append);
        if arrivals.is_empty() {
            self.burst_anchor = anchor;
        } else {
            let mut all = anchor;
            all.extend(arrivals);
            mf_core::natural::sort_unique(&mut all);
            let set = Opening::from(all.clone()).sort();
            // `open` ends a burst (a user's own open); this one goes on.
            let kept = (
                self.burst_started,
                all.clone(),
                self.burst_checked,
                self.burst_last,
            );
            if set.media.files.is_empty() && !set.photos.is_empty() {
                // A selection of photos: the photo view gets exactly that set and stays on the photo it shows.
                let keep = self.photo.as_ref().map(|v| v.path().to_string());
                self.open_photos(set.photos, keep);
            } else if !self.fold_in(&set) {
                self.open(all, OpenMode::Replace);
            }
            (
                self.burst_started,
                self.burst_anchor,
                self.burst_checked,
                self.burst_last,
            ) = kept;
            self.bring_to_front();
        }
        if !append.is_empty() {
            mf_core::natural::sort_unique(&mut append);
            self.open(append, OpenMode::Append);
            self.bring_to_front();
        }
    }

    /// Makes the queue the media of a selection, around the one of them that plays already or is on its way. False when
    /// none of them is: photos came first, or the first file failed.
    fn fold_in(&mut self, set: &Sorted) -> bool {
        if self.photo.is_some() {
            return false;
        }
        let playing = self.asked.clone().unwrap_or_else(|| self.state.path.clone());
        let files = &set.media.files;
        let at = files
            .iter()
            .position(|f| !playing.is_empty() && mf_core::paths::same(f, &playing));
        let (Some(k), Some(p)) = (at, self.player.as_mut()) else {
            return false;
        };
        if self.asked.is_some() && (self.left || !self.state.loaded) {
            // It has not loaded yet, and the engine would add its folder's files as it opens it, after the queue was
            // made here: it is opened again without them. (Once it has loaded they are there, and so is its place.)
            p.open_alone(&files[k]);
            self.left = true;
        } else {
            // Keeps the playing entry and drops the folder siblings the engine queued.
            p.command(&["playlist-clear"]);
        }
        for (_, f) in files.iter().enumerate().filter(|(i, _)| *i != k) {
            p.command(&["loadfile", f, "append"]);
        }
        if k > 0 {
            p.command(&["playlist-move", "0", &(k + 1).to_string()]);
        }
        for f in files {
            self.user_opened.insert(f.to_lowercase());
        }
        self.keep_subtitles(set);
        self.join_subtitles();
        true
    }

    /// Restores and raises the window after a hand-over (never for off-screen test instances).
    fn bring_to_front(&self) {
        if self.offscreen {
            return;
        }
        let hwnd = self.hwnd;
        win::defer(move || {
            // SAFETY: our own window; the launching process allowed us the foreground.
            unsafe {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = SetForegroundWindow(hwnd);
            }
        });
    }

    fn open_dialog(&mut self, folder: bool) {
        let hwnd = self.hwnd;
        win::defer(move || {
            let picked = crate::platform::pick_files(hwnd, folder);
            if !picked.is_empty() {
                with_app(|app| {
                    app.open(picked, OpenMode::Replace);
                    app.flush();
                });
            }
        });
    }

    fn add_subtitle_dialog(&mut self) {
        let hwnd = self.hwnd;
        win::defer(move || {
            if let Some(path) = crate::platform::pick_subtitle(hwnd) {
                with_app(|app| {
                    app.add_subtitles(vec![path]);
                    app.flush();
                });
            }
        });
    }

    // ───────────────────────── input ─────────────────────────

    /// The control under a window point, topmost layer first.
    fn hit(&self, x: f32, y: f32) -> Option<Id> {
        let order = [
            LayerId::Flyout,
            LayerId::Sheet,
            LayerId::Toast,
            LayerId::End,
            LayerId::Mini,
            LayerId::Top,
            LayerId::Bottom,
            LayerId::Empty,
        ];
        let body = self.ix.sheet.as_ref().map(|s| views::sheet_body(&ctx!(self), s));
        // A sheet's row that is half scrolled under its header or footer is not there for the pointer.
        let covered = |id: Id| {
            matches!(id, Id::SheetRow(_) | Id::SheetRemove(_))
                && !body.is_some_and(|b| crate::gfx::contains(&b, x, y))
        };
        for layer in order {
            match layer {
                LayerId::Flyout
                    if !self
                        .ix
                        .flyout
                        .as_ref()
                        .map(|f| crate::gfx::contains(&f.rect, x, y))
                        .unwrap_or(false) =>
                {
                    continue;
                }
                LayerId::Sheet
                    if !self
                        .ix
                        .sheet
                        .as_ref()
                        .map(|s| crate::gfx::contains(&s.rect, x, y))
                        .unwrap_or(false) =>
                {
                    continue;
                }
                LayerId::Top | LayerId::Bottom if !self.ix.bars_visible && self.has_media() => continue,
                LayerId::Mini if !self.mini_hover => continue,
                _ => {}
            }
            // The last control added is drawn on top (a queue row's remove button over its row).
            if let Some(c) = self.controls.iter().rev().find(|c| {
                c.layer == layer && c.enabled && crate::gfx::contains(&c.rect, x, y) && !covered(c.id)
            }) {
                return Some(c.id);
            }
            // A menu or a sheet covers what is under it, also between its own controls: on a heading, a disabled row or
            // the space beside a button.
            if matches!(layer, LayerId::Flyout | LayerId::Sheet) {
                return None;
            }
        }
        None
    }

    /// Inside a flyout or sheet surface (presses there never reach the picture).
    fn inside_panel(&self, x: f32, y: f32) -> bool {
        self.ix
            .flyout
            .as_ref()
            .map(|f| crate::gfx::contains(&f.rect, x, y))
            .unwrap_or(false)
            || self
                .ix
                .sheet
                .as_ref()
                .map(|s| crate::gfx::contains(&s.rect, x, y))
                .unwrap_or(false)
    }

    fn in_bars(&self, y: f32) -> bool {
        self.ix.bars_visible
            && self.has_media()
            && self.mode != Mode::Mini
            && (y >= self.size.1 as f32 - self.px(views::BOTTOM_H)
                || (self.mode == Mode::Normal && y < self.px(views::TOP_H)))
    }

    fn set_hover(&mut self, id: Option<Id>) {
        if id != self.ix.hover {
            let before = std::mem::replace(&mut self.ix.hover, id);
            for id in [before, id].into_iter().flatten() {
                self.mark_control(id);
            }
            if self.ix.tooltip.as_ref().map(|t| Some(t.0) != id).unwrap_or(false) {
                self.ix.tooltip = None;
            }
            // Laid out for it: a queue row shows its remove button, and a name that is cut gets its tooltip.
            let c = ctx!(self);
            self.controls = views::layout(&c);
            if id.is_some() {
                // SAFETY: a timer on our own window.
                unsafe {
                    SetTimer(
                        Some(self.hwnd),
                        msg::TIMER_TOOLTIP,
                        tokens::TOOLTIP_DELAY as u32,
                        None,
                    )
                };
            }
        }
    }

    /// Ends the tooltip that shows and the one that is due: the control was pressed, or what it opened covers it. It has
    /// to be hovered anew for another. The seek bar's time is no tooltip in this sense.
    fn end_tooltip(&mut self) {
        // SAFETY: stopping our own timer.
        let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_TOOLTIP) };
        if self.ix.tooltip.as_ref().is_some_and(|t| t.0 != Id::Seek) {
            self.ix.tooltip = None;
        }
    }

    /// While a menu or a sheet is open, only its own controls have tooltips.
    fn has_tooltip(&self, layer: LayerId) -> bool {
        match layer {
            LayerId::Flyout => true,
            LayerId::Sheet => self.ix.flyout.is_none(),
            _ => self.ix.flyout.is_none() && self.ix.sheet.is_none(),
        }
    }

    fn on_mouse_move(&mut self, x: f32, y: f32) {
        let moved = (x - self.ix.pointer.0).abs() > 0.5 || (y - self.ix.pointer.1).abs() > 0.5;
        self.ix.pointer = (x, y);
        if !self.ix.pointer_in_window {
            self.ix.pointer_in_window = true;
            // Off-screen test instances get posted mouse messages while the real cursor is elsewhere, so
            // leave-tracking would report a leave at once.
            if !self.offscreen {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: tracking leave for our own window.
                let _ = unsafe { TrackMouseEvent(&mut tme) };
            }
        }
        // Any movement over the mini player shows its controls, also when the pointer was already inside
        // the window as it shrank (no new entry, so no leave/enter pair).
        if self.mode == Mode::Mini && !self.mini_hover {
            self.mini_hover = true;
            self.relayout();
        }
        if moved {
            self.ix.last_activity = Instant::now();
            if self.ix.keyboard_used && self.ix.drag.is_none() {
                self.ix.keyboard_used = false;
                self.mark_ui();
            }
        }
        // Bars that this movement brings back are hovered by it: the seek bar under the pointer shows its knob and time
        // at once, not on the next movement.
        self.update_bars();
        match self.ix.drag {
            Some(Drag::Seek(_)) | Some(Drag::MiniSeek(_)) => {
                let mini = matches!(self.ix.drag, Some(Drag::MiniSeek(_)));
                let c = ctx!(self);
                let t = if mini {
                    views::mini_seek_time(&c, x)
                } else {
                    views::seek_time_at(&c, x)
                };
                self.ix.drag = Some(if mini { Drag::MiniSeek(t) } else { Drag::Seek(t) });
                if let Some(p) = self.player.as_mut() {
                    p.seek_absolute(t, false);
                }
                if !mini {
                    self.show_seek_tooltip(x);
                }
                self.mark_bottom();
            }
            Some(Drag::Volume) => {
                let c = ctx!(self);
                let v = views::volume_at(&c, x);
                self.run(Cmd::Volume(v));
            }
            Some(Drag::Pan { x: x0, y: y0 }) => {
                self.photo_pan(x - x0, y - y0);
                self.ix.drag = Some(Drag::Pan { x, y });
            }
            Some(Drag::Picture { x: x0, y: y0 }) => {
                let dist = (x as i32 - x0).abs().max((y as i32 - y0).abs());
                if dist > self.px(4.0) as i32 && self.mode != Mode::Fullscreen {
                    self.ix.drag = None;
                    let hwnd = self.hwnd;
                    win::defer(move || {
                        // SAFETY: handing the press to the system's move loop for our own window.
                        unsafe {
                            let _ = ReleaseCapture();
                            SendMessageW(
                                hwnd,
                                WM_NCLBUTTONDOWN,
                                Some(WPARAM(HTCAPTION as usize)),
                                Some(LPARAM(0)),
                            );
                        }
                    });
                }
            }
            None => {
                let hit = self.hit(x, y);
                self.set_hover(hit);
                if hit == Some(Id::Seek) {
                    self.show_seek_tooltip(x);
                } else if self.ix.seek_hover.take().is_some() {
                    // The hover change may already have cleared the tooltip; the release timer is armed anyway.
                    if self.ix.tooltip.as_ref().map(|t| t.0 == Id::Seek).unwrap_or(false) {
                        self.ix.tooltip = None;
                    }
                    if self.thumbs.is_some() {
                        // SAFETY: a one-shot timer on our own window: the worker goes 5 s after the bar is left.
                        unsafe { SetTimer(Some(self.hwnd), msg::TIMER_THUMB, 5000, None) };
                    }
                }
            }
        }
        self.update_bars();
    }

    fn show_seek_tooltip(&mut self, x: f32) {
        let Some(seek) = self.controls.iter().find(|c| c.id == Id::Seek).map(|c| c.rect) else {
            return;
        };
        let c = ctx!(self);
        let t = views::seek_time_at(&c, x);
        self.ix.seek_hover = Some((x, t));
        let text = mf_core::format::time(t, self.state.duration >= 3600.0);
        let anchor = rect(x - 1.0, seek.top, 2.0, seek.bottom - seek.top);
        self.ix.tooltip = Some((Id::Seek, text, anchor));
        self.layers.tooltip.dirty = true;
        self.mark_bottom();
        self.request_thumb(t);
    }

    /// Asks the thumbnail worker for `t` (plans/02-ui.md §10): local, seekable video only, not in the mini player.
    fn request_thumb(&mut self, t: f64) {
        let st = &self.state;
        let eligible = st.kind == MediaKind::Video
            && st.started
            && st.seekable
            && self.mode != Mode::Mini
            && st.width > 0
            && st.height > 0
            && !st.path.contains("://")
            && std::path::Path::new(&st.path).is_absolute();
        if !eligible {
            return;
        }
        if self
            .thumbs
            .as_ref()
            .map(|th| th.file != self.state.path)
            .unwrap_or(true)
        {
            self.drop_thumbs();
            // Its longer side 240, so that a portrait clip's preview fits above the bar too.
            let st = &self.state;
            let scale = self.px(240.0) as f64 / st.width.max(st.height) as f64;
            let side = |n: i64| ((n as f64 * scale) as u32).max(2) & !1;
            let size = (side(st.width), side(st.height));
            self.thumbs = Some(crate::thumbs::Thumbs::start(&st.path, size, st.rotate, self.hwnd));
        }
        if let Some(th) = &self.thumbs {
            th.request(t);
            self.thumb_asked.push((t, Instant::now()));
            if self.thumb_asked.len() > 64 {
                self.thumb_asked.remove(0);
            }
        }
        // SAFETY: the release timer is stopped while the bar is hovered.
        let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_THUMB) };
    }

    /// Lets the thumbnail worker go; its engine is torn down off the UI thread.
    fn drop_thumbs(&mut self) {
        if let Some(th) = self.thumbs.take() {
            std::thread::spawn(move || drop(th));
        }
        self.thumb_img = None;
        self.thumb_asked.clear();
    }

    fn on_lbutton_down(&mut self, x: f32, y: f32) {
        self.ix.last_activity = Instant::now();
        // A press outside an open flyout closes it and does nothing else.
        if let Some(f) = &self.ix.flyout {
            let on_opener = self.controls.iter().any(|c| {
                crate::gfx::contains(&c.rect, x, y) && matches!(c.id, Id::Tracks | Id::Speed | Id::More)
            });
            if !crate::gfx::contains(&f.rect, x, y) && !on_opener {
                self.ix.flyout = None;
                self.relayout();
                return;
            }
        }
        let hit = self.hit(x, y);
        self.ix.pressed = hit;
        // SAFETY: capture for our own window during a press.
        unsafe {
            SetCapture(self.hwnd);
        }
        match hit {
            Some(Id::Seek) => {
                let c = ctx!(self);
                let t = views::seek_time_at(&c, x);
                self.ix.drag = Some(Drag::Seek(t));
                if let Some(p) = self.player.as_mut() {
                    p.seek_absolute(t, false);
                }
            }
            Some(Id::MiniSeek) => {
                let c = ctx!(self);
                let t = views::mini_seek_time(&c, x);
                self.ix.drag = Some(Drag::MiniSeek(t));
                if let Some(p) = self.player.as_mut() {
                    p.seek_absolute(t, false);
                }
            }
            Some(Id::Volume) => {
                self.ix.drag = Some(Drag::Volume);
                let c = ctx!(self);
                let v = views::volume_at(&c, x);
                self.run(Cmd::Volume(v));
            }
            Some(_) => {}
            None => {
                if self.ix.sheet.is_some() && !self.inside_panel(x, y) {
                    self.ix.sheet = None;
                    self.relayout();
                } else if !self.inside_panel(x, y) && !self.in_bars(y) {
                    // A zoomed photo is dragged around; otherwise the picture drags the window.
                    self.ix.drag = Some(if self.photo.as_ref().is_some_and(|v| v.zoom.is_some()) {
                        Drag::Pan { x, y }
                    } else {
                        Drag::Picture {
                            x: x as i32,
                            y: y as i32,
                        }
                    });
                }
            }
        }
        self.mark_ui();
    }

    fn on_lbutton_up(&mut self, x: f32, y: f32) {
        win::defer(|| {
            // SAFETY: releasing our own capture (deferred: it sends WM_CAPTURECHANGED to us).
            let _ = unsafe { ReleaseCapture() };
        });
        let pressed = self.ix.pressed.take();
        match self.ix.drag.take() {
            Some(Drag::Seek(t)) | Some(Drag::MiniSeek(t)) => {
                if let Some(p) = self.player.as_mut() {
                    p.seek_absolute(t, true);
                }
                self.mark_ui();
                return;
            }
            Some(Drag::Volume) => {
                self.save_settings();
                self.mark_ui();
                return;
            }
            Some(Drag::Pan { .. }) => {
                self.mark_ui();
                return;
            }
            Some(Drag::Picture { .. }) => {
                // A click on the picture: play/pause (undone by a double-click).
                if self.has_media() && self.mode != Mode::Mini && self.state.phase != Phase::Failed {
                    self.dbl_pending_pause = true;
                    self.last_click = Some(Instant::now());
                    self.run(Cmd::TogglePause);
                }
                return;
            }
            None => {}
        }
        if let (Some(p), Some(h)) = (pressed, self.hit(x, y)) {
            if p == h {
                self.activate(h);
            }
        }
        self.mark_ui();
    }

    fn activate(&mut self, id: Id) {
        match id {
            Id::Minimize => self.run(Cmd::Minimize),
            Id::Maximize => self.run(Cmd::MaximizeToggle),
            Id::Close | Id::MiniClose => self.run(Cmd::Close),
            Id::ExitFullscreen => self.run(Cmd::ToggleFullscreen),
            Id::Seek | Id::Volume | Id::MiniSeek => {}
            Id::VolumeButton => self.run(Cmd::ToggleMute),
            Id::Prev | Id::MiniPrev => self.run(Cmd::Prev),
            Id::Back10 => self.run(Cmd::SeekBy(-10.0)),
            Id::PlayPause | Id::MiniPlay => self.run(Cmd::TogglePause),
            Id::Fwd30 => self.run(Cmd::SeekBy(30.0)),
            Id::Next | Id::MiniNext | Id::EndNext => self.run(Cmd::Next),
            Id::EndReplay => self.run(Cmd::TogglePause),
            Id::Tracks => self.run(Cmd::Flyout(FlyoutKind::Tracks)),
            Id::Speed => self.run(Cmd::Flyout(FlyoutKind::Speed)),
            Id::Queue => self.run(Cmd::Sheet(SheetKind::Queue)),
            Id::Mini | Id::MiniBack => self.run(Cmd::ToggleMini),
            Id::Fullscreen => self.run(Cmd::ToggleFullscreen),
            Id::More => self.run(Cmd::Flyout(FlyoutKind::More)),
            Id::ZoomOut => self.photo_zoom(0.8, None),
            Id::ZoomIn => self.photo_zoom(1.25, None),
            Id::ZoomLevel => {
                // Fitted: actual size; zoomed: fitted again.
                let zoomed = self.photo.as_ref().is_some_and(|v| v.zoom.is_some());
                self.photo_zoom_to(if zoomed { None } else { Some(1.0) });
            }
            Id::Rotate => self.photo_rotate(1),
            Id::CodecLink => {
                if let Some(link) = self
                    .photo
                    .as_ref()
                    .and_then(|v| v.error(v.index))
                    .and_then(crate::photos::codec_link)
                {
                    crate::platform::open_url(link);
                }
            }
            Id::Slideshow => {
                let on = self.photo.as_ref().is_some_and(|v| v.slideshow);
                self.photo_slideshow(!on);
            }
            Id::TimeRight => {
                self.settings.show_remaining = !self.settings.show_remaining;
                self.settings_dirty = true;
                self.mark_bottom();
            }
            Id::OpenFile | Id::OpenAnother => self.run(Cmd::Open { folder: false }),
            Id::Retry => self.run(Cmd::Retry),
            Id::Recent(i) => {
                if let Some(p) = self.settings.recent.get(i as usize).cloned() {
                    self.open_as(vec![p], OpenMode::Replace, true);
                }
            }
            Id::ClearRecent => {
                self.settings.recent.clear();
                self.settings_dirty = true;
                self.save_settings();
                self.relayout();
            }
            Id::SettingsOpen => self.toggle_sheet(SheetKind::Settings),
            Id::BannerInstall => {
                if self.updater.is_some() {
                    self.start_update_install();
                } else {
                    // The development aid's banner: there is nothing to install.
                    self.update_error = Some("A development instance does not install updates.".into());
                    self.relayout();
                }
            }
            Id::BannerLater => {
                self.update_later = self.banner.as_ref().map(|b| b.version.clone());
                self.relayout();
            }
            Id::BannerNotes => {
                if let Some(url) = self
                    .updater
                    .as_ref()
                    .and_then(|u| u.last())
                    .and_then(|r| r.release_url.clone())
                {
                    crate::platform::open_url(&url);
                }
            }
            Id::FlyBack => self.set_flyout_page(Page::Main),
            Id::FlyRow(i) => {
                let action = self
                    .ix
                    .flyout
                    .as_ref()
                    .and_then(|f| f.rows.get(i as usize))
                    .filter(|r| r.enabled)
                    .map(|r| r.action);
                if let Some(a) = action {
                    self.flyout_action(a);
                }
            }
            Id::SheetClose => {
                self.ix.sheet = None;
                self.relayout();
            }
            Id::SheetRow(i) => match self.ix.sheet.as_ref().map(|s| s.kind) {
                Some(SheetKind::Queue) => {
                    self.leave_current();
                    if let Some(p) = self.player.as_mut() {
                        p.play_index(i as usize);
                    }
                }
                Some(SheetKind::Settings) => {
                    let key = match self.settings_rows.get(i as usize) {
                        Some(SettingRow::Toggle { key, .. })
                        | Some(SettingRow::Choice { key, .. })
                        | Some(SettingRow::Button { key, .. }) => *key,
                        _ => SettingKey::None,
                    };
                    self.setting_action(key);
                }
                None => {}
            },
            Id::SheetRemove(i) => {
                // Removed while it plays, the item is left for the next one.
                if self.state.queue_pos == Some(i as usize) {
                    self.leave_current();
                }
                if let Some(p) = self.player.as_mut() {
                    p.command(&["playlist-remove", &i.to_string()]);
                }
            }
            Id::QueueLoop => {
                let next = match self.state.loop_mode {
                    LoopMode::Off => LoopMode::All,
                    LoopMode::All => LoopMode::One,
                    LoopMode::One => LoopMode::Off,
                };
                self.flyout_action(Action::Loop(next));
            }
            Id::QueueShuffle => self.flyout_action(Action::Shuffle),
            Id::QueueClear => {
                if let Some(p) = self.player.as_mut() {
                    p.command(&["playlist-clear"]);
                }
            }
            Id::ToastAction => {
                if let Some(Toast {
                    action: Some((_, ToastAction::StartOver)),
                    ..
                }) = self.ix.toast.take()
                {
                    if let Some(p) = self.player.as_mut() {
                        p.seek_absolute(0.0, true);
                    }
                }
                self.relayout();
            }
        }
    }

    fn on_dblclick(&mut self, x: f32, y: f32) {
        if self.hit(x, y).is_some() || self.inside_panel(x, y) || self.in_bars(y) {
            return;
        }
        if self.mode == Mode::Mini {
            self.set_mode(Mode::Normal);
            return;
        }
        if !self.has_media() {
            return;
        }
        // Undo the first click's play/pause, then toggle fullscreen.
        if self.dbl_pending_pause
            && self
                .last_click
                .map(|t| t.elapsed() < Duration::from_millis(800))
                .unwrap_or(false)
        {
            self.dbl_pending_pause = false;
            self.run(Cmd::TogglePause);
            self.ix.center = None;
        }
        self.run(Cmd::ToggleFullscreen);
    }

    fn on_wheel(&mut self, delta: i16, horizontal: bool, shift: bool) {
        let steps = delta as f64 / 120.0;
        let (x, y) = self.ix.pointer;
        let px48 = self.px(48.0);
        if let Some(mut f) = self.ix.flyout.take_if(|f| crate::gfx::contains(&f.rect, x, y)) {
            // A menu moves by whole rows, two for each notch; its wheel never reaches the volume.
            f.wheel -= steps as f32 * 2.0;
            let rows = f.wheel.trunc();
            f.wheel -= rows;
            let c = ctx!(self);
            let from = views::flyout_shown(&c, &f).start;
            f.scroll = from.saturating_add_signed(rows as isize);
            f.scroll = views::flyout_shown(&c, &f).start;
            let moved = f.scroll != from;
            self.ix.flyout = Some(f);
            if moved {
                self.scrolled();
            }
            return;
        }
        if let Some(s) = &self.ix.sheet {
            if crate::gfx::contains(&s.rect, x, y) {
                // Only the sheet moves, and only when it can: at its ends the wheel does nothing at all (it used to
                // lay out and repaint the whole interface on every notch there).
                let to = {
                    let c = ctx!(self);
                    (s.scroll - steps as f32 * px48).clamp(0.0, views::sheet_max_scroll(&c, s))
                };
                if (to - s.scroll).abs() >= 0.5 {
                    if let Some(s) = self.ix.sheet.as_mut() {
                        s.scroll = to;
                    }
                    self.scrolled();
                }
                return;
            }
        }
        // The photo view: the wheel zooms about the pointer, a quarter per notch (plans/05-photos.md §1).
        if self.photo.is_some() {
            if !horizontal && self.ix.flyout.is_none() {
                self.photo_zoom(1.25f32.powf(steps as f32), Some((x, y)));
            }
            return;
        }
        if horizontal {
            self.run(Cmd::SeekBy(steps * 5.0));
        } else if shift {
            self.run(Cmd::SeekBy(-steps * 5.0));
        } else {
            self.run(Cmd::VolumeBy(steps * 5.0));
        }
    }

    /// The rows of the open menu or sheet moved: they are laid out where they are now, and another one may be under the
    /// pointer.
    fn scrolled(&mut self) {
        let c = ctx!(self);
        self.controls = views::layout(&c);
        self.layers.flyout.dirty = true;
        self.layers.sheet.dirty = true;
        if self.ix.pointer_in_window {
            let under = self.hit(self.ix.pointer.0, self.ix.pointer.1);
            self.set_hover(under);
        }
    }

    fn on_key(&mut self, vk: u16) -> bool {
        // SAFETY: plain key-state queries.
        let (ctrl, shift) = unsafe {
            (
                GetKeyState(VK_CONTROL.0 as i32) < 0,
                GetKeyState(VK_SHIFT.0 as i32) < 0,
            )
        };
        self.key(vk, ctrl, shift)
    }

    /// The control that shows the focus ring: only this one takes Space and Enter. The ring goes when the mouse moves and
    /// comes back with Tab; a press of the mouse ends the focus.
    fn focus_shown(&self) -> Option<Id> {
        let id = self.ix.focus.filter(|_| self.ix.keyboard_used)?;
        let there = self.controls.iter().any(|c| c.id == id && c.enabled);
        there.then_some(id)
    }

    fn key(&mut self, vk: u16, ctrl: bool, shift: bool) -> bool {
        let repeat = std::mem::take(&mut self.key_repeat);
        let k = VIRTUAL_KEY(vk);
        if k == VK_TAB {
            self.move_focus(!shift);
            return true;
        }
        if let Some(id) = self
            .focus_shown()
            .filter(|_| (k == VK_SPACE || k == VK_RETURN) && !ctrl)
        {
            if !repeat {
                self.activate(id);
            }
            return true;
        }
        if !ctrl && !shift && (self.ix.flyout.is_some() || self.ix.sheet.is_some()) {
            if matches!(k, VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_HOME | VK_END) {
                self.move_row(k);
                return true;
            }
            // The queue's remove button shows for the pointer only.
            let queue = self.ix.sheet.as_ref().is_some_and(|s| s.kind == SheetKind::Queue);
            if let (VK_DELETE, true, Some(Id::SheetRow(i))) = (k, queue, self.focus_shown()) {
                if !repeat {
                    self.activate(Id::SheetRemove(i));
                }
                return true;
            }
        }
        // The photo view's keys (plans/05-photos.md §1, §3.5); the rest fall through, and media-only commands are
        // ignored there (`run`).
        if let Some(v) = self.photo.as_ref().filter(|_| !ctrl) {
            let zoomed = v.zoom.is_some();
            let slideshow = v.slideshow;
            let is = |c: u8| vk == c as u16;
            // Zoomed in, the arrows pan by a tenth of the window; Page Up/Down still move through the photos.
            if zoomed && matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) {
                let (dx, dy) = (self.size.0 as f32 / 10.0, self.size.1 as f32 / 10.0);
                let (x, y) = match k {
                    VK_LEFT => (dx, 0.0),
                    VK_RIGHT => (-dx, 0.0),
                    VK_UP => (0.0, dy),
                    _ => (0.0, -dy),
                };
                self.photo_pan(x, y);
                return true;
            }
            let by = match k {
                VK_LEFT | VK_PRIOR | VK_MEDIA_PREV_TRACK => Some(-1),
                VK_RIGHT | VK_NEXT | VK_MEDIA_NEXT_TRACK => Some(1),
                VK_HOME => Some(i64::MIN),
                VK_END => Some(i64::MAX),
                _ => None,
            };
            if let Some(by) = by {
                self.photo_slideshow(false);
                self.photo_key(by, repeat);
                return true;
            }
            let handled = match k {
                VK_OEM_PLUS | VK_ADD => {
                    self.photo_zoom(1.25, None);
                    true
                }
                VK_OEM_MINUS | VK_SUBTRACT => {
                    self.photo_zoom(0.8, None);
                    true
                }
                // The rest acts once, however long the key is held.
                _ if repeat => false,
                VK_NUMPAD0 => {
                    self.photo_zoom_to(None);
                    true
                }
                VK_NUMPAD1 => {
                    self.photo_zoom_to(Some(1.0));
                    true
                }
                _ if is(b'0') => {
                    self.photo_zoom_to(None);
                    true
                }
                _ if is(b'1') => {
                    self.photo_zoom_to(Some(1.0));
                    true
                }
                _ if is(b'R') => {
                    self.photo_rotate(if shift { -1 } else { 1 });
                    true
                }
                _ if is(b'S') => {
                    self.photo_slideshow(!slideshow);
                    true
                }
                VK_SPACE | VK_MEDIA_PLAY_PAUSE => {
                    self.photo_slideshow(!slideshow);
                    true
                }
                VK_ESCAPE if slideshow => {
                    // Stops the slideshow and, below, leaves full screen too: one press ends the show.
                    self.photo_slideshow(false);
                    false
                }
                // Everything else as anywhere (full screen, Settings, Open); media-only commands do nothing here.
                _ => false,
            };
            if handled {
                return true;
            }
        }
        let letter = |c: u8| vk == c as u16;
        let cmd = if ctrl {
            match k {
                _ if letter(b'O') => Cmd::Open { folder: shift },
                _ if letter(b'L') => Cmd::Sheet(SheetKind::Queue),
                _ if letter(b'M') => Cmd::ToggleMini,
                _ if letter(b'T') => Cmd::ToggleOnTop,
                _ if letter(b'S') => Cmd::Screenshot,
                _ if letter(b'C') => Cmd::CopyPicture,
                _ if letter(b'W') || letter(b'Q') => Cmd::Close,
                VK_OEM_COMMA => Cmd::Sheet(SheetKind::Settings),
                _ => return false,
            }
        } else {
            match k {
                VK_SPACE | VK_MEDIA_PLAY_PAUSE => Cmd::TogglePause,
                _ if letter(b'K') => Cmd::TogglePause,
                VK_LEFT if shift => Cmd::Chapter(-1),
                VK_RIGHT if shift => Cmd::Chapter(1),
                VK_LEFT => Cmd::SeekBy(-5.0),
                VK_RIGHT => Cmd::SeekBy(5.0),
                _ if letter(b'J') => Cmd::SeekBy(-10.0),
                _ if letter(b'L') => Cmd::SeekBy(30.0),
                VK_OEM_COMMA => Cmd::Frame(false),
                VK_OEM_PERIOD => Cmd::Frame(true),
                VK_HOME => Cmd::SeekTo(0.0, true),
                VK_END => Cmd::SeekEnd,
                _ if (b'0' as u16..=b'9' as u16).contains(&vk) => {
                    Cmd::SeekPercent((vk - b'0' as u16) as f64 * 10.0)
                }
                _ if (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&vk) => {
                    Cmd::SeekPercent((vk - VK_NUMPAD0.0) as f64 * 10.0)
                }
                VK_UP => Cmd::VolumeBy(5.0),
                VK_DOWN => Cmd::VolumeBy(-5.0),
                _ if letter(b'M') => Cmd::ToggleMute,
                VK_OEM_4 => Cmd::SpeedStep(-1),
                VK_OEM_6 => Cmd::SpeedStep(1),
                VK_BACK => Cmd::SpeedReset,
                VK_NEXT | VK_MEDIA_NEXT_TRACK => Cmd::Next,
                _ if letter(b'N') => Cmd::Next,
                VK_PRIOR | VK_MEDIA_PREV_TRACK => Cmd::Prev,
                _ if letter(b'P') => Cmd::Prev,
                VK_F11 => Cmd::ToggleFullscreen,
                _ if letter(b'F') => Cmd::ToggleFullscreen,
                VK_ESCAPE => Cmd::Escape,
                _ if letter(b'C') => Cmd::ToggleSubs,
                _ if letter(b'V') => Cmd::CycleSub,
                _ if letter(b'A') => Cmd::CycleAudio,
                _ if letter(b'Q') => Cmd::Sheet(SheetKind::Queue),
                VK_APPS => {
                    if self.has_media() && !repeat {
                        let (w, h) = (self.size.0 as f32 / 2.0, self.size.1 as f32 / 2.0);
                        self.open_flyout(self.context_menu(), Some((w, h)));
                    }
                    return true;
                }
                _ => return false,
            }
        };
        if !repeat || cmd.runs_on() {
            self.run(cmd);
        }
        true
    }

    /// What the keyboard goes through: everything in an open menu or sheet, in view or scrolled out of it; else the
    /// controls that show.
    fn focus_order(&self) -> Vec<Id> {
        if let Some(f) = &self.ix.flyout {
            let back = (!f.title.is_empty()).then_some(Id::FlyBack);
            let rows = (0..f.rows.len()).filter(|&i| f.rows[i].enabled);
            return back
                .into_iter()
                .chain(rows.map(|i| Id::FlyRow(i as u32)))
                .collect();
        }
        if let Some(s) = &self.ix.sheet {
            let (rows, foot): (Vec<usize>, &[Id]) = match s.kind {
                SheetKind::Queue => (
                    (0..self.state.queue.len()).collect(),
                    &[Id::QueueLoop, Id::QueueShuffle, Id::QueueClear],
                ),
                SheetKind::Settings => (
                    (0..self.settings_rows.len())
                        .filter(|&i| self.settings_rows[i].works())
                        .collect(),
                    &[],
                ),
            };
            return std::iter::once(Id::SheetClose)
                .chain(rows.into_iter().map(|i| Id::SheetRow(i as u32)))
                .chain(foot.iter().copied())
                .collect();
        }
        let shows = |c: &&Control| c.enabled && !matches!(c.layer, LayerId::Flyout | LayerId::Sheet);
        self.controls.iter().filter(shows).map(|c| c.id).collect()
    }

    /// Up, Down, Page Up, Page Down, Home and End in an open menu or sheet. A menu goes round; a list stops at its ends.
    fn move_row(&mut self, k: VIRTUAL_KEY) {
        let mut rows = self.focus_order();
        rows.retain(|id| matches!(id, Id::FlyBack | Id::FlyRow(_) | Id::SheetRow(_)));
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let menu = self.ix.flyout.is_some();
        let page = {
            let c = ctx!(self);
            match (&self.ix.flyout, &self.ix.sheet) {
                (Some(f), _) => views::flyout_shown(&c, f).len(),
                (None, Some(s)) => {
                    let body = views::sheet_body(&c, s);
                    ((body.bottom - body.top) / self.px(44.0)) as usize
                }
                _ => 1,
            }
        };
        let page = page.saturating_sub(1).max(1);
        let at = self.ix.focus.and_then(|f| rows.iter().position(|x| *x == f));
        let next = match (k, at) {
            (VK_HOME, _) => 0,
            (VK_END, _) => last,
            (VK_UP, None) if menu => last,
            // The queue is taken up at the item that plays.
            (_, None) if !menu => self
                .state
                .queue_pos
                .filter(|_| self.ix.sheet.as_ref().is_some_and(|s| s.kind == SheetKind::Queue))
                .unwrap_or(0)
                .min(last),
            (_, None) => 0,
            (VK_UP, Some(0)) if menu => last,
            (VK_DOWN, Some(i)) if menu && i == last => 0,
            (VK_UP, Some(i)) => i.saturating_sub(1),
            (VK_PRIOR, Some(i)) => i.saturating_sub(page),
            (VK_NEXT, Some(i)) => (i + page).min(last),
            (_, Some(i)) => (i + 1).min(last),
        };
        self.focus_on(rows[next]);
    }

    /// Gives a control the keyboard's focus and its ring; a row of a menu or sheet comes into view for it.
    fn focus_on(&mut self, id: Id) {
        self.ix.focus = Some(id);
        self.ix.keyboard_used = true;
        self.ix.last_activity = Instant::now();
        let c = ctx!(self);
        let flyout = match (id, &self.ix.flyout) {
            (Id::FlyRow(i), Some(f)) => Some(views::flyout_scroll_to(&c, f, i as usize)),
            _ => None,
        };
        let sheet = match (id, &self.ix.sheet) {
            (Id::SheetRow(i), Some(s)) => {
                Some(views::sheet_scroll_to(&c, s, i as usize).clamp(0.0, views::sheet_max_scroll(&c, s)))
            }
            _ => None,
        };
        let mut moved = false;
        if let (Some(f), Some(to)) = (self.ix.flyout.as_mut(), flyout) {
            moved = std::mem::replace(&mut f.scroll, to) != to;
        }
        if let (Some(s), Some(to)) = (self.ix.sheet.as_mut(), sheet) {
            moved = (std::mem::replace(&mut s.scroll, to) - to).abs() >= 0.5;
        }
        if moved {
            self.scrolled();
            // The row that came under the resting pointer is not what the user is at.
            self.end_tooltip();
        }
        self.mark_ui();
        self.update_bars();
    }

    fn move_focus(&mut self, forward: bool) {
        let ids = self.focus_order();
        if ids.is_empty() {
            return;
        }
        let i = self.ix.focus.and_then(|f| ids.iter().position(|x| *x == f));
        let next = match (i, forward) {
            (None, true) => 0,
            (None, false) => ids.len() - 1,
            (Some(i), true) => (i + 1) % ids.len(),
            (Some(i), false) => (i + ids.len() - 1) % ids.len(),
        };
        self.focus_on(ids[next]);
    }

    fn on_drop(&mut self, hdrop: HDROP) {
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
        // SAFETY: plain key-state query.
        let append = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        self.dropped(files, append);
    }

    fn dropped(&mut self, files: Vec<String>, append: bool) {
        self.ix.drop_hover = None;
        self.open(
            files,
            if append {
                OpenMode::Append
            } else {
                OpenMode::Replace
            },
        );
    }

    // ───────────────────────── window messages ─────────────────────────

    fn message(&mut self, msg_id: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let press = matches!(
            msg_id,
            WM_LBUTTONDOWN
                | WM_LBUTTONDBLCLK
                | WM_RBUTTONDOWN
                | WM_MBUTTONDOWN
                | WM_XBUTTONDOWN
                | WM_NCLBUTTONDOWN
                | WM_NCRBUTTONDOWN
        );
        if press {
            self.end_tooltip();
            if self.ix.focus.take().is_some() {
                self.ix.keyboard_used = false;
                self.mark_ui();
                self.flush();
            }
        }
        match msg_id {
            WM_NCCALCSIZE => frame::nccalcsize(self.hwnd, wp, lp),
            WM_NCHITTEST => frame::nchittest(self.hwnd, wp, lp),
            WM_NCMOUSEMOVE => {
                let id = hit_code_id(wp.0 as u32);
                // Off-screen test instances: the real cursor is elsewhere, so a leave would come at once.
                if id.is_some() && !self.offscreen {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE | TME_NONCLIENT,
                        hwndTrack: self.hwnd,
                        dwHoverTime: 0,
                    };
                    // SAFETY: tracking non-client leave for our own window.
                    let _ = unsafe { TrackMouseEvent(&mut tme) };
                }
                self.ix.last_activity = Instant::now();
                self.set_hover(id);
                self.update_bars();
                self.flush();
                id.map(|_| LRESULT(0))
            }
            WM_NCMOUSELEAVE => {
                if matches!(
                    self.ix.hover,
                    Some(Id::Minimize) | Some(Id::Maximize) | Some(Id::Close)
                ) {
                    self.set_hover(None);
                    self.ix.pressed = None;
                    self.flush();
                }
                None
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => match hit_code_id(wp.0 as u32) {
                Some(id) => {
                    self.ix.pressed = Some(id);
                    self.mark_ui();
                    self.flush();
                    Some(LRESULT(0))
                }
                None => None,
            },
            WM_NCLBUTTONUP => {
                let id = hit_code_id(wp.0 as u32);
                let pressed = self.ix.pressed.take();
                if let (Some(a), Some(b)) = (id, pressed) {
                    if a == b {
                        self.activate(a);
                    }
                }
                self.mark_ui();
                self.flush();
                id.map(|_| LRESULT(0))
            }
            WM_SIZE => {
                let (w, h) = (
                    win::loword(lp.0 as usize) as u32,
                    win::hiword(lp.0 as usize) as u32,
                );
                let minimized = wp.0 as u32 == SIZE_MINIMIZED;
                self.minimized = minimized;
                self.sync_shell();
                self.sync_position_timer();
                if !self.offscreen {
                    self.maximized = wp.0 as u32 == SIZE_MAXIMIZED;
                }
                self.sync_video_hidden();
                if !minimized && w > 0 && h > 0 {
                    self.size = (w, h);
                    self.place_layers();
                    self.relayout();
                    // The photo view: placed for the new size at once, decoded for it after.
                    if self.photo.is_some() {
                        self.show_photo();
                        self.photo_requests();
                    }
                    self.flush();
                }
                Some(LRESULT(0))
            }
            msg::RELAYOUT => {
                let size = win::client_size(self.hwnd);
                if size.0 > 0 && size.1 > 0 {
                    self.size = size;
                    self.place_layers();
                    self.relayout();
                    self.flush();
                }
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                self.m = Metrics::new(win::dev_dpi().unwrap_or(win::hiword(wp.0) as u32));
                if let Ok(f) = Fonts::new(&self.gfx, &self.m) {
                    self.fonts = f;
                }
                self.update_frame_info();
                if win::is_placing() {
                    // Full screen, the mini player or the way back put the window onto a monitor with another scale: it
                    // has the size it should have there, and only what is drawn in it is laid out anew.
                    self.place_layers();
                    self.relayout();
                    self.flush();
                    return Some(LRESULT(0));
                }
                // SAFETY: lParam points at the suggested rectangle for this message.
                let r = unsafe { *(lp.0 as *const RECT) };
                let hwnd = self.hwnd;
                win::defer(move || {
                    // SAFETY: applying the suggested rectangle to our own window.
                    let _ = unsafe {
                        SetWindowPos(
                            hwnd,
                            None,
                            r.left,
                            r.top,
                            r.right - r.left,
                            r.bottom - r.top,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        )
                    };
                });
                Some(LRESULT(0))
            }
            WM_GETMINMAXINFO => {
                // SAFETY: lParam points at the structure for this message.
                let mmi = unsafe { &mut *(lp.0 as *mut MINMAXINFO) };
                let (mw, mh) = if self.mode == Mode::Mini {
                    MINI_MIN
                } else {
                    (480.0, 270.0)
                };
                // The minimum is for the content (plans/02-ui.md §2); the frame comes on top.
                let (mut wr, mut cr) = (RECT::default(), RECT::default());
                // SAFETY: plain queries on our own window.
                unsafe {
                    let _ = GetWindowRect(self.hwnd, &mut wr);
                    let _ = GetClientRect(self.hwnd, &mut cr);
                }
                let fx = ((wr.right - wr.left) - (cr.right - cr.left)).max(0);
                let fy = ((wr.bottom - wr.top) - (cr.bottom - cr.top)).max(0);
                mmi.ptMinTrackSize.x = self.px(mw) as i32 + fx;
                mmi.ptMinTrackSize.y = self.px(mh) as i32 + fy;
                Some(LRESULT(0))
            }
            WM_SIZING if self.mode == Mode::Mini => {
                // Keep the picture's aspect while resizing the mini player.
                // SAFETY: lParam points at the drag rectangle for this message.
                let r = unsafe { &mut *(lp.0 as *mut RECT) };
                win::keep_aspect(r, wp.0 as u32, self.mini_shape);
                Some(LRESULT(1))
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
            WM_SETCURSOR => {
                let in_client = win::loword(lp.0 as usize) as u32 == HTCLIENT;
                self.pointer_shown = !(in_client && self.pointer_hides());
                if !self.pointer_shown {
                    // SAFETY: hiding the cursor over the picture.
                    unsafe { SetCursor(None) };
                    return Some(LRESULT(1));
                }
                None
            }
            WM_MOUSEMOVE if self.paths.dev.is_some() => {
                // Development instances time input to commit (budget B10).
                let t0 = Instant::now();
                let (x, y) = win::point_from_lparam(lp.0);
                self.on_mouse_move(x as f32, y as f32);
                self.flush();
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                if self.interactive() && ms > self.input_worst_ms {
                    self.input_worst_ms = ms;
                }
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                let (x, y) = win::point_from_lparam(lp.0);
                self.on_mouse_move(x as f32, y as f32);
                self.flush();
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                self.ix.pointer_in_window = false;
                self.pointer_shown = true;
                self.set_hover(None);
                if self.mode == Mode::Mini {
                    self.mini_hover = false;
                    self.relayout();
                }
                self.ix.last_activity = Instant::now();
                self.update_bars();
                self.flush();
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (x, y) = win::point_from_lparam(lp.0);
                self.on_lbutton_down(x as f32, y as f32);
                self.update_bars();
                self.flush();
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let (x, y) = win::point_from_lparam(lp.0);
                self.on_lbutton_up(x as f32, y as f32);
                self.update_bars();
                self.flush();
                Some(LRESULT(0))
            }
            WM_LBUTTONDBLCLK => {
                let (x, y) = win::point_from_lparam(lp.0);
                self.on_dblclick(x as f32, y as f32);
                self.flush();
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                let (x, y) = win::point_from_lparam(lp.0);
                if self.has_media() {
                    self.open_flyout(self.context_menu(), Some((x as f32, y as f32)));
                    self.update_bars();
                    self.flush();
                }
                Some(LRESULT(0))
            }
            WM_CONTEXTMENU => {
                if lp.0 == -1 && self.has_media() {
                    let (w, h) = (self.size.0 as f32 / 2.0, self.size.1 as f32 / 2.0);
                    self.open_flyout(self.context_menu(), Some((w, h)));
                    self.flush();
                    return Some(LRESULT(0));
                }
                None
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let delta = win::hiword(wp.0) as i16;
                // The key state comes with the message (MK_SHIFT), not from the keyboard.
                let shift = win::loword(wp.0) & 0x0004 != 0;
                self.on_wheel(delta, msg_id == WM_MOUSEHWHEEL, shift);
                self.flush();
                Some(LRESULT(0))
            }
            WM_XBUTTONUP => {
                let next = win::hiword(wp.0) == 2;
                self.run(if next { Cmd::Next } else { Cmd::Prev });
                self.flush();
                Some(LRESULT(1))
            }
            WM_KEYDOWN => {
                // Bit 30: the key was already down (the keyboard repeating a held key).
                self.key_repeat = (lp.0 >> 30) & 1 == 1;
                let handled = self.on_key(wp.0 as u16);
                self.flush();
                handled.then_some(LRESULT(0))
            }
            // Alt+Enter (bit 29: Alt is down), as in other players; once, however long it is held. Windows gets the key as
            // well: without it, letting Alt go would count as Alt pressed alone and open a menu.
            WM_SYSKEYDOWN if wp.0 as u16 == VK_RETURN.0 && (lp.0 >> 29) & 1 == 1 => {
                if (lp.0 >> 30) & 1 == 0 {
                    self.run(Cmd::ToggleFullscreen);
                    self.flush();
                }
                None
            }
            // Its character: no menu answers to it, so Windows would beep.
            WM_SYSCHAR if wp.0 as u16 == VK_RETURN.0 => Some(LRESULT(0)),
            WM_KEYUP => {
                // A held arrow let go in the photo view: the current photo is decoded sharp.
                let k = VIRTUAL_KEY(wp.0 as u16);
                if self.photo.is_some() && matches!(k, VK_LEFT | VK_RIGHT | VK_PRIOR | VK_NEXT) {
                    self.photo_release();
                    self.flush();
                }
                None
            }
            WM_DROPFILES => {
                self.on_drop(HDROP(wp.0 as *mut _));
                self.flush();
                Some(LRESULT(0))
            }
            WM_TIMER => {
                self.on_timer(wp.0);
                // Asking for the position shows nothing yet.
                if wp.0 != msg::TIMER_POSITION {
                    self.flush();
                }
                Some(LRESULT(0))
            }
            WM_ACTIVATE => {
                if win::loword(wp.0) == 0 && self.ix.flyout.is_some() {
                    self.ix.flyout = None;
                    self.relayout();
                    self.flush();
                }
                None
            }
            msg::ENGINE_READY => {
                self.engine_ready();
                Some(LRESULT(0))
            }
            msg::ENGINE_WAKE => {
                if self.drain_engine() {
                    self.flush();
                }
                Some(LRESULT(0))
            }
            msg::VIDEO => {
                self.video_events();
                self.flush();
                Some(LRESULT(0))
            }
            msg::PHOTO => {
                self.photo_results();
                self.flush();
                Some(LRESULT(0))
            }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
                // High contrast, colours or animation settings may have changed: redraw everything.
                crate::gfx::set_contrast(read_contrast(self.paths.dev.is_some()));
                self.dirty_all = true;
                self.layers.top.dirty = true;
                (self.plain_look, self.art_look) = (None, None);
                self.flush();
                None
            }
            msg::COMMAND => {
                use crate::smtc;
                match wp.0 {
                    smtc::PLAY if self.state.phase == Phase::Ended => self.run(Cmd::TogglePause),
                    smtc::PLAY => {
                        if let Some(p) = self.player.as_mut() {
                            p.set("pause", Node::Flag(false));
                        }
                    }
                    smtc::PAUSE => {
                        if let Some(p) = self.player.as_mut() {
                            p.set("pause", Node::Flag(true));
                        }
                    }
                    smtc::STOP => {
                        if let Some(p) = self.player.as_mut() {
                            p.set("pause", Node::Flag(true));
                            p.seek_absolute(0.0, true);
                        }
                    }
                    smtc::NEXT => self.run(Cmd::Next),
                    smtc::PREVIOUS => self.run(Cmd::Prev),
                    smtc::SEEK => self.run(Cmd::SeekTo(lp.0 as f64 / 1000.0, true)),
                    // The update drill: check, then download and install if newer, as the Settings button does.
                    msg::DEV_UPDATE_NOW if self.paths.dev.is_some() => {
                        self.update_auto_install = true;
                        self.start_update_check();
                    }
                    _ => {}
                }
                self.flush();
                Some(LRESULT(0))
            }
            msg::THUMB => {
                if let Some(img) = self.thumbs.as_ref().and_then(|t| t.take()) {
                    if let Some(i) = self
                        .thumb_asked
                        .iter()
                        .position(|(t, _)| (t - img.time).abs() < 0.001)
                    {
                        let ms = self.thumb_asked[i].1.elapsed().as_secs_f64() * 1000.0;
                        self.thumb_latencies.push(ms);
                        self.thumb_asked.drain(..=i);
                    }
                    self.thumb_img = Some(img);
                    self.layers.tooltip.dirty = true;
                    self.flush();
                }
                Some(LRESULT(0))
            }
            msg::FORWARDED => {
                self.take_forwarded();
                self.flush();
                Some(LRESULT(0))
            }
            msg::RENDERER => {
                self.renderer_ready();
                self.flush();
                Some(LRESULT(0))
            }
            msg::TASK_DONE => {
                if wp.0 == 5 {
                    self.take_answers();
                }
                if wp.0 == 6 {
                    // The media overlay's picture was fetched.
                    if let Some(s) = self.smtc.as_mut() {
                        s.take_thumbnail();
                    }
                }
                if wp.0 == 3 {
                    // An update check finished.
                    if let Some(r) = self.updater.as_ref().and_then(|u| u.last()) {
                        self.update_dot = r.can_download;
                        self.settings.last_update_check = unix_now();
                        self.settings_dirty = true;
                        if std::mem::take(&mut self.update_auto_install) && r.can_download {
                            self.start_update_install();
                        }
                    }
                    self.relayout();
                }
                if wp.0 == 4 {
                    // The installer was downloaded and verified (or not).
                    let r = self
                        .update_result
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .take();
                    match r {
                        Some(Ok(setup)) => {
                            if !self.state.path.is_empty() {
                                crate::updates::write_continue(
                                    &self.paths.updates(),
                                    &crate::updates::Continue {
                                        path: self.state.path.clone(),
                                        position: self.state.position,
                                        paused: self.state.paused,
                                    },
                                );
                            }
                            match self.updater.as_ref().map(|u| u.install(&setup)) {
                                Some(Ok(())) => {
                                    self.for_setup = true;
                                    // SAFETY: posting to our own window: the installer replaces the program.
                                    let _ = unsafe {
                                        PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))
                                    };
                                }
                                Some(Err(e)) => self.update_failed(e),
                                None => self.update_installing = false,
                            }
                        }
                        Some(Err(e)) => self.update_failed(e),
                        None => self.update_installing = false,
                    }
                    self.relayout();
                }
                if wp.0 == 1 && !self.post_started {
                    self.post_started = true;
                    self.ensure_renderer();
                    self.make_taskbar();
                    // One lazy update check on every start, 5 s in, never on the start-up path (plans/03 §8;
                    // every start rather than once a day: DEC-053). A failed check only leaves the dot off.
                    if self.settings.check_updates {
                        self.ensure_updater();
                        if self.updater.is_some() {
                            // SAFETY: a one-shot timer on our own window.
                            unsafe { SetTimer(Some(self.hwnd), msg::TIMER_UPDATE, 5000, None) };
                        }
                    }
                    // The exact Pictures folder (it may be redirected) is only known after the shell loads.
                    if let (None, Some(dir), Some(p)) = (
                        &self.paths.dev,
                        crate::platform::pictures_dir_exact(),
                        self.player.as_mut(),
                    ) {
                        p.set_str("screenshot-dir", &dir.to_string_lossy());
                    }
                }
                self.flush();
                Some(LRESULT(0))
            }
            WM_CLOSE => {
                self.on_close();
                Some(LRESULT(0))
            }
            WM_ENDSESSION if wp.0 != 0 => {
                if lp.0 as u32 & ENDSESSION_CLOSEAPP != 0 {
                    // Windows' Restart Manager, for an installer: the program closes by itself, and the session goes on.
                    self.for_setup = true;
                    self.on_close();
                } else if !self.closing {
                    // Shutting down, restarting or signing out: Windows ends the process soon after this returns. What
                    // closing saves is saved, settings first (a stuck engine must not cost them); the rest stays as it is.
                    self.keep_settings();
                    self.keep_place_now();
                }
                Some(LRESULT(0))
            }
            WM_DESTROY => {
                // SAFETY: ends the message loop.
                unsafe { PostQuitMessage(0) };
                Some(LRESULT(0))
            }
            other if other == taskbar_created_message() => {
                // Also sent again when Explorer restarts: the buttons are made anew.
                self.taskbar_ready = true;
                self.taskbar = None;
                self.make_taskbar();
                Some(LRESULT(0))
            }
            WM_COMMAND if win::hiword(wp.0) as u32 == windows::Win32::UI::Shell::THBN_CLICKED => {
                match win::loword(wp.0) as u32 {
                    crate::taskbar::ID_PREV => self.run(Cmd::Prev),
                    crate::taskbar::ID_PLAY => self.run(Cmd::TogglePause),
                    crate::taskbar::ID_NEXT => self.run(Cmd::Next),
                    _ => {}
                }
                self.flush();
                Some(LRESULT(0))
            }
            other if other == dump_message() => {
                self.dump(wp.0);
                Some(LRESULT(1))
            }
            // Development instances only: a key with its modifiers (bit 0 Ctrl, bit 1 Shift; bit 2: the keyboard repeats
            // it), for mfcheck ui.
            other if other == key_message() && self.paths.dev.is_some() => {
                self.key_repeat = lp.0 & 4 != 0;
                let handled = self.key(wp.0 as u16, lp.0 & 1 != 0, lp.0 & 2 != 0);
                self.flush();
                Some(LRESULT(handled as isize))
            }
            WM_COPYDATA => {
                // SAFETY: the system keeps the block valid for the duration of this message.
                let (kind, text) = unsafe {
                    let cds = &*(lp.0 as *const windows::Win32::System::DataExchange::COPYDATASTRUCT);
                    let n = cds.cbData as usize / 2;
                    let s = if cds.lpData.is_null() || n == 0 {
                        String::new()
                    } else {
                        String::from_utf16_lossy(std::slice::from_raw_parts(cds.lpData as *const u16, n))
                    };
                    (cds.dwData, s)
                };
                let mut lines: Vec<String> = text
                    .split('\0')
                    .filter(|l| !l.is_empty())
                    .map(str::to_string)
                    .collect();
                match kind {
                    COPY_OPEN | COPY_APPEND if !lines.is_empty() => {
                        self.open(
                            lines,
                            if kind == COPY_APPEND {
                                OpenMode::Append
                            } else {
                                OpenMode::Replace
                            },
                        );
                    }
                    COPY_DEV_DROP if self.paths.dev.is_some() && !lines.is_empty() => {
                        let append = lines.remove(0) == "append";
                        self.dropped(lines, append);
                    }
                    COPY_DEV_COMMAND
                        if self.paths.dev.is_some()
                            && lines.first().map(String::as_str) == Some("lose-device") =>
                    {
                        self.video.simulate_device_loss();
                    }
                    _ => return Some(LRESULT(0)),
                }
                self.flush();
                Some(LRESULT(1))
            }
            _ => None,
        }
    }

    fn on_timer(&mut self, id: usize) {
        match id {
            msg::TIMER_POSITION => {
                if let Some(p) = self.player.as_mut() {
                    p.request_position();
                }
            }
            msg::TIMER_HIDE => {
                self.update_bars();
            }
            msg::TIMER_PHOTO_ZOOM => {
                // SAFETY: stopping our own one-shot timer.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_PHOTO_ZOOM) };
                self.photo_requests();
                self.show_photo();
            }
            msg::TIMER_SLIDESHOW => self.slideshow_tick(),
            msg::TIMER_COVER => {
                // SAFETY: stopping our own one-shot timer.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_COVER) };
                // Of a cover it cannot read the engine gives no news either, and asked for it, it gives the picture of the
                // file before. Its decoder knows.
                if let (true, false, Some(p)) =
                    (self.state.has_cover(), self.picture_in, self.player.as_mut())
                {
                    let id = p.request("video-dec-params/w");
                    self.pending_replies
                        .push((id, Reply::CoverWidth(self.state.file_serial)));
                }
            }
            msg::TIMER_OLD_COVER => {
                // SAFETY: stopping our own one-shot timer.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_OLD_COVER) };
                if self.cover_is_old() {
                    self.cover = None;
                    self.relayout();
                }
            }
            msg::TIMER_FIT_MINI => {
                // SAFETY: stopping our own one-shot timer.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_FIT_MINI) };
                self.fit_mini();
            }
            msg::TIMER_PHOTO_STEP => {
                // SAFETY: stopping our own one-shot timer.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_PHOTO_STEP) };
                if self.photo_advance() {
                    self.show_photo();
                    self.photo_moved();
                    self.photo_requests();
                }
            }
            msg::TIMER_DOWNLOAD => {
                // The banner's progress; the timer stops with the download (DEC-055).
                if !self.update_installing {
                    // SAFETY: stopping our own timer.
                    let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_DOWNLOAD) };
                }
                self.relayout();
            }
            msg::TIMER_THUMB => {
                // SAFETY: stopping our own timer.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_THUMB) };
                if self.ix.seek_hover.is_none() {
                    self.drop_thumbs();
                }
            }
            msg::TIMER_LEAVE => {
                // SAFETY: stopping our own timer; the next flush detaches what has finished leaving.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_LEAVE) };
                if let Some(next) = self.leaving.iter().map(|(_, t)| *t).min() {
                    let left = next.saturating_duration_since(Instant::now()).as_millis() as u32;
                    if left > 0 {
                        // SAFETY: a timer on our own window.
                        unsafe { SetTimer(Some(self.hwnd), msg::TIMER_LEAVE, left + 15, None) };
                    }
                }
            }
            msg::TIMER_UPDATE => {
                // SAFETY: stopping our own one-shot timer.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_UPDATE) };
                self.start_update_check();
            }
            msg::TIMER_COALESCE => {
                // SAFETY: stopping our own timer.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_COALESCE) };
                self.flush_burst();
            }
            msg::TIMER_POST_START => {
                // SAFETY: a one-shot timer; stop it and run the deferred start-up work.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_POST_START) };
                // What an update left behind goes now (plans/03 §11).
                crate::updates::remove_downloads(&self.paths);
                // B10's counters start at the first frame (+2 s); if none comes, 4 s from here.
                if self.interactive_from.is_none() {
                    self.interactive_from = Some(Instant::now() + Duration::from_secs(4));
                }
                // The robustness run's test of the panic path (development instances only, plans/03 §12).
                if self.paths.dev.is_some() && std::env::var_os("MEDIAFORM_DEV_PANIC").is_some() {
                    panic!("MEDIAFORM_DEV_PANIC: the panic path, on purpose");
                }
                // SAFETY: posting to our own window.
                let _ = unsafe { PostMessageW(Some(self.hwnd), msg::TASK_DONE, WPARAM(1), LPARAM(0)) };
            }
            msg::TIMER_TOAST => {
                if self
                    .ix
                    .toast
                    .as_ref()
                    .map(|t| Instant::now() >= t.until)
                    .unwrap_or(true)
                {
                    self.ix.toast = None;
                    // SAFETY: stopping our own timer.
                    let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_TOAST) };
                    self.relayout();
                }
            }
            msg::TIMER_SPINNER => {
                self.spinner_phase = (self.spinner_phase + 0.125) % 1.0;
                self.layers.center.dirty = true;
            }
            msg::TIMER_MISC => {
                if self
                    .ix
                    .center
                    .map(|(_, t)| t.elapsed() >= Duration::from_millis(340))
                    .unwrap_or(false)
                {
                    self.ix.center = None;
                    let cv = self.layers.center.visual.clone();
                    self.gfx.set_opacity(&cv, 1.0);
                    self.layers.center.dirty = true;
                }
                // SAFETY: stopping our own timer.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_MISC) };
            }
            msg::TIMER_TOOLTIP => {
                // SAFETY: stopping our own timer.
                let _ = unsafe { KillTimer(Some(self.hwnd), msg::TIMER_TOOLTIP) };
                if let Some(id) = self.ix.hover.filter(|id| *id != Id::Seek) {
                    let tip = |c: &&Control| c.id == id && !c.tip.is_empty() && self.has_tooltip(c.layer);
                    if let Some(c) = self.controls.iter().find(tip) {
                        self.ix.tooltip = Some((id, c.tip.clone(), c.rect));
                        self.layers.tooltip.dirty = true;
                    }
                }
            }
            _ => {}
        }
    }

    /// What closing saves of the window and the settings, whichever way the window ends: the normal window's place, also
    /// from full screen and the mini player, and the mini player's own.
    fn keep_settings(&mut self) {
        if self.mode == Mode::Mini {
            self.keep_mini_place();
        }
        let placement = match &self.saved {
            Some(s) => s.placement,
            None => win::placement(self.hwnd),
        };
        // Off-screen test instances write theirs too, for the tests to read; they never start at it (`run`).
        let n = placement.rcNormalPosition;
        self.settings.placement = Some(Placement {
            left: n.left,
            top: n.top,
            right: n.right,
            bottom: n.bottom,
            maximized: win::is_maximised(&placement),
        });
        self.settings_dirty = true;
        self.save_settings();
    }

    fn on_close(&mut self) {
        // Once: a second WM_CLOSE, or Windows shutting down meanwhile, finds everything saved and the engine gone.
        if std::mem::replace(&mut self.closing, true) {
            return;
        }
        let hwnd = self.hwnd;
        // A file handed over from here on stays with its launch, which waits for this window to give its slot up. One
        // taken in just before, and not opened yet, opens in a new window; not while an installer replaces the program:
        // then it is the first of the recent files.
        let mut taken = std::mem::take(&mut self.burst_open);
        taken.append(&mut self.burst_append);
        taken.extend(crate::instance::refuse().into_iter().flat_map(|f| f.paths));
        if self.for_setup {
            for path in &taken {
                self.settings.add_recent(path);
            }
        }
        self.keep_settings();
        // Hide at once; then stop the video before the engine (render context before core).
        // SAFETY: hiding our own window.
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        // The settings are written. If the engine cannot answer or stop (a read stalled on a slow network share holds
        // its thread), the process ends anyway 2.5 s from here (plans/03-platform-release.md §12, DEC-038).
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(2500));
            mf_core::log::warn("shutdown: the engine did not stop within 2.5 s; ending the process");
            // SAFETY: ending our own process; nothing is left to save.
            unsafe {
                let _ = windows::Win32::System::Threading::TerminateProcess(
                    windows::Win32::System::Threading::GetCurrentProcess(),
                    0,
                );
            }
        });
        self.keep_place_now();
        // Everything is saved: the next launch is an instance of its own while the engine here takes its time to stop.
        crate::instance::give_up();
        if !self.for_setup {
            crate::instance::start_again(&taken);
        }
        self.video.shutdown();
        if let Some(p) = self.player.take() {
            p.blocking_allowed("shutdown", |h| {
                let _ = h.command(&["quit"]);
            });
            drop(p);
        }
        win::defer(move || {
            // SAFETY: destroying our own window after the app state is released.
            let _ = unsafe { DestroyWindow(hwnd) };
        });
    }

    /// Bytes of every interface surface that exists now (budget B11).
    fn surface_bytes(&self) -> u64 {
        let l = &self.layers;
        [
            &l.bg,
            &l.photo,
            &l.art_bg,
            &l.art,
            &l.end_dim,
            &l.end,
            &l.empty,
            &l.top,
            &l.bottom,
            &l.seek,
            &l.mini,
            &l.center,
            &l.toast,
            &l.sheet,
            &l.flyout,
            &l.tooltip,
            &l.drop,
            &l.drop_text,
        ]
        .iter()
        .filter(|x| x.has_surface())
        .map(|x| x.w as u64 * x.h as u64 * 4)
        .sum()
    }

    /// What `sheetrow{i}` means for the open sheet, by index (for mfcheck ui).
    fn sheet_row_labels(&self) -> Vec<String> {
        match self.ix.sheet.as_ref().map(|s| s.kind) {
            Some(SheetKind::Queue) => self.state.queue.iter().map(|q| q.display()).collect(),
            Some(SheetKind::Settings) => self
                .settings_rows
                .iter()
                .map(|r| match r {
                    SettingRow::Section(s) => s.to_string(),
                    SettingRow::Toggle { label, on, .. } => {
                        format!("{label}: {}", if *on { "on" } else { "off" })
                    }
                    SettingRow::Choice { label, value, .. } => format!("{label}: {value}"),
                    SettingRow::Button { label, .. } => label.clone(),
                    SettingRow::Text { text } => text.clone(),
                })
                .collect(),
            None => Vec::new(),
        }
    }

    fn dump(&mut self, seq: usize) {
        if self.paths.dev.is_none() {
            return;
        }
        let mut counters = serde_json::Map::new();
        if let Some(p) = &self.player {
            for name in [
                "frame-drop-count",
                "decoder-frame-drop-count",
                "vo-delayed-frame-count",
                "hwdec-current",
                "time-pos",
                "duration",
                "playlist-count",
                "volume",
                "pause",
                "watch-later-options",
                "current-ao",
                "seekable",
                "partially-seekable",
                "keep-open",
            ] {
                let v = p.blocking_allowed("development dump", |h| h.get_property(name).ok());
                let j = match v {
                    Some(Node::Int64(i)) => serde_json::json!(i),
                    Some(Node::Double(d)) => serde_json::json!(d),
                    Some(Node::String(s)) => serde_json::json!(s),
                    Some(Node::Flag(b)) => serde_json::json!(b),
                    Some(_) => serde_json::json!(
                        p.blocking_allowed("development dump", |h| h.get_property_string(name).ok())
                            .unwrap_or_default()
                    ),
                    None => serde_json::Value::Null,
                };
                counters.insert(name.to_string(), j);
            }
        }
        let bars = self.ix.bars_visible || !self.has_media();
        // The audio view's cover as drawn, in pixels (it keeps the picture's shape).
        let cover_drawn = if self.cover.is_some() {
            let c = ctx!(self);
            let r = views::art_layout(&c).cover;
            Some([(r.right - r.left) as u32, (r.bottom - r.top) as u32])
        } else {
            None
        };
        // The replay card's caption, while it shows (DEC-063).
        let end_card = {
            let c = ctx!(self);
            views::end_card(&c).map(|e| e.text)
        };
        let mut wr = RECT::default();
        // SAFETY: plain queries on our own window.
        let topmost = unsafe {
            let _ = GetWindowRect(self.hwnd, &mut wr);
            GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0
        };
        let (mr, _) = win::monitor_rects(self.hwnd);
        let controls: Vec<_> = self
            .controls
            .iter()
            .map(|c| {
                serde_json::json!({
                    "name": c.id.name(),
                    "x": c.rect.left, "y": c.rect.top, "w": c.rect.right - c.rect.left, "h": c.rect.bottom - c.rect.top,
                    "enabled": c.enabled,
                    "focused": self.focus_shown() == Some(c.id),
                    "visible": !matches!(c.layer, LayerId::Top | LayerId::Bottom) || bars,
                    "layer": format!("{:?}", c.layer),
                })
            })
            .collect();
        if std::env::var("MEDIAFORM_DEV_COMPACT").as_deref() == Ok("1") {
            dev::compact_heaps();
        }
        let body = serde_json::json!({
            "seq": seq,
            "phase": format!("{:?}", self.state.phase),
            "path": self.state.path,
            "title": self.title,
            "paused": self.state.paused,
            "position": self.state.position,
            "duration": self.state.duration,
            "volume": self.state.volume,
            "muted": self.state.muted,
            "speed": self.state.speed,
            "queue": self.state.queue.len(),
            "queue_pos": self.state.queue_pos,
            "aid": self.state.aid,
            "sid": self.state.sid,
            "loop": format!("{:?}", self.state.loop_mode),
            "shuffle": self.state.shuffle,
            "kind": format!("{:?}", self.state.kind),
            "mode": format!("{:?}", self.mode),
            "maximized": self.maximized,
            "on_top": self.settings.always_on_top,
            "bars_visible": self.ix.bars_visible,
            "hover": self.ix.hover.map(|h| h.name()),
            "focus": self.focus_shown().map(|h| h.name()),
            "flyout": self.ix.flyout.as_ref().map(|f| format!("{:?}/{:?}", f.kind, f.page)),
            "flyout_rows": self.ix.flyout.as_ref().map(|f| f.rows.iter().map(|r| r.label.clone()).collect::<Vec<_>>()),
            "sheet": self.ix.sheet.as_ref().map(|s| format!("{:?}", s.kind)),
            "sheet_rows": self.sheet_row_labels(),
            "settings": serde_json::to_value(&self.settings).unwrap_or_default(),
            "sub_pos": self.sub_pos,
            "thumbs_active": self.thumbs.is_some(),
            "flush_count": self.flush_count,
            "flush_worst_ms": self.flush_worst_ms,
            "flush_recent_ms": self.flush_recent,
            "flush_worst_at": self.flush_worst_at,
            "input_worst_ms": self.input_worst_ms,
            "surface_bytes": self.surface_bytes(),
            "cover": self.cover.as_ref().filter(|_| !self.cover_is_old()).map(|c| [c.full.0, c.full.1]),
            "engine_picture_shows": self.engine_picture_shows,
            "picture_size": self.state.picture_size(),
            "cover_drawn": cover_drawn,
            "art_draws": self.art_draws,
            "high_contrast": crate::gfx::contrast().is_some(),
            "private_kb": dev::process_now().2,
            "thumb_time": self.thumb_img.as_ref().map(|t| t.time),
            "thumb_size": self.thumb_img.as_ref().map(|t| [t.w, t.h]),
            "thumb_latencies_ms": self.thumb_latencies,
            "toast": self.ix.toast.as_ref().map(|t| t.text.clone()),
            "toast_cut": self.ix.toast.as_ref().map(|_| views::toast_cut(&ctx!(self))),
            "end_card": end_card,
            "banner": self.banner.as_ref().map(|b| b.version.clone()),
            "tooltip": self.ix.tooltip.as_ref().map(|t| t.1.clone()),
            "failed": self.failed,
            "retry": self.failed.is_some() && self.failed_again,
            "video_frames_presented": self.video.frames(),
            "video_recoveries": self.video.recoveries().0,
            "video_frames_since_recovery": self.video.recoveries().1,
            "photo": self.photo.as_ref().map(|v| serde_json::json!({
                "index": v.index,
                "count": v.list.len(),
                "name": v.path().rsplit(['\\', '/']).next().unwrap_or(""),
                "shown_index": v.shown.map(|s| s.0),
                "shown_quality": v.shown.map(|s| match s.1 {
                    Some(crate::photos::Quality::Full) => "full",
                    Some(crate::photos::Quality::Quick) => "quick",
                    None => "error",
                }),
                "shown_size": v.shown.map(|s| [s.2, s.3]),
                "shown_count": v.shown_count,
                "steps": v.steps,
                "held": v.held,
                "error": v.error(v.index),
                "last_decode_ms": v.last_decode_ms,
                "last_upload_ms": v.last_upload_ms,
                "show_delay_ms": v.show_delay_ms,
                "held_max_gap_ms": v.held_max_gap_ms,
                "first_shown_ms": v.first_shown_ms,
                "zoom": v.zoom.map(|z| (z * 100.0).round()),
                "rotation": v.rotation,
                "pan": [v.pan.0.round(), v.pan.1.round()],
                "slideshow": v.slideshow,
                "cache_mb": v.cache_bytes() as f64 / 1048576.0,
                "layer": [self.layers.photo.w, self.layers.photo.h],
            })),
            "client": [self.size.0, self.size.1],
            "window_rect": [wr.left, wr.top, wr.right - wr.left, wr.bottom - wr.top],
            "monitor_rect": [mr.left, mr.top, mr.right - mr.left, mr.bottom - mr.top],
            "topmost": topmost,
            "topmost_requested": self.settings.always_on_top || self.mode == Mode::Mini,
            "cursor_hidden": self.pointer_hides(),
            "pointer_shown": self.pointer_shown,
            "renderer": self.gfx.has_renderer(),
            "queue_items": self.state.queue.iter().map(|q| q.display()).collect::<Vec<_>>(),
            "dpi": self.m.dpi,
            "controls": controls,
            "counters": counters,
            "recent": self.settings.recent.len(),
        });
        let _ = std::fs::write(
            self.paths.data.join("state.json"),
            serde_json::to_string_pretty(&body).unwrap_or_default(),
        );
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn engine_version() -> String {
    mf_engine::loader::info()
        .map(|i| format!("libmpv, client API {}.{}", i.api_version.0, i.api_version.1))
        .unwrap_or_else(|| "not loaded".into())
}

/// Runs `f` with the app if it is not borrowed (used by deferred work that comes back with a result).
fn with_app(f: impl FnOnce(&mut App)) {
    APP.with(|c| {
        if let Ok(mut slot) = c.try_borrow_mut() {
            if let Some(app) = slot.as_mut() {
                f(app);
            }
        }
    });
}

/// Messages that arrive while the app state is borrowed (sent synchronously by a call a handler made).
fn reentrant(hwnd: HWND, msg_id: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg_id {
        WM_NCCALCSIZE => frame::nccalcsize(hwnd, wp, lp),
        WM_NCHITTEST => frame::nchittest(hwnd, wp, lp),
        WM_SIZE => {
            // SAFETY: posting to our own window.
            let _ = unsafe { PostMessageW(Some(hwnd), msg::RELAYOUT, WPARAM(0), LPARAM(0)) };
            None
        }
        WM_ENDSESSION => {
            // Taken as soon as the handler that runs is done.
            // SAFETY: posting to our own window.
            let _ = unsafe { PostMessageW(Some(hwnd), msg_id, wp, lp) };
            None
        }
        _ => None,
    }
}

extern "system" fn wndproc(hwnd: HWND, msg_id: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = APP.with(|cell| match cell.try_borrow_mut() {
        Ok(mut slot) => match slot.as_mut() {
            Some(app) => app.message(msg_id, wp, lp),
            None => match msg_id {
                WM_NCCALCSIZE => frame::nccalcsize(hwnd, wp, lp),
                WM_NCHITTEST => frame::nchittest(hwnd, wp, lp),
                _ => None,
            },
        },
        Err(_) => reentrant(hwnd, msg_id, wp, lp),
    });
    // SAFETY: default handling for our own window.
    let result = handled.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg_id, wp, lp) });
    win::run_deferred();
    result
}

fn saved_rect(settings: &Settings) -> Option<(RECT, bool)> {
    let p = settings.placement?;
    let r = RECT {
        left: p.left,
        top: p.top,
        right: p.right,
        bottom: p.bottom,
    };
    if r.right - r.left < 200 || r.bottom - r.top < 150 {
        return None;
    }
    // Ignore a position on a monitor that is gone.
    // SAFETY: plain query.
    let mon = unsafe {
        windows::Win32::Graphics::Gdi::MonitorFromRect(
            &r,
            windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONULL,
        )
    };
    if mon.is_invalid() {
        return None;
    }
    Some((r, p.maximized))
}

pub fn run(args: Args) -> i32 {
    dev::mark("run");
    let Args {
        files: arg_files,
        append: arg_append,
        paths,
        settings,
        outcome,
    } = args;
    let args = (arg_files, arg_append);
    // Later launches look for this window: it exists before anything slow (plans/03-platform-release.md §1).
    if settings.single_window {
        crate::instance::create_ipc_window(paths.dev.as_deref());
    }
    // The identity the taskbar and the media overlay use (plans/03-platform-release.md §2).
    let aumid = match &paths.dev {
        Some(n) => mf_win::to_wide(format!("MediaForm.Dev.{n}")),
        None => mf_win::to_wide("MediaForm.App"),
    };
    // SAFETY: a NUL-terminated id for this process.
    let _ =
        unsafe { windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(PCWSTR(aumid.as_ptr())) };
    let _ = paths.ensure();
    mf_core::log::init(&paths.logs());
    mf_core::log::install_panic_hook();
    install_panic_message(&paths);
    crate::gfx::set_contrast(read_contrast(paths.dev.is_some()));
    mf_core::log::info(&format!("MediaForm {} starting", env!("APP_VERSION")));
    // Development instances keep their screenshots in their own data folder, away from the owner's Pictures.
    let screenshots = match &paths.dev {
        Some(_) => paths.data.join("screenshots"),
        None => crate::platform::pictures_dir(),
    };
    let mut cfg = EngineConfig::new(paths.watch_later(), paths.shader_cache(), screenshots);
    settings.engine_config(&mut cfg);
    // Automated runs (off-screen development instances) are silent unless a test asks for sound (DEC-023).
    if paths.dev.is_some()
        && std::env::var("MEDIAFORM_DEV_OFFSCREEN").as_deref() == Ok("1")
        && std::env::var("MEDIAFORM_DEV_AUDIO").as_deref() != Ok("1")
    {
        cfg.extra.push(("ao".to_string(), "null".to_string()));
    }

    // The engine and the video device start while the window is being created.
    let (handle_tx, handle_rx) = mpsc::channel();
    let (ctx_tx, ctx_rx) = mpsc::channel();
    let video = VideoOutput::spawn((1280, 720), handle_rx, ctx_tx);
    let slot: engine::Slot = Arc::new(Mutex::new(None));
    let hwnd_slot = Arc::new(AtomicIsize::new(0));
    // After an update the installer starts MediaForm again; it continues where playback was (plans/03 §8).
    let cont = if args.0.is_empty() {
        crate::updates::take_continue(&paths.updates())
    } else {
        None
    };
    let args = match &cont {
        Some(c) => (vec![c.path.clone()], false),
        None => args,
    };
    // The media the program is started with goes to the engine at once. Everything else opens through `open` as soon as
    // the window exists: photos, subtitles alone, what is added to a queue, and a path that may be a folder, which is
    // looked into off the UI thread (a share that does not answer must not hold the window back, PLAN D8).
    let (given, append) = args;
    let set = Opening::from(given.clone()).sort();
    let has_file =
        !append && !set.media.files.is_empty() && !given.iter().any(|f| filetypes::may_be_folder(f));
    engine::spawn(
        cfg,
        if has_file {
            set.media.files.clone()
        } else {
            Vec::new()
        },
        handle_tx,
        ctx_rx,
        slot.clone(),
        hwnd_slot.clone(),
    );
    dev::mark("threads");

    let offscreen = paths.dev.is_some() && std::env::var("MEDIAFORM_DEV_OFFSCREEN").as_deref() == Ok("1");
    win::set_offscreen(offscreen);
    let saved = if offscreen { None } else { saved_rect(&settings) };
    let (x, y, w, h) = match (offscreen, saved) {
        (true, _) => {
            let (x, y) = win::offscreen_origin();
            (x, y, 1280, 720)
        }
        (false, Some((r, _))) => (r.left, r.top, r.right - r.left, r.bottom - r.top),
        (false, None) => (CW_USEDEFAULT, CW_USEDEFAULT, 1280, 720),
    };
    let ex_style = if offscreen {
        WS_EX_NOREDIRECTIONBITMAP | WS_EX_ACCEPTFILES | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
    } else {
        WS_EX_NOREDIRECTIONBITMAP | WS_EX_ACCEPTFILES
    };
    // SAFETY: standard window creation on the UI thread.
    let hwnd = unsafe {
        let instance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(Some(instance.into()), PCWSTR(std::ptr::without_provenance(1)))
                .unwrap_or_default(),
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
            // No system menu: with the frame extended into the client area (for Mica) the window manager
            // would otherwise draw its own caption buttons behind ours (DEC-015).
            WS_OVERLAPPEDWINDOW & !WS_SYSMENU,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(instance.into()),
            None,
        ) {
            Ok(h) => h,
            Err(_) => return 1,
        }
    };
    dev::mark("created");
    crate::instance::set_main(hwnd);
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
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        DragAcceptFiles(hwnd, true);
        // The frame calculated during creation is the system's (WM_NCCALCSIZE with wParam FALSE); ask for it
        // again so the custom frame applies before the window is first shown.
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    dev::mark("dwm");
    let gfx = match Gfx::new(hwnd) {
        Ok(g) => g,
        Err(e) => {
            mf_core::log::error(&format!("graphics could not start: {e}"));
            return 1;
        }
    };
    dev::mark("gfx");
    let m = Metrics::new(crate::win::dev_dpi().unwrap_or_else(|| win::dpi(hwnd)));
    let Ok(fonts) = Fonts::new(&gfx, &m) else { return 1 };
    dev::mark("fonts");
    let layers = match (|| -> windows::core::Result<Layers> {
        Ok(Layers {
            bg: Layer::new(&gfx)?,
            video: gfx.visual()?,
            photo: Layer::new(&gfx)?,
            art_bg: Layer::new(&gfx)?,
            art: Layer::new(&gfx)?,
            end_dim: Layer::new(&gfx)?,
            end: Layer::new(&gfx)?,
            empty: Layer::new(&gfx)?,
            chrome: gfx.visual()?,
            top_scrim: Layer::new(&gfx)?,
            top: Layer::new(&gfx)?,
            bottom_scrim: Layer::new(&gfx)?,
            bottom: Layer::new(&gfx)?,
            seek: Layer::new(&gfx)?,
            mini: Layer::new(&gfx)?,
            center: Layer::new(&gfx)?,
            toast: Layer::new(&gfx)?,
            sheet: Layer::new(&gfx)?,
            flyout: Layer::new(&gfx)?,
            tooltip: Layer::new(&gfx)?,
            drop: Layer::new(&gfx)?,
            drop_text: Layer::new(&gfx)?,
        })
    })() {
        Ok(l) => l,
        Err(_) => return 1,
    };
    // The chrome container holds the two bars so that they fade together.
    // SAFETY: composition calls on the UI thread.
    unsafe {
        let _ = layers.chrome.AddVisual(&layers.top.visual, true, None);
        let _ = layers
            .chrome
            .AddVisual(&layers.bottom.visual, true, &layers.top.visual);
        let _ = layers
            .chrome
            .AddVisual(&layers.seek.visual, true, &layers.bottom.visual);
        // Each scrim directly behind its bar.
        let _ = layers
            .chrome
            .AddVisual(&layers.top_scrim.visual, false, &layers.top.visual);
        let _ = layers
            .chrome
            .AddVisual(&layers.bottom_scrim.visual, false, &layers.bottom.visual);
    }
    let size = win::client_size(hwnd);
    let mut app = App {
        hwnd,
        gfx,
        m,
        fonts,
        accent: tokens::ACCENT_FALLBACK,
        layers,
        stack: Stack::default(),
        video,
        engine_slot: slot,
        hwnd_slot,
        wake_posted: Arc::new(AtomicBool::new(false)),
        player: None,
        state: PlayerState::new(),
        ix: Interaction::new(),
        controls: Vec::new(),
        settings_rows: Vec::new(),
        mode: Mode::Normal,
        saved: None,
        mini_shape: MINI_SHAPE,
        pointer_shown: true,
        maximized: false,
        size,
        title: String::new(),
        paths,
        settings_base: settings.clone(),
        settings,
        settings_dirty: false,
        pending_open: Opening::default(),
        open_waiting: VecDeque::new(),
        open_asking: None,
        open_asks: 0,
        answers: Arc::new(Mutex::new(Vec::new())),
        asked: has_file.then(|| set.media.files[0].clone()),
        subtitles_for: Vec::new(),
        subtitles_next: VecDeque::new(),
        lists: 0,
        photo_gen: 0,
        user_opened: if has_file {
            set.media.files.iter().map(|f| f.to_lowercase()).collect()
        } else {
            HashSet::new()
        },
        place_written: None,
        left: false,
        closing: false,
        for_setup: false,
        failed: None,
        failed_again: false,
        update_dot: false,
        banner: None,
        update_later: None,
        update_error: None,
        // Development instances only (MEDIAFORM_DEV): the banner without an update, to look at it.
        fake_update: std::env::var_os("MEDIAFORM_DEV").and(std::env::var("MEDIAFORM_DEV_FAKE_UPDATE").ok()),
        update_installing: false,
        update_auto_install: false,
        mini_hover: false,
        cover: None,
        cover_file: 0,
        picture_in: false,
        picture_base: 0,
        cover_asked: false,
        cover_failed: false,
        cover_unreadable: false,
        cover_until: Instant::now(),
        art_look: None,
        art_draws: 0,
        top_look: 0,
        top_maybe: true,
        plain_look: None,
        position_look: views::PositionLook::default(),
        engine_picture_shows: 0,
        pending_replies: Vec::new(),
        position_timer: 0,
        hide_timer: false,
        spinner_phase: 0.0,
        dirty_all: true,
        window_ms: 0.0,
        loadfile_at: None,
        loadfile_after: 0,
        first_frame_logged: !has_file,
        swapchain_attached: false,
        offscreen,
        last_click: None,
        dbl_pending_pause: false,
        post_started: false,
        offscreen_restore: None,
        started_at: Instant::now(),
        created_ticks: crate::instance::process_created(),
        own_files: Vec::new(),
        burst_open: Vec::new(),
        burst_append: Vec::new(),
        burst_anchor: Vec::new(),
        burst_started: None,
        burst_checked: false,
        burst_last: None,
        smtc: None,
        entering: Vec::new(),
        updater: None,
        update_result: Arc::new(Mutex::new(None)),
        pending_continue: None,
        video_resume: None,
        photo: None,
        photo_pool: None,
        photo_upload: false,
        key_repeat: false,
        flush_count: 0,
        flush_worst_ms: 0.0,
        flush_recent: VecDeque::new(),
        flush_worst_at: 0.0,
        input_worst_ms: 0.0,
        interactive_from: None,
        leaving: Vec::new(),
        taskbar: None,
        taskbar_ready: false,
        thumbs: None,
        thumb_img: None,
        thumb_asked: Vec::new(),
        thumb_latencies: Vec::new(),
        sub_pos: 100,
        keep: mf_core::power::Keep::Nothing,
        minimized: false,
        handover_at: None,
        renderer_requested: false,
        renderer_slot: Arc::new(Mutex::new(None)),
    };
    if has_file {
        app.loadfile_at = Some(Instant::now());
        app.keep_subtitles(&set);
    }
    app.state.volume = app.settings.volume;
    app.state.muted = app.settings.muted;
    app.compute_title();
    app.update_frame_info();
    app.place_layers();
    app.relayout();
    // Asked before the first frame, so a folder on a local disk is usually known before anything is drawn.
    if !has_file {
        app.open(
            given.clone(),
            if append {
                OpenMode::Append
            } else {
                OpenMode::Replace
            },
        );
    }
    app.pending_continue = cont;
    if !append && !given.iter().any(|f| filetypes::may_be_folder(f)) {
        // Other files of the same Explorer selection may hand over in the next moment (DEC-043).
        app.own_files = given;
    }
    if outcome == LoadOutcome::SetAside {
        app.toast("Settings could not be read; the defaults are used.");
    }
    app.flush();
    dev::mark("flush");
    let show_max = saved.map(|(_, m)| m).unwrap_or(false);
    let on_top = app.settings.always_on_top;
    APP.with(|c| *c.borrow_mut() = Some(app));
    // SAFETY: showing our own window; the app state is not borrowed.
    unsafe {
        let cmd = if offscreen {
            SW_SHOWNOACTIVATE
        } else if show_max {
            SW_SHOWMAXIMIZED
        } else {
            SW_SHOWNORMAL
        };
        let _ = ShowWindow(hwnd, cmd);
        if on_top {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
    win::run_deferred();
    dev::mark("shown");
    // SAFETY: a one-shot timer: the interface's renderer and start-up work that waits, in case no first
    // frame triggers them earlier.
    unsafe { SetTimer(Some(hwnd), msg::TIMER_POST_START, 600, None) };
    with_app(|app| {
        app.window_ms = dev::process_now().0;
        if !has_file {
            app.ensure_renderer();
        }
        // Hand-overs that arrived while the window was being made.
        app.take_forwarded();
        if app.engine_slot.lock().map(|s| s.is_some()).unwrap_or(false) {
            app.engine_ready();
        }
        app.video_events();
        app.flush();
    });
    win::run_deferred();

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_selection_is_one_set() {
        // How many sets the launches make, taken as `take_forwarded` takes them, in the order they arrived.
        let sets = |launches: &[u64]| {
            let (mut first, mut last, mut sets) = (Some(0), Some(0), 1);
            for t in launches.iter().map(|ms| ms * TICKS_PER_MS) {
                if joins_set(first, last, t) {
                    last = last.max(Some(t));
                } else {
                    (first, last, sets) = (Some(t), Some(t), sets + 1);
                }
            }
            sets
        };
        // Two selections of twenty as they were launched and arrived on a busy PC (ms after the first). Each made
        // several queues of a few files, the last of which played.
        assert_eq!(
            sets(&[
                416, 775, 946, 1144, 1380, 1573, 2244, 1973, 2431, 2892, 2665, 3133, 3342, 3600, 3910, 4142,
                4357, 4551, 4782
            ]),
            1
        );
        assert_eq!(
            sets(&[
                649, 907, 1244, 1669, 2302, 1964, 2559, 2794, 3035, 3371, 3875, 4098, 4436, 4861, 5187, 5537,
                6293, 5838, 6624
            ]),
            1
        );
        // A quiet PC: nineteen within half a second, and one held up. Then a new open, after a pause.
        assert_eq!(sets(&[15, 31, 44, 60, 480, 1400]), 1);
        assert_eq!(sets(&[15, 31, 2600]), 2);
    }
}
