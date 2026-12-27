//! The interface's model (plans/02-ui.md §4–§5): design tokens, metrics, fonts, glyphs, the controls
//! with their rectangles, and the interaction state. Drawing lives in `views.rs`.

use std::time::Instant;

use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_WORD_WRAPPING_WRAP,
    IDWriteTextFormat,
};

use crate::gfx::{Color, Gfx, Rect};

#[allow(dead_code)]
pub mod tokens {
    use crate::gfx::Color;

    pub const TEXT: Color = Color::white(1.0);
    pub const TEXT2: Color = Color::white(0.70);
    pub const TEXT3: Color = Color::white(0.50);
    pub const TEXT_DISABLED: Color = Color::white(0.36);
    pub const FILL_HOVER: Color = Color::white(0.14);
    pub const FILL_PRESSED: Color = Color::white(0.24);
    pub const PLAY_REST: Color = Color::white(0.12);
    pub const PLAY_HOVER: Color = Color::white(0.22);
    pub const PLAY_PRESSED: Color = Color::white(0.32);
    pub const SEEK_TRACK: Color = Color::white(0.30);
    pub const SURFACE: Color = Color::rgb(0x2b, 0x2b, 0x2b).alpha(0.96);
    pub const SURFACE_BORDER: Color = Color::white(0.08);
    pub const SHEET: Color = Color::rgb(0x20, 0x20, 0x20).alpha(0.96);
    pub const CLOSE_HOVER: Color = Color::rgb(0xC4, 0x2B, 0x1C);
    pub const CLOSE_PRESSED: Color = Color::rgb(0xB2, 0x2A, 0x1B);
    pub const ERROR: Color = Color::rgb(0xFF, 0x99, 0xA4);
    pub const ACCENT_FALLBACK: Color = Color::rgb(0x60, 0xCD, 0xFF);
    pub const BLACK_RING: Color = Color::black(0.6);
    pub const MICA_FALLBACK: Color = Color::rgb(0x20, 0x20, 0x20);

    /// Animation timings (ms).
    pub const BARS_IN: u32 = 120;
    pub const BARS_OUT: u32 = 250;
    pub const BARS_IDLE_HIDE: u64 = 1750;
    pub const BARS_LEAVE_HIDE: u64 = 800;
    pub const TOAST_HOLD: u64 = 1200;
    pub const SPINNER_DELAY: u64 = 400;
    pub const TOOLTIP_DELAY: u64 = 500;
}

/// Glyphs of "Segoe Fluent Icons" (same code points in "Segoe MDL2 Assets").
#[allow(dead_code)]
pub mod glyph {
    pub const PLAY: char = '\u{E768}';
    pub const PAUSE: char = '\u{E769}';
    pub const PREV: char = '\u{E892}';
    pub const NEXT: char = '\u{E893}';
    pub const BACK10: char = '\u{ED3C}';
    pub const FWD30: char = '\u{ED3D}';
    pub const VOL: [char; 4] = ['\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}'];
    pub const MUTE: char = '\u{E74F}';
    pub const REPEAT_ALL: char = '\u{E8EE}';
    pub const REPEAT_ONE: char = '\u{E8ED}';
    pub const SHUFFLE: char = '\u{E8B1}';
    pub const MINIMIZE: char = '\u{E921}';
    pub const MAXIMIZE: char = '\u{E922}';
    pub const RESTORE: char = '\u{E923}';
    pub const CLOSE: char = '\u{E8BB}';
    pub const FULLSCREEN: char = '\u{E740}';
    pub const EXIT_FULLSCREEN: char = '\u{E73F}';
    pub const MORE: char = '\u{E712}';
    pub const SETTINGS: char = '\u{E713}';
    pub const QUEUE: char = '\u{EA37}';
    pub const SUBTITLES: char = '\u{E7F0}';
    pub const AUDIO: char = '\u{E8D6}';
    pub const OPEN_FILE: char = '\u{E8E5}';
    pub const OPEN_FOLDER: char = '\u{E8B7}';
    pub const SCREENSHOT: char = '\u{E722}';
    pub const REPLAY: char = '\u{E72C}';
    pub const PIN: char = '\u{E718}';
    pub const MUSIC: char = '\u{EC4F}';
    pub const CHECK: char = '\u{E73E}';
    pub const CHEVRON_LEFT: char = '\u{E76B}';
    pub const CHEVRON_RIGHT: char = '\u{E76C}';
    pub const MINI: char = '\u{E8A7}';
    pub const BACK_TO_WINDOW: char = '\u{E8A7}';
    pub const PLAYING: char = '\u{E768}';
    pub const REMOVE: char = '\u{E711}';
    pub const SPEED: char = '\u{EC4A}';
    pub const ZOOM_OUT: char = '\u{E71F}';
    pub const ZOOM_IN: char = '\u{E8A3}';
    pub const ROTATE: char = '\u{E7AD}';
    pub const SLIDESHOW: char = '\u{E786}';
}

pub struct Metrics {
    pub dpi: u32,
    pub s: f32,
}

impl Metrics {
    pub fn new(dpi: u32) -> Metrics {
        Metrics {
            dpi,
            s: dpi as f32 / 96.0,
        }
    }
    /// Logical pixels to physical pixels, rounded.
    pub fn px(&self, v: f32) -> f32 {
        (v * self.s).round()
    }
}

#[allow(dead_code)]
pub struct Fonts {
    pub caption: IDWriteTextFormat,
    pub body: IDWriteTextFormat,
    pub body_strong: IDWriteTextFormat,
    pub subtitle: IDWriteTextFormat,
    /// As large as `subtitle`, in as many lines as it needs.
    pub message: IDWriteTextFormat,
    pub title: IDWriteTextFormat,
    pub display: IDWriteTextFormat,
    pub icon10: IDWriteTextFormat,
    pub icon16: IDWriteTextFormat,
    pub icon20: IDWriteTextFormat,
    pub icon32: IDWriteTextFormat,
    pub icon64: IDWriteTextFormat,
    pub icon96: IDWriteTextFormat,
}

const TEXT_FONT: &str = "Segoe UI Variable Text";
const TEXT_FONT_FALLBACK: &str = "Segoe UI";
const ICON_FONT: &str = "Segoe Fluent Icons";
const ICON_FONT_FALLBACK: &str = "Segoe MDL2 Assets";

fn family_exists(gfx: &Gfx, name: &str) -> bool {
    use windows::Win32::Graphics::DirectWrite::IDWriteFontCollection;
    let mut coll: Option<IDWriteFontCollection> = None;
    // SAFETY: plain DirectWrite queries with locals.
    unsafe {
        if gfx.dwrite.GetSystemFontCollection(&mut coll, false).is_err() {
            return false;
        }
        let Some(coll) = coll else { return false };
        let w = mf_win::to_wide(name);
        let mut index = 0u32;
        let mut exists = windows::core::BOOL(0);
        coll.FindFamilyName(windows::core::PCWSTR(w.as_ptr()), &mut index, &mut exists)
            .is_ok()
            && exists.as_bool()
    }
}

impl Fonts {
    pub fn new(gfx: &Gfx, m: &Metrics) -> windows::core::Result<Fonts> {
        let text = if family_exists(gfx, TEXT_FONT) {
            TEXT_FONT
        } else {
            TEXT_FONT_FALLBACK
        };
        let icon = if family_exists(gfx, ICON_FONT) {
            ICON_FONT
        } else {
            ICON_FONT_FALLBACK
        };
        let f = |fam: &str, size: f32, w: DWRITE_FONT_WEIGHT| gfx.text_format(fam, m.px(size), w);
        let message = f(text, 15.0, DWRITE_FONT_WEIGHT_NORMAL)?;
        // SAFETY: a property of the format made above.
        unsafe { message.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)? };
        Ok(Fonts {
            caption: f(text, 12.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            body: f(text, 13.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            body_strong: f(text, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            subtitle: f(text, 15.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            message,
            title: f(text, 20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            display: f(text, 28.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            icon10: f(icon, 10.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            icon16: f(icon, 16.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            icon20: f(icon, 20.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            icon32: f(icon, 32.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            icon64: f(icon, 64.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            icon96: f(icon, 96.0, DWRITE_FONT_WEIGHT_NORMAL)?,
        })
    }
}

/// Which composition layer a control lives on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LayerId {
    Top,
    Bottom,
    Empty,
    Toast,
    Flyout,
    Sheet,
    Mini,
    /// The replay card when playback has ended (DEC-063).
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Id {
    Minimize,
    Maximize,
    Close,
    ExitFullscreen,
    Seek,
    VolumeButton,
    Volume,
    Prev,
    Back10,
    PlayPause,
    Fwd30,
    Next,
    Tracks,
    Speed,
    Queue,
    Mini,
    Fullscreen,
    More,
    TimeRight,
    OpenFile,
    Recent(u8),
    ClearRecent,
    OpenAnother,
    /// Try again: the failed file may play now (it was still downloading, in use, or away).
    Retry,
    /// The title row of a menu's page: back to the page before.
    FlyBack,
    FlyRow(u16),
    SheetClose,
    SheetRow(u16),
    SheetRemove(u16),
    QueueLoop,
    QueueShuffle,
    QueueClear,
    MiniPlay,
    MiniPrev,
    MiniNext,
    MiniBack,
    MiniClose,
    MiniSeek,
    ToastAction,
    /// Settings from the empty view.
    SettingsOpen,
    /// The update banner's buttons (DEC-055).
    BannerInstall,
    BannerLater,
    BannerNotes,
    /// The photo bar (plans/05-photos.md §3.5): zoom out, the zoom level (click: fit or actual size), zoom in, turn,
    /// slideshow.
    ZoomOut,
    ZoomLevel,
    ZoomIn,
    Rotate,
    Slideshow,
    /// The Store page of a missing Windows codec, while the current photo needs one (plans/05-photos.md §4).
    CodecLink,
    /// The replay card's buttons (DEC-063): replay (the queue from its start after its last item), and the next item
    /// when playback stopped before the end of the queue.
    EndReplay,
    EndNext,
}

impl Id {
    /// The name tests use to find a control (plans/02-ui.md §5.4).
    pub fn name(&self) -> String {
        match self {
            Id::Recent(i) => format!("recent{i}"),
            Id::FlyRow(i) => format!("flyrow{i}"),
            Id::SheetRow(i) => format!("sheetrow{i}"),
            Id::SheetRemove(i) => format!("sheetremove{i}"),
            other => format!("{other:?}").to_lowercase(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Control {
    pub id: Id,
    pub rect: Rect,
    pub layer: LayerId,
    pub enabled: bool,
    pub tip: String,
}

impl Control {
    pub fn new(id: Id, rect: Rect, layer: LayerId, tip: impl Into<String>) -> Control {
        Control {
            id,
            rect,
            layer,
            enabled: true,
            tip: tip.into(),
        }
    }
    pub fn disabled(mut self, off: bool) -> Control {
        self.enabled = !off;
        self
    }
}

/// A transient message (plans/02-ui.md §6.4).
#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub action: Option<(String, ToastAction)>,
    pub until: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastAction {
    StartOver,
}

/// A row of a flyout (plans/02-ui.md §7.1).
#[derive(Clone, Debug)]
pub struct Row {
    pub label: String,
    pub detail: String,
    pub checked: bool,
    pub chevron: bool,
    pub header: bool,
    pub enabled: bool,
    pub action: Action,
}

impl Row {
    pub fn item(label: impl Into<String>, action: Action) -> Row {
        Row {
            label: label.into(),
            detail: String::new(),
            checked: false,
            chevron: false,
            header: false,
            enabled: true,
            action,
        }
    }
    pub fn header(label: impl Into<String>) -> Row {
        Row {
            header: true,
            enabled: false,
            ..Row::item(label, Action::None)
        }
    }
    pub fn checked(mut self, on: bool) -> Row {
        self.checked = on;
        self
    }
    pub fn detail(mut self, d: impl Into<String>) -> Row {
        self.detail = d.into();
        self
    }
    pub fn chevron(mut self) -> Row {
        self.chevron = true;
        self
    }
    pub fn enabled(mut self, on: bool) -> Row {
        self.enabled = on;
        self
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    None,
    Back,
    Page(Page),
    SetAudio(i64),
    SetSub(Option<i64>),
    /// Photos: a quarter turn right (1) or left (-1); fitted to the window (none) or at this scale; the slideshow on or off.
    Turn(i32),
    Zoom(Option<f32>),
    Slideshow,
    AddSubtitle,
    Speed(f64),
    Loop(mf_core::LoopMode),
    Shuffle,
    Queue,
    OnTop,
    Screenshot,
    CopyPicture,
    ShowInFolder,
    OpenFile,
    OpenFolder,
    Settings,
    Fullscreen,
    Mini,
    PlayPause,
    Next,
    Prev,
    BackToWindow,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Main,
    Speed,
    Loop,
    Tracks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlyoutKind {
    Tracks,
    Speed,
    More,
    Context,
    Mini,
    /// The photo view's menu, from a right-click and from its More button.
    Photo,
}

pub struct Flyout {
    pub kind: FlyoutKind,
    pub page: Page,
    /// Anchor in window pixels: the opening control's rectangle, or a point (zero-size rectangle).
    pub anchor: Rect,
    pub rows: Vec<Row>,
    /// The first row in view: more rows than fit in the window scroll.
    pub scroll: usize,
    /// Turns of the wheel that did not make a whole row yet.
    pub wheel: f32,
    pub rect: Rect,
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetKind {
    Queue,
    Settings,
}

pub struct Sheet {
    pub kind: SheetKind,
    pub scroll: f32,
    pub rect: Rect,
}

/// Rows of the settings sheet (plans/02-ui.md §7.3).
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub enum SettingRow {
    Section(&'static str),
    Toggle {
        label: &'static str,
        key: SettingKey,
        on: bool,
    },
    Choice {
        label: &'static str,
        value: String,
        key: SettingKey,
    },
    Button {
        label: String,
        key: SettingKey,
        primary: bool,
    },
    Text {
        text: String,
    },
}

impl SettingRow {
    /// Whether the row does something; headings and texts do not.
    pub fn works(&self) -> bool {
        !matches!(self, SettingRow::Section(_) | SettingRow::Text { .. })
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKey {
    Hwdec,
    Resume,
    QueueFolder,
    Autoplay,
    SingleWindow,
    AudioDevice,
    SubAuto,
    SubsAutomatic,
    Register,
    Defaults,
    Unregister,
    CheckNow,
    UpdateNow,
    AutoCheck,
    Licences,
    CopyDetails,
    OpenLogs,
    /// The slideshow's seconds per photo: 2, 4, 8, 15 in turn.
    SlideshowInterval,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    /// Seeking; the latest target in seconds.
    Seek(f64),
    Volume,
    MiniSeek(f64),
    /// A press on the picture that may become a window drag.
    Picture {
        x: i32,
        y: i32,
    },
    /// Panning a zoomed photo; the last pointer position.
    Pan {
        x: f32,
        y: f32,
    },
}

/// The interaction state, separate from the player's state.
pub struct Interaction {
    pub hover: Option<Id>,
    pub pressed: Option<Id>,
    pub focus: Option<Id>,
    pub keyboard_used: bool,
    pub drag: Option<Drag>,
    pub bars_visible: bool,
    pub last_activity: Instant,
    pub pointer_in_window: bool,
    pub pointer: (f32, f32),
    pub seek_hover: Option<(f32, f64)>,
    pub toast: Option<Toast>,
    pub center: Option<(char, Instant)>,
    pub spinner_since: Option<Instant>,
    pub flyout: Option<Flyout>,
    pub sheet: Option<Sheet>,
    pub tooltip: Option<(Id, String, Rect)>,
    pub drop_hover: Option<bool>,
}

impl Interaction {
    pub fn new() -> Interaction {
        Interaction {
            hover: None,
            pressed: None,
            focus: None,
            keyboard_used: false,
            drag: None,
            bars_visible: true,
            last_activity: Instant::now(),
            pointer_in_window: false,
            pointer: (0.0, 0.0),
            seek_hover: None,
            toast: None,
            center: None,
            spinner_since: None,
            flyout: None,
            sheet: None,
            tooltip: None,
            drop_hover: None,
        }
    }
}

/// Fill and text colours for a control in its current state.
pub fn button_fill(hover: bool, pressed: bool, enabled: bool) -> Option<Color> {
    // High contrast draws no translucent fills; hover and press show as a ring instead (views::focus_ring).
    if !enabled || crate::gfx::contrast().is_some() {
        None
    } else if pressed {
        Some(tokens::FILL_PRESSED)
    } else if hover {
        Some(tokens::FILL_HOVER)
    } else {
        None
    }
}

pub fn offset(r: &Rect, dx: f32, dy: f32) -> Rect {
    Rect {
        left: r.left + dx,
        top: r.top + dy,
        right: r.right + dx,
        bottom: r.bottom + dy,
    }
}

pub fn width(r: &Rect) -> f32 {
    r.right - r.left
}

pub fn height(r: &Rect) -> f32 {
    r.bottom - r.top
}
