//! Layout and drawing of every interface layer (plans/02-ui.md §6–§10). Control rectangles are in
//! window pixels; each draw function receives its layer's origin and subtracts it.

use mf_core::format;
use mf_core::state::{LoopMode, MediaKind, Phase, PlayerState};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    IDWriteTextFormat,
};

use crate::gfx::{Color, Gfx, Painter, Rect, rect};
use crate::ui::{
    Control, Drag, Flyout, Fonts, Id, Interaction, LayerId, Metrics, Row, SettingRow, Sheet, SheetKind,
    Toast, button_fill, glyph, height, offset, tokens, width,
};

/// Everything the layout and the drawing read.
pub struct Ctx<'a> {
    pub gfx: &'a Gfx,
    pub m: &'a Metrics,
    pub f: &'a Fonts,
    pub st: &'a PlayerState,
    pub ix: &'a Interaction,
    pub controls: &'a [Control],
    pub accent: Color,
    pub w: f32,
    pub h: f32,
    pub fullscreen: bool,
    pub maximized: bool,
    pub mini: bool,
    pub show_remaining: bool,
    pub title: &'a str,
    pub recent: &'a [String],
    pub settings_rows: &'a [SettingRow],
    pub failed: Option<&'a str>,
    /// Trying the failed file again may help: the view offers it.
    pub retry: bool,
    pub has_media: bool,
    pub update_dot: bool,
    /// The update banner under the title bar, while an update is ready and not put off (DEC-055).
    pub banner: Option<&'a Banner>,
    /// The audio view's cover, once taken from the engine (M5.3).
    pub cover: Option<&'a Cover>,
    /// The photo view (plans/05-photos.md): which photo of how many, its zoom and the slideshow.
    pub photo: Option<PhotoInfo>,
}

/// What the photo bar shows.
#[derive(Clone, Copy)]
pub struct PhotoInfo {
    pub index: usize,
    pub count: usize,
    /// The zoom in percent of actual size; `None` while fitted.
    pub zoom: Option<u32>,
    pub slideshow: bool,
    /// The current photo needs a Windows codec from the Store (its link replaces the zoom buttons).
    pub codec_link: bool,
}

/// What the update banner shows (DEC-055): the version, the download's progress once Install now was pressed,
/// the last failure, and whether there are release notes to open.
pub struct Banner {
    pub version: String,
    pub progress: Option<f64>,
    pub error: Option<String>,
    pub notes: bool,
}

/// The banner's strip, in window pixels: under the title bar, on the top layer (which shows and hides with the
/// controls during playback, so it never stays over a film).
pub fn banner_rect(c: &Ctx) -> Rect {
    rect(
        c.px(8.0),
        c.px(TOP_H + 4.0),
        (c.w - c.px(16.0)).max(1.0),
        c.px(44.0),
    )
}

/// Where the window's content may begin: under the title bar, and under the update banner while there is one.
fn content_top(c: &Ctx) -> f32 {
    if c.banner.is_some() {
        banner_rect(c).bottom + c.px(8.0)
    } else {
        c.px(TOP_H)
    }
}

/// A song's cover for the interface: no larger than it can show, and in halves of that down to a size for the backdrop.
/// Each time it is drawn the next larger one is taken, so that it is never reduced by more than half on the way, which
/// smooth scaling does without shimmer.
pub struct Cover {
    /// Width, height and pixels (BGRA with opaque alpha, `w * 4` bytes a row), the largest first.
    sizes: Vec<(u32, u32, Vec<u8>)>,
    /// The size it came in.
    pub full: (u32, u32),
}

impl Cover {
    /// Made on a worker thread: a cover of 3000 × 3000 has 36 MB, and reducing it takes longer than a frame.
    pub fn new((w, h, bgra): (u32, u32, Vec<u8>)) -> Cover {
        // The longer side at most: 40 % of a 4K screen's height is 864, and a large mini player is about as high.
        const LARGEST: u32 = 1024;
        const SMALLEST: u32 = 128;
        let mut sizes = vec![(w, h, bgra)];
        let mut side = LARGEST;
        while side >= SMALLEST {
            let (w, h, px) = &sizes[sizes.len() - 1];
            if (*w).max(*h) > side {
                let (dw, dh) = cover_fit(*w, *h, side as f32);
                let (dw, dh) = (dw as u32, dh as u32);
                sizes.push((dw, dh, scale_bgra(px, *w, *h, dw, dh)));
            }
            side /= 2;
        }
        if w.max(h) > LARGEST {
            sizes.remove(0);
        }
        Cover { sizes, full: (w, h) }
    }

    /// The smallest one that is at least `w` wide, or the largest there is.
    fn at_least(&self, w: u32) -> &(u32, u32, Vec<u8>) {
        let fits = self.sizes.iter().rev().find(|s| s.0 >= w);
        fits.unwrap_or(&self.sizes[0])
    }
}

pub const TOP_H: f32 = 32.0;
pub const TOP_SCRIM: f32 = 96.0;
pub const BOTTOM_H: f32 = 96.0;
pub const BOTTOM_SCRIM: f32 = 168.0;

impl Ctx<'_> {
    fn px(&self, v: f32) -> f32 {
        self.m.px(v)
    }
    fn measure(&self, s: &str, font: &IDWriteTextFormat) -> f32 {
        self.gfx.measure(s, font)
    }
    fn control(&self, id: Id) -> Option<&Control> {
        self.controls.iter().find(|c| c.id == id)
    }
    fn hovered(&self, id: Id) -> bool {
        self.ix.hover == Some(id)
    }
    fn pressed(&self, id: Id) -> bool {
        self.ix.pressed == Some(id) && self.ix.hover == Some(id)
    }
    fn focused(&self, id: Id) -> bool {
        self.ix.keyboard_used && self.ix.focus == Some(id)
    }
}

/// The time shown on the seek bar: the drag target while seeking, else the position.
pub fn shown_position(st: &PlayerState, ix: &Interaction) -> f64 {
    match ix.drag {
        Some(Drag::Seek(t)) | Some(Drag::MiniSeek(t)) => t,
        _ => st.position,
    }
}

fn volume_glyph(st: &PlayerState) -> char {
    if st.muted || st.volume <= 0.0 {
        glyph::MUTE
    } else if st.volume < 34.0 {
        glyph::VOL[1]
    } else if st.volume < 67.0 {
        glyph::VOL[2]
    } else {
        glyph::VOL[3]
    }
}

/// The seek track's rectangle (window pixels) for the current width.
pub fn seek_track(c: &Ctx) -> Rect {
    let bar_top = c.h - c.px(BOTTOM_H);
    let label = c.px(64.0);
    let x0 = c.px(16.0) + label;
    let x1 = c.w - c.px(16.0) - label;
    rect(x0, bar_top + c.px(4.0), (x1 - x0).max(1.0), c.px(32.0))
}

/// The part of the bottom bar that the seek row is drawn in, with room for the focus ring.
pub fn seek_strip(c: &Ctx) -> Rect {
    let (t, room) = (seek_track(c), c.px(2.0));
    rect(0.0, t.top - room, c.w, height(&t) + 2.0 * room)
}

/// What can be seen of the position: the elapsed and the remaining time in seconds, and the bar's end in half pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PositionLook(i64, i64, i32);

pub fn position_look(c: &Ctx) -> PositionLook {
    let (pos, duration) = (shown_position(c.st, c.ix), c.st.duration);
    let part = if duration > 0.0 {
        (pos / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    // The mini player has only its line, as wide as the window.
    let (w, elapsed, left) = if c.mini {
        (c.w, 0, 0)
    } else {
        (
            width(&seek_track(c)),
            pos as i64,
            (duration - pos).max(0.0) as i64,
        )
    };
    PositionLook(elapsed, left, (part * w as f64 * 2.0).round() as i32)
}

/// Seconds at window x on the seek track.
pub fn seek_time_at(c: &Ctx, x: f32) -> f64 {
    let t = seek_track(c);
    let frac = ((x - t.left) / width(&t).max(1.0)).clamp(0.0, 1.0) as f64;
    frac * c.st.duration
}

// ───────────────────────────── layout ─────────────────────────────

pub fn layout(c: &Ctx) -> Vec<Control> {
    let mut v = Vec::new();
    if c.mini {
        layout_mini(c, &mut v);
    } else {
        layout_window(c, &mut v);
    }
    if let Some(f) = &c.ix.flyout {
        layout_flyout(c, f, &mut v);
    }
    if let Some(s) = &c.ix.sheet {
        layout_sheet(c, s, &mut v);
    }
    if let Some(t) = &c.ix.toast {
        if t.action.is_some() {
            let r = toast_rect(c);
            let aw = c.px(96.0);
            v.push(Control::new(
                Id::ToastAction,
                rect(
                    r.right - aw - c.px(6.0),
                    r.top + c.px(4.0),
                    aw,
                    height(&r) - c.px(8.0),
                ),
                LayerId::Toast,
                "",
            ));
        }
    }
    v
}

/// The bars and the view between them.
fn layout_window(c: &Ctx, v: &mut Vec<Control>) {
    // Top bar.
    let bw = c.px(46.0);
    let th = c.px(TOP_H);
    if c.fullscreen {
        v.push(Control::new(
            Id::ExitFullscreen,
            rect(c.w - bw, 0.0, bw, th),
            LayerId::Top,
            "Exit full screen (Esc)",
        ));
    } else {
        v.push(Control::new(
            Id::Minimize,
            rect(c.w - 3.0 * bw, 0.0, bw, th),
            LayerId::Top,
            "Minimize",
        ));
        v.push(Control::new(
            Id::Maximize,
            rect(c.w - 2.0 * bw, 0.0, bw, th),
            LayerId::Top,
            if c.maximized { "Restore" } else { "Maximize" },
        ));
        v.push(Control::new(
            Id::Close,
            rect(c.w - bw, 0.0, bw, th),
            LayerId::Top,
            "Close",
        ));
    }
    if let Some(b) = c.banner {
        layout_banner(c, b, v);
    }
    if c.photo.is_some() {
        layout_photo_bar(c, v);
    } else if c.has_media {
        layout_transport(c, v);
    } else {
        layout_empty(c, v);
    }
    if let Some(e) = end_card(c) {
        let tip = if c.st.queue_finished() {
            "Play the queue again (Space)"
        } else {
            "Replay (Space)"
        };
        v.push(Control::new(Id::EndReplay, e.replay, LayerId::End, tip));
        if let Some((r, _)) = e.next {
            v.push(Control::new(Id::EndNext, r, LayerId::End, "Next (N)"));
        }
    }
}

fn layout_transport(c: &Ctx, v: &mut Vec<Control>) {
    let bar_top = c.h - c.px(BOTTOM_H);
    let seek = seek_track(c);
    let can_seek = c.st.seekable && c.st.duration > 0.0;
    v.push(Control::new(Id::Seek, seek, LayerId::Bottom, "").disabled(!can_seek));
    let label = c.px(64.0);
    v.push(Control::new(
        Id::TimeRight,
        rect(c.w - c.px(16.0) - label, seek.top, label, height(&seek)),
        LayerId::Bottom,
        "Show remaining or total time",
    ));
    let row_top = bar_top + c.px(36.0);
    let b = c.px(40.0);
    let gap = c.px(4.0);
    let y = row_top + (c.px(48.0) - b) / 2.0;
    let margin = c.px(16.0);
    // The first level at which the three groups fit without touching (plans/02-ui.md §6.2, in its order):
    // 0 everything; 1 without back 10 and forward 30; 2 the volume slider folds into its button and speed and the
    // mini player move into "more"; 3 the queue moves there too. Checked by tests/ui/10-narrow.json.
    let level = (0..=3u8)
        .find(|&lv| {
            let left = b + if lv < 2 { gap + c.px(96.0) } else { 0.0 };
            let centre = if lv < 1 {
                4.0 * b + c.px(48.0) + 4.0 * gap
            } else {
                2.0 * b + c.px(48.0) + 2.0 * gap
            };
            let mut right = 3.0 * b + 2.0 * gap;
            if lv < 2 {
                right += b + c.px(48.0) + 2.0 * gap;
            }
            if lv < 3 {
                right += b + gap;
            }
            let cs = (c.w - centre) / 2.0;
            margin + left + c.px(8.0) <= cs && cs + centre + c.px(8.0) <= c.w - margin - right
        })
        .unwrap_or(3);
    // Left: volume.
    let mut x = margin;
    v.push(Control::new(
        Id::VolumeButton,
        rect(x, y, b, b),
        LayerId::Bottom,
        if c.st.muted { "Unmute (M)" } else { "Mute (M)" },
    ));
    x += b + gap;
    if level < 2 {
        v.push(Control::new(
            Id::Volume,
            rect(x, y, c.px(96.0), b),
            LayerId::Bottom,
            "Volume",
        ));
    }
    // Centre.
    let mut centre = vec![(Id::Prev, b, "Previous (P)")];
    if level < 1 {
        centre.push((Id::Back10, b, "Back 10 seconds (J)"));
    }
    centre.push((Id::PlayPause, c.px(48.0), "Play/Pause (Space)"));
    if level < 1 {
        centre.push((Id::Fwd30, b, "Forward 30 seconds (L)"));
    }
    centre.push((Id::Next, b, "Next (N)"));
    let total: f32 = centre.iter().map(|(_, w, _)| *w).sum::<f32>() + gap * (centre.len() as f32 - 1.0);
    let mut cx = ((c.w - total) / 2.0).round();
    let single = c.st.queue.len() <= 1 && c.st.chapters.is_empty();
    for (id, w, tip) in centre {
        let yy = row_top + (c.px(48.0) - w) / 2.0;
        let disabled = matches!(id, Id::Prev | Id::Next) && single;
        let tip = if id == Id::PlayPause && c.st.queue_finished() {
            "Play the queue again (Space)"
        } else if id == Id::PlayPause && c.st.phase == Phase::Ended {
            "Replay (Space)"
        } else {
            tip
        };
        v.push(Control::new(id, rect(cx, yy, w, w), LayerId::Bottom, tip).disabled(disabled));
        cx += w + gap;
    }
    // Right, laid out from the right edge.
    let mut right = vec![
        (Id::More, b, "More options"),
        (Id::Fullscreen, b, "Full screen (F)"),
    ];
    if level < 2 {
        right.push((Id::Mini, b, "Mini player (Ctrl+M)"));
    }
    if level < 3 {
        right.push((Id::Queue, b, "Queue (Q)"));
    }
    if level < 2 {
        right.push((Id::Speed, c.px(48.0), "Speed"));
    }
    right.push((Id::Tracks, b, "Subtitles and audio (C)"));
    let mut rx = c.w - margin;
    for (id, w, tip) in right {
        rx -= w;
        let tip = if id == Id::Fullscreen && c.fullscreen {
            "Exit full screen (F)"
        } else {
            tip
        };
        v.push(Control::new(id, rect(rx, y, w, b), LayerId::Bottom, tip));
        rx -= gap;
    }
}
/// The banner's buttons, from the right: Install now, Later, What's new (the last two give way on a narrow
/// window). None while the update downloads.
fn layout_banner(c: &Ctx, b: &Banner, v: &mut Vec<Control>) {
    if b.progress.is_some() {
        return;
    }
    let r = banner_rect(c);
    let (h, gap) = (c.px(32.0), c.px(8.0));
    let y = r.top + (height(&r) - h) / 2.0;
    let mut x = r.right - c.px(6.0);
    let mut buttons = vec![(
        Id::BannerInstall,
        c.px(104.0),
        "Downloads the signed update, closes MediaForm, installs it and opens it again where you were",
    )];
    if c.w >= c.px(420.0) {
        buttons.push((
            Id::BannerLater,
            c.px(72.0),
            "Hide this until MediaForm starts again",
        ));
    }
    if b.notes && c.w >= c.px(560.0) {
        buttons.push((Id::BannerNotes, c.px(100.0), "The release notes, in your browser"));
    }
    for (id, w, tip) in buttons {
        x -= w;
        v.push(Control::new(id, rect(x, y, w, h), LayerId::Top, tip));
        x -= gap;
    }
}

/// The empty view's buttons row, centred together: Try again when that may help, the main action, and Settings.
fn empty_buttons(c: &Ctx, v: &mut Vec<Control>, main: Id, main_w: f32, y: f32) {
    let gap = c.px(12.0);
    let retry = (c.failed.is_some() && c.retry).then_some((Id::Retry, c.px(112.0), "Try again (Space)"));
    let row = [
        retry,
        Some((main, main_w, "Ctrl+O")),
        Some((Id::SettingsOpen, c.px(112.0), "Settings (Ctrl+,)")),
    ];
    let total = row.iter().flatten().map(|b| b.1 + gap).sum::<f32>() - gap;
    let mut x = ((c.w - total) / 2.0).round();
    for (id, w, tip) in row.into_iter().flatten() {
        v.push(Control::new(id, rect(x, y, w, c.px(36.0)), LayerId::Empty, tip));
        x += w + gap;
    }
}

fn layout_empty(c: &Ctx, v: &mut Vec<Control>) {
    let col_w = c.px(360.0).min(c.w - c.px(48.0));
    let x = ((c.w - col_w) / 2.0).round();
    let mut y = empty_top(c);
    if c.failed.is_some() {
        y = failed_rect(c).bottom + c.px(24.0);
        empty_buttons(c, v, Id::OpenAnother, c.px(180.0), y);
        return;
    }
    y += c.px(64.0 + 16.0 + 28.0 + 20.0);
    empty_buttons(c, v, Id::OpenFile, c.px(140.0), y);
    y += c.px(36.0 + 32.0);
    let shown = recent_shown(c);
    if shown > 0 {
        y += c.px(28.0);
        for (i, path) in c.recent.iter().take(shown).enumerate() {
            let id = Id::Recent(i as u8);
            let tip = cut_tip(c, id, || mf_core::state::file_name(path), col_w - c.px(24.0));
            v.push(Control::new(
                id,
                rect(x, y, col_w, c.px(40.0)),
                LayerId::Empty,
                tip,
            ));
            y += c.px(40.0);
        }
        v.push(Control::new(
            Id::ClearRecent,
            rect(x, y + c.px(4.0), c.px(100.0), c.px(28.0)),
            LayerId::Empty,
            "",
        ));
    }
}

/// How wide the empty view's content is at most: its column, and with a failure its sentence.
pub fn empty_width(failed: bool) -> f32 {
    if failed { 640.0 } else { 440.0 }
}

/// The size of the failed view's sentence, in as many lines as it needs. At least one, also while nothing failed.
fn failed_size(c: &Ctx) -> (f32, f32) {
    let w = c.px(empty_width(true) - 48.0).min(c.w - c.px(48.0)).max(1.0);
    let msg = c.failed.unwrap_or("");
    let h = c.gfx.measure_lines(msg, &c.f.message, w).ceil();
    (w, h.max(c.px(28.0)))
}

fn failed_rect(c: &Ctx) -> Rect {
    let (w, h) = failed_size(c);
    rect(((c.w - w) / 2.0).round(), empty_top(c) + c.px(64.0 + 16.0), w, h)
}

/// The empty view's height from its mark to its last row, with `recent` files, or with the sentence of a failure.
fn empty_height(c: &Ctx, recent: usize) -> f32 {
    let list = if recent == 0 {
        0.0
    } else {
        32.0 + 28.0 + 40.0 * recent as f32 + 32.0
    };
    let more_lines = if c.failed.is_some() {
        failed_size(c).1 - c.px(28.0)
    } else {
        0.0
    };
    c.px(168.0) + c.px(list) + more_lines
}

/// How many recent files fit under the empty view's buttons, up to six: a short window shows fewer, or none.
fn recent_shown(c: &Ctx) -> usize {
    let room = c.h - content_top(c) - c.px(16.0 + 8.0);
    (0..=c.recent.len().min(6))
        .rev()
        .find(|&n| empty_height(c, n) <= room)
        .unwrap_or(0)
}

fn empty_top(c: &Ctx) -> f32 {
    let recent = if c.failed.is_some() { 0 } else { recent_shown(c) };
    let content = if recent == 0 {
        260.0
    } else {
        260.0 + 28.0 + 40.0 * recent as f32 + 36.0
    };
    // In a window too short even for the buttons they come first, and the mark moves up under the title bar.
    let lowest = c.h - empty_height(c, recent) - c.px(8.0);
    ((c.h - c.px(content)) / 2.0)
        .max((content_top(c) + c.px(16.0)).min(lowest))
        .max(content_top(c))
        .round()
}

fn layout_mini(c: &Ctx, v: &mut Vec<Control>) {
    let s = c.px(28.0);
    v.push(Control::new(
        Id::MiniBack,
        rect(c.w - 2.0 * s - c.px(8.0), c.px(6.0), s, s),
        LayerId::Mini,
        "Back to full window",
    ));
    v.push(Control::new(
        Id::MiniClose,
        rect(c.w - s - c.px(6.0), c.px(6.0), s, s),
        LayerId::Mini,
        "Close",
    ));
    let p = c.px(40.0);
    let sm = c.px(32.0);
    let cy = c.h / 2.0;
    v.push(Control::new(
        Id::MiniPlay,
        rect((c.w - p) / 2.0, cy - p / 2.0, p, p),
        LayerId::Mini,
        "Play/Pause",
    ));
    v.push(Control::new(
        Id::MiniPrev,
        rect((c.w - p) / 2.0 - c.px(12.0) - sm, cy - sm / 2.0, sm, sm),
        LayerId::Mini,
        "Previous",
    ));
    v.push(Control::new(
        Id::MiniNext,
        rect((c.w + p) / 2.0 + c.px(12.0), cy - sm / 2.0, sm, sm),
        LayerId::Mini,
        "Next",
    ));
    v.push(
        Control::new(
            Id::MiniSeek,
            rect(0.0, c.h - c.px(16.0), c.w, c.px(16.0)),
            LayerId::Mini,
            "",
        )
        .disabled(!(c.st.seekable && c.st.duration > 0.0)),
    );
}

/// The tooltip of a row whose name is cut: the whole name (plans/02-ui.md §4.2). Worked out for the row under the pointer
/// only.
fn cut_tip(c: &Ctx, id: Id, name: impl FnOnce() -> String, room: f32) -> String {
    let name = if c.hovered(id) {
        name()
    } else {
        return String::new();
    };
    if c.measure(&name, &c.f.body) > room {
        name
    } else {
        String::new()
    }
}

const FLYOUT_ROW: f32 = 36.0;
const FLYOUT_PAD: f32 = 6.0;

/// The rows of a flyout in view. Its title row, if it has one, stays above them.
pub fn flyout_shown(c: &Ctx, f: &Flyout) -> std::ops::Range<usize> {
    let title = usize::from(!f.title.is_empty());
    let fit = ((height(&f.rect) - 2.0 * c.px(FLYOUT_PAD)) / c.px(FLYOUT_ROW)).round() as usize;
    let fit = fit.saturating_sub(title).max(1).min(f.rows.len());
    let first = f.scroll.min(f.rows.len() - fit);
    first..first + fit
}

/// The scroll at which row `i` of a flyout is in view, as near to the present one as that can be. A heading right above
/// it comes along.
pub fn flyout_scroll_to(c: &Ctx, f: &Flyout, i: usize) -> usize {
    let shown = flyout_shown(c, f);
    let headed = i > 0 && f.rows[i - 1].header && shown.len() > 1;
    let top = if headed { i - 1 } else { i };
    if top < shown.start {
        top
    } else if i >= shown.end {
        i + 1 - shown.len()
    } else {
        shown.start
    }
}

/// Row `place` of a flyout's surface, from its top: the title row is the first one if there is a title.
fn flyout_place(c: &Ctx, f: &Flyout, place: usize) -> Rect {
    let (row, pad) = (c.px(FLYOUT_ROW), c.px(FLYOUT_PAD));
    rect(
        f.rect.left + pad,
        f.rect.top + pad + row * place as f32,
        width(&f.rect) - 2.0 * pad,
        row,
    )
}

fn layout_flyout(c: &Ctx, f: &Flyout, v: &mut Vec<Control>) {
    let title = usize::from(!f.title.is_empty());
    if title > 0 {
        v.push(Control::new(
            Id::FlyBack,
            flyout_place(c, f, 0),
            LayerId::Flyout,
            "",
        ));
    }
    for (place, i) in flyout_shown(c, f).enumerate() {
        let row = &f.rows[i];
        if row.header {
            continue;
        }
        let id = Id::FlyRow(i as u16);
        let r = flyout_place(c, f, title + place);
        let tip = cut_tip(c, id, || row.label.clone(), flyout_label_width(c, row, width(&r)));
        v.push(Control::new(id, r, LayerId::Flyout, tip).disabled(!row.enabled));
    }
}

/// The room a row's trailing text takes, and what that and the chevron leave for the label in a row `w` wide.
fn flyout_detail_width(c: &Ctx, row: &Row) -> f32 {
    if row.detail.is_empty() {
        0.0
    } else {
        c.measure(&row.detail, &c.f.caption).ceil() + c.px(4.0)
    }
}

fn flyout_label_width(c: &Ctx, row: &Row, w: f32) -> f32 {
    w - c.px(44.0) - flyout_detail_width(c, row) - if row.chevron { c.px(28.0) } else { 0.0 }
}

/// Positions a flyout of `rows` rows above its anchor (or at a point), inside the window. As many whole rows as fit; more
/// than that scroll.
pub fn place_flyout(c: &Ctx, anchor: Rect, rows: usize, has_title: bool) -> Rect {
    let w = c.px(280.0).min(c.w - c.px(16.0));
    let title = usize::from(has_title);
    let fit = ((c.h - c.px(16.0) - 2.0 * c.px(FLYOUT_PAD)) / c.px(FLYOUT_ROW)) as usize;
    let places = (rows + title).min(fit.max(1 + title));
    let h = c.px(FLYOUT_ROW) * places as f32 + 2.0 * c.px(FLYOUT_PAD);
    let point = width(&anchor) == 0.0 && height(&anchor) == 0.0;
    let (mut x, mut y) = if point {
        (anchor.left, anchor.top)
    } else {
        (anchor.right - w, anchor.top - h - c.px(8.0))
    };
    x = x.clamp(c.px(8.0), (c.w - w - c.px(8.0)).max(c.px(8.0)));
    if y < c.px(8.0) {
        y = if point {
            (c.h - h - c.px(8.0)).max(c.px(8.0))
        } else {
            anchor.bottom + c.px(8.0)
        };
    }
    if y + h > c.h - c.px(8.0) {
        y = (c.h - h - c.px(8.0)).max(c.px(8.0));
    }
    rect(x.round(), y.round(), w, h)
}

pub fn sheet_rect(c: &Ctx) -> Rect {
    let w = c.px(360.0).min(c.w * 0.8);
    let top = if c.fullscreen { 0.0 } else { c.px(TOP_H) };
    rect(c.w - w, top, w, c.h - top)
}

const SHEET_HEADER: f32 = 52.0;
const QUEUE_FOOTER: f32 = 52.0;
const QUEUE_ROW: f32 = 44.0;
const SETTING_ROW: f32 = 40.0;

fn setting_height(c: &Ctx, row: &SettingRow) -> f32 {
    match row {
        SettingRow::Section(_) => c.px(36.0),
        SettingRow::Text { .. } => c.px(32.0),
        _ => c.px(SETTING_ROW),
    }
}

/// The part of a sheet its rows scroll in: under its header and, in the queue, above its footer. A row half under one of
/// them ends there.
pub fn sheet_body(c: &Ctx, s: &Sheet) -> Rect {
    let bottom = match s.kind {
        SheetKind::Queue => s.rect.bottom - c.px(QUEUE_FOOTER),
        SheetKind::Settings => s.rect.bottom,
    };
    Rect {
        top: s.rect.top + c.px(SHEET_HEADER),
        bottom,
        ..s.rect
    }
}

/// The scroll at which row `i` of a sheet is in view, as near to the present one as that can be. The heading and the text
/// above a setting come along when they fit.
pub fn sheet_scroll_to(c: &Ctx, s: &Sheet, i: usize) -> f32 {
    let view = height(&sheet_body(c, s));
    let (top, first, end) = match s.kind {
        SheetKind::Queue => {
            let row = c.px(QUEUE_ROW);
            (row * i as f32, row * i as f32, row * (i + 1) as f32)
        }
        SheetKind::Settings => {
            let rows = c.settings_rows;
            let above = |n: usize| rows.iter().take(n).map(|r| setting_height(c, r)).sum::<f32>();
            let headed = rows[..i.min(rows.len())]
                .iter()
                .rev()
                .take_while(|r| matches!(r, SettingRow::Section(_) | SettingRow::Text { .. }))
                .count();
            (above(i), above(i - headed), above(i + 1))
        }
    };
    let top = if end - first <= view { first } else { top };
    if top < s.scroll {
        top
    } else if end > s.scroll + view {
        end - view
    } else {
        s.scroll
    }
}

fn layout_sheet(c: &Ctx, s: &Sheet, v: &mut Vec<Control>) {
    let r = s.rect;
    v.push(Control::new(
        Id::SheetClose,
        rect(r.right - c.px(48.0), r.top + c.px(6.0), c.px(40.0), c.px(40.0)),
        LayerId::Sheet,
        "Close (Esc)",
    ));
    let body = sheet_body(c, s);
    match s.kind {
        SheetKind::Queue => {
            let rh = c.px(QUEUE_ROW);
            for (i, e) in c.st.queue.iter().enumerate() {
                let y = body.top + rh * i as f32 - s.scroll;
                if y + rh <= body.top || y >= body.bottom {
                    continue;
                }
                let row = rect(r.left + c.px(8.0), y, width(&r) - c.px(16.0), rh);
                let id = Id::SheetRow(i as u16);
                let tip = cut_tip(c, id, || e.display(), queue_name_width(c, width(&row)));
                v.push(Control::new(id, row, LayerId::Sheet, tip));
                if c.hovered(id) || c.hovered(Id::SheetRemove(i as u16)) {
                    v.push(Control::new(
                        Id::SheetRemove(i as u16),
                        rect(row.right - c.px(40.0), y + c.px(2.0), c.px(40.0), rh - c.px(4.0)),
                        LayerId::Sheet,
                        "Remove from queue",
                    ));
                }
            }
            let fy = body.bottom + c.px(8.0);
            let bw = c.px(40.0);
            v.push(Control::new(
                Id::QueueLoop,
                rect(r.left + c.px(12.0), fy, bw, bw),
                LayerId::Sheet,
                "Loop",
            ));
            v.push(Control::new(
                Id::QueueShuffle,
                rect(r.left + c.px(12.0) + bw + c.px(4.0), fy, bw, bw),
                LayerId::Sheet,
                "Shuffle",
            ));
            v.push(Control::new(
                Id::QueueClear,
                rect(r.right - c.px(96.0), fy, c.px(84.0), bw),
                LayerId::Sheet,
                "Keep only what is playing",
            ));
        }
        SheetKind::Settings => {
            let mut y = body.top - s.scroll;
            for (i, row) in c.settings_rows.iter().enumerate() {
                let hgt = setting_height(c, row);
                if row.works() && y + hgt > body.top && y < body.bottom {
                    v.push(Control::new(
                        Id::SheetRow(i as u16),
                        rect(r.left + c.px(8.0), y, width(&r) - c.px(16.0), hgt),
                        LayerId::Sheet,
                        "",
                    ));
                }
                y += hgt;
            }
        }
    }
}

/// The room for a name in a queue row `w` wide: beside its number and its remove button.
fn queue_name_width(c: &Ctx, w: f32) -> f32 {
    w - c.px(96.0)
}

/// How far a sheet scrolls: its content less its height, with room at the end.
pub fn sheet_max_scroll(c: &Ctx, s: &Sheet) -> f32 {
    (sheet_content_height(c, s) - (s.rect.bottom - s.rect.top) + c.px(60.0)).max(0.0)
}

pub fn sheet_content_height(c: &Ctx, s: &Sheet) -> f32 {
    match s.kind {
        SheetKind::Queue => c.px(QUEUE_ROW) * c.st.queue.len() as f32 + c.px(QUEUE_FOOTER),
        SheetKind::Settings => c.settings_rows.iter().map(|r| setting_height(c, r)).sum(),
    }
}

/// The room beside a toast's text for its action.
fn toast_action(c: &Ctx, t: &Toast) -> f32 {
    if t.action.is_some() { c.px(104.0) } else { 0.0 }
}

/// Whether the toast's text does not fit (for the tests: only one wider than the window may be cut).
pub fn toast_cut(c: &Ctx) -> bool {
    c.ix.toast.as_ref().is_some_and(|t| {
        c.measure(&t.text, &c.f.body) > width(&toast_rect(c)) - c.px(40.0) - toast_action(c, t)
    })
}

pub fn toast_rect(c: &Ctx) -> Rect {
    let Some(t) = &c.ix.toast else {
        return rect(0.0, 0.0, 0.0, 0.0);
    };
    let action = toast_action(c, t);
    let w = (c.measure(&t.text, &c.f.body).ceil() + c.px(40.0) + action).min(c.w - c.px(32.0));
    let h = c.px(40.0);
    // Clear of what else is there: the update banner, and the mini player's buttons above and beside its centre.
    let y = if c.mini {
        c.h - h - c.px(12.0)
    } else {
        content_top(c).max(c.px(56.0))
    };
    rect(((c.w - w) / 2.0).round(), y, w, h)
}

// ───────────────────────────── drawing ─────────────────────────────

fn draw_icon_button(
    p: &Painter,
    c: &Ctx,
    ctl: &Control,
    origin: (f32, f32),
    g: char,
    font: &crate::ui::Fonts,
    size: u8,
) {
    let r = offset(&ctl.rect, -origin.0, -origin.1);
    if let Some(fill) = button_fill(c.hovered(ctl.id), c.pressed(ctl.id), ctl.enabled) {
        p.fill_round(r, c.px(4.0), fill);
    }
    let fmt = match size {
        10 => &font.icon10,
        20 => &font.icon20,
        _ => &font.icon16,
    };
    let col = if ctl.enabled {
        tokens::TEXT
    } else {
        tokens::TEXT_DISABLED
    };
    p.icon(g, fmt, r, col);
    focus_ring(p, c, ctl, origin, c.px(4.0));
}

/// The thumb of a list that does not fit: 4 wide along the right of `track`, for the part from `from` to `to` (of 1).
fn draw_thumb(p: &Painter, c: &Ctx, track: Rect, from: f32, to: f32) {
    let shown = (to - from).clamp(0.0, 1.0);
    if shown >= 1.0 {
        return;
    }
    let h = (height(&track) * shown).max(c.px(24.0)).min(height(&track));
    let y = track.top + (height(&track) - h) * (from / (1.0 - shown)).clamp(0.0, 1.0);
    let w = c.px(4.0);
    p.fill_round(rect(track.right - w, y, w, h), w / 2.0, Color::white(0.36));
}

fn focus_ring(p: &Painter, c: &Ctx, ctl: &Control, origin: (f32, f32), radius: f32) {
    let hc_hot = crate::gfx::contrast().is_some() && (c.hovered(ctl.id) || c.pressed(ctl.id));
    if c.focused(ctl.id) || hc_hot {
        let r = offset(&ctl.rect, -origin.0, -origin.1);
        let outer = rect(r.left - 1.0, r.top - 1.0, width(&r) + 2.0, height(&r) + 2.0);
        p.stroke_round(outer, radius + 1.0, tokens::BLACK_RING, 1.0);
        p.stroke_round(
            rect(r.left + 1.0, r.top + 1.0, width(&r) - 2.0, height(&r) - 2.0),
            radius,
            c.accent,
            2.0,
        );
    }
}

/// The top bar's scrim, drawn `w` wide and stretched across the window by the compositor (DEC-039).
pub fn draw_top_scrim(p: &Painter, c: &Ctx, w: f32, h: f32) {
    if c.has_media {
        // The title row stays dark enough for white text over a white frame.
        p.vgradient_stops(
            rect(0.0, 0.0, w, h),
            &[
                (0.0, Color::black(0.72)),
                (0.38, Color::black(0.62)),
                (1.0, Color::black(0.0)),
            ],
        );
    }
}

/// The bottom bar's scrim, drawn `w` wide and stretched across the window by the compositor (DEC-039).
pub fn draw_bottom_scrim(p: &Painter, c: &Ctx, w: f32, h: f32) {
    if c.has_media {
        // Over a white frame everything from the seek row down stays at or below #707070 (plans/02-ui.md §11,
        // item 4; checked by tests/ui/18-contrast-white.json).
        p.vgradient_stops(
            rect(0.0, 0.0, w, h),
            &[
                (0.0, Color::black(0.0)),
                (0.38, Color::black(0.64)),
                (0.62, Color::black(0.70)),
                (1.0, Color::black(0.80)),
            ],
        );
    }
}

/// Everything `draw_top` reads, as one number: a layout seldom changes the title bar, and handing a redrawn surface to
/// the compositor costs more than drawing it. What `draw_top` or `draw_banner` comes to read belongs in here.
pub fn top_look(c: &Ctx) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    (c.title, c.m.dpi, c.w.to_bits(), c.fullscreen, c.maximized).hash(&mut h);
    [c.accent.r, c.accent.g, c.accent.b, c.accent.a]
        .map(f32::to_bits)
        .hash(&mut h);
    crate::gfx::contrast().map(|k| format!("{k:?}")).hash(&mut h);
    if let Some(b) = c.banner {
        (&b.version, b.progress.map(f64::to_bits), &b.error, b.notes).hash(&mut h);
    }
    for k in c.controls.iter().filter(|k| k.layer == LayerId::Top) {
        let r = [k.rect.left, k.rect.top, k.rect.right, k.rect.bottom].map(f32::to_bits);
        let state = (c.hovered(k.id), c.pressed(k.id), c.focused(k.id));
        (k.id, r, k.enabled, state).hash(&mut h);
    }
    h.finish()
}

/// The top layer: title, caption buttons, over its scrim layer. Origin (0, 0), height TOP_SCRIM.
pub fn draw_top(p: &Painter, c: &Ctx) {
    let w = c.w;
    let th = c.px(TOP_H);
    let title_right = w - c.px(46.0) * if c.fullscreen { 1.0 } else { 3.0 } - c.px(8.0);
    p.text(
        c.title,
        &c.f.body_strong,
        rect(c.px(12.0), 0.0, (title_right - c.px(12.0)).max(0.0), th),
        tokens::TEXT,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    if let Some(b) = c.banner {
        draw_banner(p, c, b);
    }
    let banner_button = |id: Id| matches!(id, Id::BannerInstall | Id::BannerLater | Id::BannerNotes);
    for ctl in c
        .controls
        .iter()
        .filter(|k| k.layer == LayerId::Top && !banner_button(k.id))
    {
        let r = ctl.rect;
        let (hover, pressed) = (c.hovered(ctl.id), c.pressed(ctl.id));
        let fill = if ctl.id == Id::Close {
            if pressed {
                Some(tokens::CLOSE_PRESSED)
            } else if hover {
                Some(tokens::CLOSE_HOVER)
            } else {
                None
            }
        } else {
            button_fill(hover, pressed, true)
        };
        if let Some(f) = fill {
            p.fill(r, f);
        }
        let g = match ctl.id {
            Id::Minimize => glyph::MINIMIZE,
            Id::Maximize if c.maximized => glyph::RESTORE,
            Id::Maximize => glyph::MAXIMIZE,
            Id::Close => glyph::CLOSE,
            _ => glyph::EXIT_FULLSCREEN,
        };
        p.icon(g, &c.f.icon10, r, tokens::TEXT);
        focus_ring(p, c, ctl, (0.0, 0.0), 0.0);
    }
}

/// An accent button (filled) or a quiet one (outlined), with the hover and pressed states every button has.
fn draw_button(p: &Painter, c: &Ctx, ctl: &Control, label: &str, accent: bool) {
    let r = ctl.rect;
    let (hover, pressed) = (c.hovered(ctl.id), c.pressed(ctl.id));
    let radius = c.px(4.0);
    if accent {
        let fill = if pressed {
            c.accent.alpha(0.8)
        } else if hover {
            c.accent.alpha(0.9)
        } else {
            c.accent
        };
        p.fill_round(r, radius, fill);
        p.text(
            label,
            &c.f.body_strong,
            r,
            Color::black(0.9),
            DWRITE_TEXT_ALIGNMENT_CENTER,
        );
    } else {
        if let Some(fill) = button_fill(hover, pressed, true) {
            p.fill_round(r, radius, fill);
        }
        let inner = rect(r.left + 0.5, r.top + 0.5, width(&r) - 1.0, height(&r) - 1.0);
        p.stroke_round(inner, radius, Color::white(if hover { 0.45 } else { 0.28 }), 1.0);
        p.text(
            label,
            &c.f.body_strong,
            r,
            tokens::TEXT,
            DWRITE_TEXT_ALIGNMENT_CENTER,
        );
    }
    focus_ring(p, c, ctl, (0.0, 0.0), radius);
}

/// The update banner (DEC-055), like WaveForm's: "MediaForm x is ready" with Install now, Later and What's new;
/// while it downloads, the progress and what happens next. On the top layer, window coordinates.
fn draw_banner(p: &Painter, c: &Ctx, b: &Banner) {
    let r = banner_rect(c);
    let radius = c.px(6.0);
    p.fill_round(r, radius, tokens::SURFACE);
    let edge = rect(r.left + 0.5, r.top + 0.5, width(&r) - 1.0, height(&r) - 1.0);
    p.stroke_round(edge, radius, c.accent.alpha(0.6), 1.0);
    let dot = c.px(8.0);
    p.fill_round(
        rect(r.left + c.px(14.0), r.top + (height(&r) - dot) / 2.0, dot, dot),
        dot / 2.0,
        c.accent,
    );
    let buttons_left = c
        .controls
        .iter()
        .filter(|k| matches!(k.id, Id::BannerInstall | Id::BannerLater | Id::BannerNotes))
        .map(|k| k.rect.left)
        .fold(r.right, f32::min);
    let tx = r.left + c.px(32.0);
    let tw = (buttons_left - c.px(12.0) - tx).max(0.0);
    let half = height(&r) / 2.0;
    let (head, line, line_color) = match b.progress {
        Some(f) => (
            format!("Downloading MediaForm {}… {:.0} %", b.version, f * 100.0),
            "MediaForm closes, updates itself and opens again where you were.".to_string(),
            tokens::TEXT2,
        ),
        None => match &b.error {
            Some(e) => (
                format!("MediaForm {} is ready", b.version),
                e.clone(),
                tokens::ERROR,
            ),
            None => (
                format!("MediaForm {} is ready", b.version),
                "Install now: MediaForm closes, updates itself and opens again.".to_string(),
                tokens::TEXT2,
            ),
        },
    };
    p.text(
        &head,
        &c.f.body_strong,
        rect(tx, r.top + c.px(3.0), tw, half),
        tokens::TEXT,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    p.text(
        &line,
        &c.f.caption,
        rect(tx, r.top + half - c.px(2.0), tw, half),
        line_color,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    if let Some(f) = b.progress {
        let track = rect(
            r.left + c.px(6.0),
            r.bottom - c.px(5.0),
            width(&r) - c.px(12.0),
            c.px(2.0),
        );
        p.fill_round(track, c.px(1.0), Color::white(0.15));
        let done = rect(
            track.left,
            track.top,
            width(&track) * f.clamp(0.0, 1.0) as f32,
            height(&track),
        );
        p.fill_round(done, c.px(1.0), c.accent);
    }
    for ctl in c.controls.iter().filter(|k| k.layer == LayerId::Top) {
        match ctl.id {
            Id::BannerInstall => draw_button(
                p,
                c,
                ctl,
                if b.error.is_some() {
                    "Try again"
                } else {
                    "Install now"
                },
                true,
            ),
            Id::BannerLater => draw_button(p, c, ctl, "Later", false),
            Id::BannerNotes => draw_button(p, c, ctl, "What's new", false),
            _ => {}
        }
    }
}

/// The bottom layer: the buttons, over its scrim layer and under the seek row, which has a layer of its own. Origin
/// (0, h - BOTTOM_SCRIM).
pub fn draw_bottom(p: &Painter, c: &Ctx, oy: f32) {
    let o = (0.0, oy);
    let w = c.w;
    let sh = c.px(BOTTOM_SCRIM);
    // Audio view text without a cover (first version): title, artist and album above the bar.
    if c.st.kind == MediaKind::Audio && c.has_media && c.cover.is_none() {
        let x = c.px(32.0);
        let base = sh - c.px(BOTTOM_H) - c.px(8.0);
        let md = &c.st.metadata;
        let sub = [md.artist.as_str(), md.album.as_str()]
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ");
        if !sub.is_empty() {
            p.text(
                &sub,
                &c.f.subtitle,
                rect(x, base - c.px(24.0), w - 2.0 * x, c.px(24.0)),
                tokens::TEXT2,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
        }
        let ty = if sub.is_empty() {
            base - c.px(36.0)
        } else {
            base - c.px(60.0)
        };
        p.text(
            c.title,
            &c.f.display,
            rect(x, ty, w - 2.0 * x, c.px(36.0)),
            tokens::TEXT,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
    }
    for ctl in c.controls.iter().filter(|k| k.layer == LayerId::Bottom) {
        match ctl.id {
            Id::Seek | Id::TimeRight => {}
            Id::PlayPause => {
                let r = offset(&ctl.rect, -o.0, -o.1);
                let fill = if c.pressed(ctl.id) {
                    tokens::PLAY_PRESSED
                } else if c.hovered(ctl.id) {
                    tokens::PLAY_HOVER
                } else {
                    tokens::PLAY_REST
                };
                p.fill_circle(
                    (r.left + r.right) / 2.0,
                    (r.top + r.bottom) / 2.0,
                    width(&r) / 2.0,
                    fill,
                );
                let g = match c.st.phase {
                    Phase::Ended => glyph::REPLAY,
                    Phase::Playing | Phase::Loading if !c.st.paused => glyph::PAUSE,
                    _ if !c.st.paused && !matches!(c.st.phase, Phase::Idle | Phase::Failed) => glyph::PAUSE,
                    _ => glyph::PLAY,
                };
                p.icon(g, &c.f.icon20, r, tokens::TEXT);
                focus_ring(p, c, ctl, o, width(&r) / 2.0);
            }
            Id::Volume => draw_volume(p, c, ctl, o),
            Id::Speed => {
                let r = offset(&ctl.rect, -o.0, -o.1);
                if let Some(fill) = button_fill(c.hovered(ctl.id), c.pressed(ctl.id), true) {
                    p.fill_round(r, c.px(4.0), fill);
                }
                p.text(
                    &format::speed(c.st.speed),
                    &c.f.body_strong,
                    r,
                    tokens::TEXT,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                );
                focus_ring(p, c, ctl, o, c.px(4.0));
            }
            id => {
                let g = match id {
                    Id::VolumeButton => volume_glyph(c.st),
                    Id::Prev => glyph::PREV,
                    Id::Back10 => glyph::BACK10,
                    Id::Fwd30 => glyph::FWD30,
                    Id::Next => glyph::NEXT,
                    Id::Tracks => glyph::SUBTITLES,
                    Id::Queue => glyph::QUEUE,
                    Id::Mini => glyph::MINI,
                    Id::Fullscreen if c.fullscreen => glyph::EXIT_FULLSCREEN,
                    Id::Fullscreen => glyph::FULLSCREEN,
                    Id::More => glyph::MORE,
                    _ => ' ',
                };
                draw_icon_button(p, c, ctl, o, g, c.f, 16);
                if id == Id::More && c.update_dot {
                    let r = offset(&ctl.rect, -o.0, -o.1);
                    p.fill_circle(r.right - c.px(9.0), r.top + c.px(9.0), c.px(3.0), c.accent);
                }
            }
        }
    }
}

/// The photo bar (plans/05-photos.md §3.5) in the transport bar's place and button row: zoom out, the zoom level and
/// zoom in on the left; previous, "3 of 120" and next in the centre; turn, slideshow, full screen and More on the
/// right. A narrow window drops the zoom group first, then the turn button (the keys still do both).
fn layout_photo_bar(c: &Ctx, v: &mut Vec<Control>) {
    let Some(info) = c.photo else { return };
    let bar_top = c.h - c.px(BOTTOM_H);
    let b = c.px(40.0);
    let gap = c.px(4.0);
    let y = bar_top + c.px(36.0) + (c.px(48.0) - b) / 2.0;
    let margin = c.px(16.0);
    let label = c.px(96.0);
    let level_w = c.px(56.0);
    let centre_w = 2.0 * b + 2.0 * gap + label;
    let x0 = (c.w - centre_w) / 2.0;
    let left_w = 2.0 * b + level_w + 2.0 * gap;
    let right_full = 4.0 * b + 3.0 * gap;
    let with_zoom =
        margin + left_w + c.px(8.0) <= x0 && x0 + centre_w + c.px(8.0) <= c.w - margin - right_full;
    let with_turn = x0 + centre_w + c.px(8.0) <= c.w - margin - right_full;
    v.push(
        Control::new(Id::Prev, rect(x0, y, b, b), LayerId::Bottom, "Previous (Left)")
            .disabled(info.index == 0),
    );
    v.push(
        Control::new(
            Id::Next,
            rect(x0 + b + 2.0 * gap + label, y, b, b),
            LayerId::Bottom,
            "Next (Right)",
        )
        .disabled(info.index + 1 >= info.count),
    );
    if info.codec_link {
        let w = c.px(232.0).min((x0 - margin - c.px(8.0)).max(c.px(120.0)));
        v.push(Control::new(
            Id::CodecLink,
            rect(margin, y, w, b),
            LayerId::Bottom,
            "Opens the Microsoft Store",
        ));
    } else if with_zoom {
        let mut x = margin;
        v.push(
            Control::new(Id::ZoomOut, rect(x, y, b, b), LayerId::Bottom, "Zoom out (-)")
                .disabled(info.zoom.is_none()),
        );
        x += b + gap;
        v.push(Control::new(
            Id::ZoomLevel,
            rect(x, y, level_w, b),
            LayerId::Bottom,
            if info.zoom.is_some() {
                "Fit to window (0)"
            } else {
                "Actual size (1)"
            },
        ));
        x += level_w + gap;
        v.push(Control::new(
            Id::ZoomIn,
            rect(x, y, b, b),
            LayerId::Bottom,
            "Zoom in (+)",
        ));
    }
    let mut x = c.w - margin - b;
    v.push(Control::new(
        Id::More,
        rect(x, y, b, b),
        LayerId::Bottom,
        "More options",
    ));
    x -= b + gap;
    v.push(Control::new(
        Id::Fullscreen,
        rect(x, y, b, b),
        LayerId::Bottom,
        if c.fullscreen {
            "Exit full screen (F)"
        } else {
            "Full screen (F)"
        },
    ));
    x -= b + gap;
    v.push(Control::new(
        Id::Slideshow,
        rect(x, y, b, b),
        LayerId::Bottom,
        if info.slideshow {
            "Stop the slideshow (S)"
        } else {
            "Slideshow (S)"
        },
    ));
    if with_turn {
        x -= b + gap;
        v.push(Control::new(
            Id::Rotate,
            rect(x, y, b, b),
            LayerId::Bottom,
            "Turn (R)",
        ));
    }
}

/// The photo bar's buttons, the photo's place in the list and the zoom level.
pub fn draw_photo_bar(p: &Painter, c: &Ctx, oy: f32) {
    let o = (0.0, oy);
    let (Some(info), Some(prev), Some(next)) = (c.photo, c.control(Id::Prev), c.control(Id::Next)) else {
        return;
    };
    let gap = c.px(4.0);
    let r = rect(
        prev.rect.right + gap,
        prev.rect.top - oy,
        (next.rect.left - prev.rect.right - 2.0 * gap).max(1.0),
        height(&prev.rect),
    );
    p.text(
        &format!("{} of {}", info.index + 1, info.count),
        &c.f.body_strong,
        r,
        tokens::TEXT,
        DWRITE_TEXT_ALIGNMENT_CENTER,
    );
    for ctl in c.controls.iter().filter(|k| k.layer == LayerId::Bottom) {
        let g = match ctl.id {
            Id::Prev => glyph::PREV,
            Id::Next => glyph::NEXT,
            Id::ZoomOut => glyph::ZOOM_OUT,
            Id::ZoomIn => glyph::ZOOM_IN,
            Id::Rotate => glyph::ROTATE,
            Id::Slideshow if info.slideshow => glyph::PAUSE,
            Id::Slideshow => glyph::SLIDESHOW,
            Id::Fullscreen if c.fullscreen => glyph::EXIT_FULLSCREEN,
            Id::Fullscreen => glyph::FULLSCREEN,
            Id::More => glyph::MORE,
            Id::CodecLink => {
                let r = offset(&ctl.rect, -o.0, -o.1);
                if let Some(fill) = button_fill(c.hovered(ctl.id), c.pressed(ctl.id), true) {
                    p.fill_round(r, c.px(4.0), fill);
                }
                p.stroke_round(r, c.px(4.0), c.accent, c.px(1.0));
                p.text(
                    "Get it from the Microsoft Store",
                    &c.f.body_strong,
                    r,
                    tokens::TEXT,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                );
                focus_ring(p, c, ctl, o, c.px(4.0));
                continue;
            }
            Id::ZoomLevel => {
                let r = offset(&ctl.rect, -o.0, -o.1);
                if let Some(fill) = button_fill(c.hovered(ctl.id), c.pressed(ctl.id), true) {
                    p.fill_round(r, c.px(4.0), fill);
                }
                let text = match info.zoom {
                    Some(z) => format!("{z}%"),
                    None => "Fit".to_string(),
                };
                p.text(
                    &text,
                    &c.f.body_strong,
                    r,
                    tokens::TEXT,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                );
                focus_ring(p, c, ctl, o, c.px(4.0));
                continue;
            }
            _ => continue,
        };
        draw_icon_button(p, c, ctl, o, g, c.f, 16);
    }
}

/// The seek row, the only thing that changes while something plays. Origin (0, top of `seek_strip`).
pub fn draw_seek_row(p: &Painter, c: &Ctx, oy: f32) {
    let Some(seek) = c.control(Id::Seek) else { return };
    let t = offset(&seek.rect, 0.0, -oy);
    let pos = shown_position(c.st, c.ix);
    let long = c.st.duration >= 3600.0;
    let label = c.px(64.0);
    let elapsed = format::time(pos, long);
    let right = if c.show_remaining && c.st.duration > 0.0 {
        format!("-{}", format::time((c.st.duration - pos).max(0.0), long))
    } else if c.st.duration > 0.0 {
        format::time(c.st.duration, long)
    } else {
        String::new()
    };
    // The right-hand time is a button: it switches between what is left and the whole length.
    if let Some(ctl) = c.control(Id::TimeRight) {
        if let Some(fill) = button_fill(c.hovered(ctl.id), c.pressed(ctl.id), true) {
            p.fill_round(offset(&ctl.rect, 0.0, -oy), c.px(4.0), fill);
        }
        focus_ring(p, c, ctl, (0.0, oy), c.px(4.0));
    }
    p.text(
        &elapsed,
        &c.f.caption,
        rect(t.left - label, t.top, label - c.px(8.0), height(&t)),
        tokens::TEXT,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
    );
    p.text(
        &right,
        &c.f.caption,
        rect(t.right + c.px(8.0), t.top, label - c.px(8.0), height(&t)),
        tokens::TEXT,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    let active = c.hovered(Id::Seek) || matches!(c.ix.drag, Some(Drag::Seek(_))) || c.focused(Id::Seek);
    let th = if active { c.px(6.0) } else { c.px(4.0) };
    let cy = ((t.top + t.bottom) / 2.0).round();
    let track = rect(t.left, cy - th / 2.0, width(&t), th);
    if !seek.enabled {
        p.fill_round(track, th / 2.0, Color::white(0.15));
        return;
    }
    p.fill_round(track, th / 2.0, tokens::SEEK_TRACK);
    let frac = if c.st.duration > 0.0 {
        (pos / c.st.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let fx = t.left + width(&t) * frac;
    if fx > t.left {
        p.fill_round(rect(t.left, track.top, fx - t.left, th), th / 2.0, c.accent);
    }
    // Chapter boundaries: 2-wide gaps.
    if c.st.duration > 0.0 {
        for ch in c.st.chapters.iter().filter(|ch| ch.time > 0.5) {
            let x = t.left + width(&t) * (ch.time / c.st.duration).clamp(0.0, 1.0) as f32;
            p.fill(
                rect(x - c.px(1.0), track.top - 1.0, c.px(2.0), th + 2.0),
                Color::black(0.9),
            );
        }
    }
    if active {
        let r = c.px(7.0);
        p.fill_circle(fx, cy, r, tokens::TEXT);
    }
    focus_ring(p, c, seek, (0.0, oy), c.px(4.0));
}

fn draw_volume(p: &Painter, c: &Ctx, ctl: &Control, o: (f32, f32)) {
    let r = offset(&ctl.rect, -o.0, -o.1);
    let cy = ((r.top + r.bottom) / 2.0).round();
    let active = c.hovered(Id::Volume) || matches!(c.ix.drag, Some(Drag::Volume)) || c.focused(Id::Volume);
    let th = if active { c.px(6.0) } else { c.px(4.0) };
    let x0 = r.left + c.px(6.0);
    let x1 = r.right - c.px(6.0);
    p.fill_round(rect(x0, cy - th / 2.0, x1 - x0, th), th / 2.0, tokens::SEEK_TRACK);
    let v = if c.st.muted {
        0.0
    } else {
        (c.st.volume / 100.0).clamp(0.0, 1.0) as f32
    };
    let fx = x0 + (x1 - x0) * v;
    if fx > x0 {
        p.fill_round(rect(x0, cy - th / 2.0, fx - x0, th), th / 2.0, c.accent);
    }
    p.fill_circle(fx, cy, if active { c.px(7.0) } else { c.px(5.0) }, tokens::TEXT);
    focus_ring(p, c, ctl, o, c.px(4.0));
}

/// Volume (0–100) at window x on the volume slider.
pub fn volume_at(c: &Ctx, x: f32) -> f64 {
    let Some(ctl) = c.control(Id::Volume) else {
        return c.st.volume;
    };
    let x0 = ctl.rect.left + c.px(6.0);
    let x1 = ctl.rect.right - c.px(6.0);
    (((x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0) * 100.0).round() as f64
}

/// The centre layer: play/pause acknowledgement and the spinner. Origin is its rectangle's corner.
pub fn draw_center(p: &Painter, c: &Ctx, size: f32, spinner_phase: f32) {
    if let Some((g, _)) = c.ix.center {
        let r = rect(0.0, 0.0, size, size);
        p.fill_circle(size / 2.0, size / 2.0, size / 2.0, Color::black(0.5));
        p.icon(g, &c.f.icon32, r, tokens::TEXT);
    } else if c.ix.spinner_since.is_some() {
        // A ring of 8 dots, the bright one advancing.
        let cx = size / 2.0;
        let rad = size / 2.0 - c.px(6.0);
        for i in 0..8 {
            let a = (i as f32 / 8.0) * std::f32::consts::TAU;
            let lead = ((spinner_phase * 8.0) as i32).rem_euclid(8);
            let k = ((i - lead).rem_euclid(8)) as f32;
            let alpha = 1.0 - k / 9.0;
            p.fill_circle(
                cx + rad * a.cos(),
                cx + rad * a.sin(),
                c.px(3.0),
                Color::white(alpha.max(0.15)),
            );
        }
    }
}

pub fn draw_toast(p: &Painter, c: &Ctx, r: Rect) {
    let Some(t) = &c.ix.toast else { return };
    let w = width(&r);
    let h = height(&r);
    p.fill_round(rect(0.0, 0.0, w, h), h / 2.0, tokens::SURFACE);
    p.stroke_round(
        rect(0.5, 0.5, w - 1.0, h - 1.0),
        h / 2.0,
        tokens::SURFACE_BORDER,
        1.0,
    );
    p.text(
        &t.text,
        &c.f.body,
        rect(c.px(20.0), 0.0, w - c.px(40.0) - toast_action(c, t), h),
        tokens::TEXT,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    if let (Some((label, _)), Some(ctl)) = (&t.action, c.control(Id::ToastAction)) {
        let a = offset(&ctl.rect, -r.left, -r.top);
        if let Some(fill) = button_fill(c.hovered(Id::ToastAction), c.pressed(Id::ToastAction), true) {
            p.fill_round(a, height(&a) / 2.0, fill);
        }
        p.text(label, &c.f.body_strong, a, c.accent, DWRITE_TEXT_ALIGNMENT_CENTER);
        focus_ring(p, c, ctl, (r.left, r.top), height(&a) / 2.0);
    }
}

/// The empty, failed and "nothing loaded" view. Origin (0, 0), full window.
pub fn draw_empty(p: &Painter, c: &Ctx) {
    let mut y = empty_top(c);
    let col_w = c.px(360.0).min(c.w - c.px(48.0));
    let x = ((c.w - col_w) / 2.0).round();
    p.icon(glyph::PLAY, &c.f.icon64, rect(0.0, y, c.w, c.px(64.0)), c.accent);
    y += c.px(64.0 + 16.0);
    if let Some(msg) = c.failed {
        p.text(
            msg,
            &c.f.message,
            failed_rect(c),
            tokens::ERROR,
            DWRITE_TEXT_ALIGNMENT_CENTER,
        );
    } else {
        p.text(
            "Drop a file here, or press Ctrl+O",
            &c.f.subtitle,
            rect(0.0, y, c.w, c.px(28.0)),
            tokens::TEXT2,
            DWRITE_TEXT_ALIGNMENT_CENTER,
        );
    }
    for ctl in c.controls.iter().filter(|k| k.layer == LayerId::Empty) {
        let r = ctl.rect;
        match ctl.id {
            Id::Retry => draw_button(p, c, ctl, "Try again", true),
            // One accent button at a time: Try again is the first thing to do when it is there.
            Id::OpenAnother if c.retry => draw_button(p, c, ctl, "Open another file", false),
            Id::OpenFile | Id::OpenAnother => {
                let base = c.accent;
                let fill = if c.pressed(ctl.id) {
                    base.alpha(0.8)
                } else if c.hovered(ctl.id) {
                    base.alpha(0.9)
                } else {
                    base
                };
                p.fill_round(r, c.px(4.0), fill);
                let label = if ctl.id == Id::OpenFile {
                    "Open file"
                } else {
                    "Open another file"
                };
                p.text(
                    label,
                    &c.f.body_strong,
                    r,
                    Color::black(0.9),
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                );
                focus_ring(p, c, ctl, (0.0, 0.0), c.px(4.0));
            }
            Id::Recent(i) => {
                if let Some(fill) = button_fill(c.hovered(ctl.id), c.pressed(ctl.id), true) {
                    p.fill_round(r, c.px(4.0), fill);
                }
                let path = &c.recent[i as usize];
                let name = mf_core::state::file_name(path);
                let folder = std::path::Path::new(path)
                    .parent()
                    .and_then(|d| d.file_name())
                    .map(|d| d.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let half = height(&r) / 2.0;
                p.text(
                    &name,
                    &c.f.body,
                    rect(
                        r.left + c.px(12.0),
                        r.top + c.px(2.0),
                        width(&r) - c.px(24.0),
                        half,
                    ),
                    tokens::TEXT,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                p.text(
                    &folder,
                    &c.f.caption,
                    rect(
                        r.left + c.px(12.0),
                        r.top + half - c.px(1.0),
                        width(&r) - c.px(24.0),
                        half,
                    ),
                    tokens::TEXT3,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                focus_ring(p, c, ctl, (0.0, 0.0), c.px(4.0));
            }
            Id::SettingsOpen => draw_button(p, c, ctl, "Settings", false),
            Id::ClearRecent => {
                let col = if c.hovered(ctl.id) {
                    tokens::TEXT
                } else {
                    tokens::TEXT3
                };
                p.text(
                    "Clear recent",
                    &c.f.caption,
                    r,
                    col,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                focus_ring(p, c, ctl, (0.0, 0.0), c.px(4.0));
            }
            _ => {}
        }
    }
    if !c.recent.is_empty() && c.failed.is_none() {
        if let Some(first) = c.control(Id::Recent(0)) {
            p.text(
                "Recent",
                &c.f.body_strong,
                rect(x, first.rect.top - c.px(28.0), col_w, c.px(24.0)),
                tokens::TEXT2,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
        }
    }
}

pub fn draw_flyout(p: &Painter, c: &Ctx) {
    let Some(f) = &c.ix.flyout else { return };
    let r = f.rect;
    let (w, h) = (width(&r), height(&r));
    p.fill_round(rect(0.0, 0.0, w, h), c.px(8.0), tokens::SURFACE);
    p.stroke_round(
        rect(0.5, 0.5, w - 1.0, h - 1.0),
        c.px(8.0),
        tokens::SURFACE_BORDER,
        1.0,
    );
    let o = (r.left, r.top);
    if let Some(back) = c.control(Id::FlyBack) {
        let tr = offset(&back.rect, -o.0, -o.1);
        if let Some(fill) = button_fill(c.hovered(back.id), c.pressed(back.id), true) {
            p.fill_round(tr, c.px(4.0), fill);
        }
        p.icon(
            glyph::CHEVRON_LEFT,
            &c.f.icon16,
            rect(tr.left, tr.top, c.px(32.0), height(&tr)),
            tokens::TEXT2,
        );
        p.text(
            &f.title,
            &c.f.body_strong,
            rect(tr.left + c.px(36.0), tr.top, width(&tr) - c.px(40.0), height(&tr)),
            tokens::TEXT,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        focus_ring(p, c, back, o, c.px(4.0));
    }
    let title = usize::from(!f.title.is_empty());
    let shown = flyout_shown(c, f);
    let n = f.rows.len().max(1) as f32;
    let (first, last) = (
        flyout_place(c, f, title),
        flyout_place(c, f, title + shown.len().max(1) - 1),
    );
    draw_thumb(
        p,
        c,
        rect(0.0, first.top - o.1, w - 1.0, last.bottom - first.top),
        shown.start as f32 / n,
        shown.end as f32 / n,
    );
    for (place, i) in shown.enumerate() {
        let row = &f.rows[i];
        let rr = offset(&flyout_place(c, f, title + place), -o.0, -o.1);
        let id = Id::FlyRow(i as u16);
        if row.header {
            p.text(
                &row.label,
                &c.f.caption,
                rect(
                    rr.left + c.px(12.0),
                    rr.top + c.px(8.0),
                    width(&rr) - c.px(24.0),
                    height(&rr) - c.px(8.0),
                ),
                tokens::TEXT3,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
            continue;
        }
        if let Some(fill) = button_fill(c.hovered(id), c.pressed(id), row.enabled) {
            p.fill_round(rr, c.px(4.0), fill);
        }
        if row.checked {
            p.icon(
                glyph::CHECK,
                &c.f.icon16,
                rect(rr.left + c.px(4.0), rr.top, c.px(28.0), height(&rr)),
                c.accent,
            );
        }
        let col = if row.enabled {
            tokens::TEXT
        } else {
            tokens::TEXT_DISABLED
        };
        p.text(
            &row.label,
            &c.f.body,
            rect(
                rr.left + c.px(36.0),
                rr.top,
                flyout_label_width(c, row, width(&rr)),
                height(&rr),
            ),
            col,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        if !row.detail.is_empty() {
            let right = rr.right - c.px(4.0) - if row.chevron { c.px(28.0) } else { 0.0 };
            let dw = flyout_detail_width(c, row);
            p.text(
                &row.detail,
                &c.f.caption,
                rect(right - dw, rr.top, dw, height(&rr)),
                tokens::TEXT3,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            );
        }
        if row.chevron {
            p.icon(
                glyph::CHEVRON_RIGHT,
                &c.f.icon10,
                rect(rr.right - c.px(28.0), rr.top, c.px(24.0), height(&rr)),
                tokens::TEXT2,
            );
        }
        if let Some(ctl) = c.control(id) {
            focus_ring(p, c, ctl, o, c.px(4.0));
        }
    }
}

pub fn draw_sheet(p: &Painter, c: &Ctx) {
    let Some(s) = &c.ix.sheet else { return };
    let r = s.rect;
    let (w, h) = (width(&r), height(&r));
    let o = (r.left, r.top);
    p.fill(rect(0.0, 0.0, w, h), tokens::SHEET);
    p.fill(rect(0.0, 0.0, 1.0, h), tokens::SURFACE_BORDER);
    let title = match s.kind {
        SheetKind::Queue => format!(
            "Queue · {} item{}",
            c.st.queue.len(),
            if c.st.queue.len() == 1 { "" } else { "s" }
        ),
        SheetKind::Settings => "Settings".to_string(),
    };
    p.text(
        &title,
        &c.f.title,
        rect(c.px(20.0), c.px(8.0), w - c.px(80.0), c.px(36.0)),
        tokens::TEXT,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    let body = offset(&sheet_body(c, s), -o.0, -o.1);
    let content = match s.kind {
        SheetKind::Queue => c.px(QUEUE_ROW) * c.st.queue.len() as f32,
        SheetKind::Settings => sheet_content_height(c, s),
    }
    .max(1.0);
    draw_thumb(
        p,
        c,
        rect(0.0, body.top, w - c.px(2.0), height(&body)),
        s.scroll / content,
        (s.scroll + height(&body)) / content,
    );
    p.dc_clip(body, || {
        for ctl in c.controls.iter().filter(|k| k.layer == LayerId::Sheet) {
            let rr = offset(&ctl.rect, -o.0, -o.1);
            match ctl.id {
                Id::SheetRow(i) if s.kind == SheetKind::Queue => {
                    let i = i as usize;
                    let Some(e) = c.st.queue.get(i) else { continue };
                    let current = c.st.queue_pos == Some(i);
                    if let Some(fill) = button_fill(
                        c.hovered(ctl.id) || c.hovered(Id::SheetRemove(i as u16)),
                        c.pressed(ctl.id),
                        true,
                    ) {
                        p.fill_round(rr, c.px(4.0), fill);
                    }
                    if current {
                        p.fill_round(
                            rect(rr.left, rr.top + c.px(10.0), c.px(3.0), height(&rr) - c.px(20.0)),
                            c.px(1.5),
                            c.accent,
                        );
                        p.icon(
                            glyph::PLAYING,
                            &c.f.icon10,
                            rect(rr.left + c.px(8.0), rr.top, c.px(28.0), height(&rr)),
                            c.accent,
                        );
                    } else {
                        p.text(
                            &(i + 1).to_string(),
                            &c.f.caption,
                            rect(rr.left + c.px(8.0), rr.top, c.px(28.0), height(&rr)),
                            tokens::TEXT3,
                            DWRITE_TEXT_ALIGNMENT_CENTER,
                        );
                    }
                    let col = if current { tokens::TEXT } else { tokens::TEXT2 };
                    p.text(
                        &e.display(),
                        &c.f.body,
                        rect(
                            rr.left + c.px(44.0),
                            rr.top,
                            queue_name_width(c, width(&rr)),
                            height(&rr),
                        ),
                        col,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                    focus_ring(p, c, ctl, o, c.px(4.0));
                }
                Id::SheetRemove(_) => {
                    if let Some(fill) = button_fill(c.hovered(ctl.id), c.pressed(ctl.id), true) {
                        p.fill_round(rr, c.px(4.0), fill);
                    }
                    p.icon(glyph::REMOVE, &c.f.icon10, rr, tokens::TEXT2);
                    focus_ring(p, c, ctl, o, c.px(4.0));
                }
                Id::SheetRow(i) => {
                    let Some(row) = c.settings_rows.get(i as usize) else {
                        continue;
                    };
                    draw_setting_row(p, c, ctl, row, o);
                }
                _ => {}
            }
        }
        if s.kind == SheetKind::Settings {
            let mut y = body.top - s.scroll;
            for row in c.settings_rows {
                match row {
                    SettingRow::Section(t) => {
                        p.text(
                            t,
                            &c.f.body_strong,
                            rect(c.px(20.0), y + c.px(10.0), w - c.px(40.0), c.px(24.0)),
                            c.accent,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                        );
                    }
                    SettingRow::Text { text } => {
                        p.text(
                            text,
                            &c.f.caption,
                            rect(c.px(20.0), y, w - c.px(40.0), c.px(32.0)),
                            tokens::TEXT2,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                        );
                    }
                    _ => {}
                }
                y += setting_height(c, row);
            }
        }
    });
    for ctl in c.controls.iter().filter(|k| k.layer == LayerId::Sheet) {
        let rr = offset(&ctl.rect, -o.0, -o.1);
        match ctl.id {
            Id::SheetClose => draw_icon_button(p, c, ctl, o, glyph::CLOSE, c.f, 10),
            Id::QueueLoop => {
                let g = if c.st.loop_mode == LoopMode::One {
                    glyph::REPEAT_ONE
                } else {
                    glyph::REPEAT_ALL
                };
                draw_icon_button(p, c, ctl, o, g, c.f, 16);
                if c.st.loop_mode != LoopMode::Off {
                    p.fill_round(
                        rect(rr.left + c.px(14.0), rr.bottom - c.px(6.0), c.px(12.0), c.px(3.0)),
                        c.px(1.5),
                        c.accent,
                    );
                }
            }
            Id::QueueShuffle => {
                draw_icon_button(p, c, ctl, o, glyph::SHUFFLE, c.f, 16);
                if c.st.shuffle {
                    p.fill_round(
                        rect(rr.left + c.px(14.0), rr.bottom - c.px(6.0), c.px(12.0), c.px(3.0)),
                        c.px(1.5),
                        c.accent,
                    );
                }
            }
            Id::QueueClear => {
                if let Some(fill) = button_fill(c.hovered(ctl.id), c.pressed(ctl.id), true) {
                    p.fill_round(rr, c.px(4.0), fill);
                }
                p.text("Clear", &c.f.body, rr, tokens::TEXT, DWRITE_TEXT_ALIGNMENT_CENTER);
                focus_ring(p, c, ctl, o, c.px(4.0));
            }
            _ => {}
        }
    }
}

fn draw_setting_row(p: &Painter, c: &Ctx, ctl: &Control, row: &SettingRow, o: (f32, f32)) {
    let rr = offset(&ctl.rect, -o.0, -o.1);
    if let Some(fill) = button_fill(c.hovered(ctl.id), c.pressed(ctl.id), true) {
        p.fill_round(rr, c.px(4.0), fill);
    }
    match row {
        SettingRow::Toggle { label, on, .. } => {
            p.text(
                label,
                &c.f.body,
                rect(rr.left + c.px(12.0), rr.top, width(&rr) - c.px(76.0), height(&rr)),
                tokens::TEXT,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
            let tw = c.px(40.0);
            let th = c.px(20.0);
            let t = rect(
                rr.right - tw - c.px(12.0),
                rr.top + (height(&rr) - th) / 2.0,
                tw,
                th,
            );
            if *on {
                p.fill_round(t, th / 2.0, c.accent);
                p.fill_circle(t.right - th / 2.0, t.top + th / 2.0, c.px(6.0), Color::black(0.9));
            } else {
                p.stroke_round(t, th / 2.0, tokens::TEXT2, 1.0);
                p.fill_circle(t.left + th / 2.0, t.top + th / 2.0, c.px(5.0), tokens::TEXT2);
            }
        }
        SettingRow::Choice { label, value, .. } => {
            // The label gets what the value leaves.
            let right = rr.right - c.px(32.0);
            let vw = c.measure(value, &c.f.body).ceil().min(width(&rr) / 2.0);
            let left = rr.left + c.px(12.0);
            p.text(
                label,
                &c.f.body,
                rect(left, rr.top, right - vw - c.px(8.0) - left, height(&rr)),
                tokens::TEXT,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
            p.text(
                value,
                &c.f.body,
                rect(right - vw, rr.top, vw, height(&rr)),
                tokens::TEXT2,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            );
            p.icon(
                glyph::CHEVRON_RIGHT,
                &c.f.icon10,
                rect(rr.right - c.px(28.0), rr.top, c.px(24.0), height(&rr)),
                tokens::TEXT2,
            );
        }
        SettingRow::Button { label, primary, .. } => {
            let col = if *primary { c.accent } else { tokens::TEXT };
            p.text(
                label,
                &c.f.body_strong,
                rect(rr.left + c.px(12.0), rr.top, width(&rr) - c.px(24.0), height(&rr)),
                col,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
        }
        _ => {}
    }
    focus_ring(p, c, ctl, o, c.px(4.0));
}

pub fn draw_tooltip(p: &Painter, c: &Ctx, text: &str, w: f32, h: f32) {
    p.fill_round(rect(0.0, 0.0, w, h), c.px(4.0), tokens::SURFACE);
    p.stroke_round(
        rect(0.5, 0.5, w - 1.0, h - 1.0),
        c.px(4.0),
        tokens::SURFACE_BORDER,
        1.0,
    );
    p.text(
        text,
        &c.f.caption,
        rect(c.px(8.0), 0.0, w - c.px(16.0), h),
        tokens::TEXT,
        DWRITE_TEXT_ALIGNMENT_CENTER,
    );
}

/// The seek preview: the thumbnail (radius 6, border white 16%) with the time label centred below it.
pub fn draw_seek_preview(
    p: &Painter,
    c: &Ctx,
    text: &str,
    label_w: f32,
    w: f32,
    h: f32,
    t: &crate::thumbs::Thumb,
) {
    let (tw, thh) = (t.w as f32, t.h as f32);
    let x = ((w - tw) / 2.0).round();
    let r = c.px(6.0);
    p.bitmap_round(&t.bgra, t.w, t.h, rect(x, 0.0, tw, thh), r);
    p.stroke_round(
        rect(x + 0.5, 0.5, tw - 1.0, thh - 1.0),
        r,
        Color::white(0.16),
        1.0,
    );
    let lh = c.px(28.0);
    let lx = ((w - label_w) / 2.0).round();
    let ly = h - lh;
    p.fill_round(rect(lx, ly, label_w, lh), c.px(4.0), tokens::SURFACE);
    p.stroke_round(
        rect(lx + 0.5, ly + 0.5, label_w - 1.0, lh - 1.0),
        c.px(4.0),
        tokens::SURFACE_BORDER,
        1.0,
    );
    p.text(
        text,
        &c.f.caption,
        rect(lx + c.px(8.0), ly, label_w - c.px(16.0), lh),
        tokens::TEXT,
        DWRITE_TEXT_ALIGNMENT_CENTER,
    );
}

/// The mini player's hover layer (plans/02-ui.md §9). Origin (0, 0), full window.
pub fn draw_mini(p: &Painter, c: &Ctx, hovered: bool) {
    let pos = shown_position(c.st, c.ix);
    let frac = if c.st.duration > 0.0 {
        (pos / c.st.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    if hovered {
        p.fill(rect(0.0, 0.0, c.w, c.h), Color::black(0.45));
        if c.st.kind == MediaKind::Audio && c.has_media {
            // What plays, clear of the two buttons at the right.
            let left = c.px(12.0);
            let right = c.control(Id::MiniBack).map_or(c.w, |b| b.rect.left) - c.px(8.0);
            let line = |y: f32, h: f32| rect(left, c.px(y), (right - left).max(0.0), c.px(h));
            p.text(
                c.title,
                &c.f.body_strong,
                line(6.0, 20.0),
                tokens::TEXT,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
            p.text(
                &c.st.metadata.artist,
                &c.f.caption,
                line(26.0, 18.0),
                tokens::TEXT2,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
        }
        for ctl in c.controls.iter().filter(|k| k.layer == LayerId::Mini) {
            let r = ctl.rect;
            match ctl.id {
                Id::MiniSeek => {}
                Id::MiniPlay => {
                    let fill = if c.pressed(ctl.id) {
                        tokens::PLAY_PRESSED
                    } else if c.hovered(ctl.id) {
                        tokens::PLAY_HOVER
                    } else {
                        tokens::PLAY_REST
                    };
                    p.fill_circle(
                        (r.left + r.right) / 2.0,
                        (r.top + r.bottom) / 2.0,
                        width(&r) / 2.0,
                        fill,
                    );
                    p.icon(
                        if c.st.paused { glyph::PLAY } else { glyph::PAUSE },
                        &c.f.icon20,
                        r,
                        tokens::TEXT,
                    );
                    focus_ring(p, c, ctl, (0.0, 0.0), width(&r) / 2.0);
                }
                Id::MiniPrev => draw_icon_button(p, c, ctl, (0.0, 0.0), glyph::PREV, c.f, 16),
                Id::MiniNext => draw_icon_button(p, c, ctl, (0.0, 0.0), glyph::NEXT, c.f, 16),
                Id::MiniBack => draw_icon_button(p, c, ctl, (0.0, 0.0), glyph::BACK_TO_WINDOW, c.f, 10),
                Id::MiniClose => draw_icon_button(p, c, ctl, (0.0, 0.0), glyph::CLOSE, c.f, 10),
                _ => {}
            }
        }
        let th = if c.hovered(Id::MiniSeek) || matches!(c.ix.drag, Some(Drag::MiniSeek(_))) {
            c.px(6.0)
        } else {
            c.px(3.0)
        };
        p.fill(rect(0.0, c.h - th, c.w, th), tokens::SEEK_TRACK);
        p.fill(rect(0.0, c.h - th, c.w * frac, th), c.accent);
        if let Some(seek) = c.control(Id::MiniSeek) {
            focus_ring(p, c, seek, (0.0, 0.0), 0.0);
        }
    } else {
        let th = c.px(3.0);
        p.fill(rect(0.0, c.h - th, c.w * frac, th), c.accent.alpha(0.9));
    }
}

#[allow(dead_code)]
pub fn mini_seek_time(c: &Ctx, x: f32) -> f64 {
    ((x / c.w.max(1.0)).clamp(0.0, 1.0) as f64) * c.st.duration
}

/// The replay card (DEC-063), in window pixels.
pub struct EndCard {
    /// The card's surface: what it holds, with room around it for the focus ring.
    pub rect: Rect,
    pub replay: Rect,
    pub caption: Rect,
    pub text: &'static str,
    /// The next item's button and its label, when playback stopped before the end of the queue.
    pub next: Option<(Rect, String)>,
}

/// Shown while playback has ended, except in the mini player and the photo view: a round Replay button over the
/// centre of the picture (of the cover in the audio view), "End of queue" or "Replay" under it, and "Next: …" under
/// that when the queue has a next item (with "Play the next file automatically" off). Kept clear of the bars.
pub fn end_card(c: &Ctx) -> Option<EndCard> {
    if c.st.phase != Phase::Ended || !c.has_media || c.mini || c.photo.is_some() {
        return None;
    }
    let next =
        c.st.queue_pos
            .and_then(|p| c.st.queue.get(p + 1))
            .map(|e| format!("Next: {}", e.display()));
    let text = if c.st.queue_finished() {
        "End of queue"
    } else {
        "Replay"
    };
    let (d, gap, cap_h, pill_h, pad) = (c.px(72.0), c.px(8.0), c.px(24.0), c.px(36.0), c.px(4.0));
    let w = c.px(360.0).min(c.w - c.px(32.0)).max(d);
    let h = d + gap + cap_h + if next.is_some() { c.px(16.0) + pill_h } else { 0.0 };
    let (ax, ay) = if c.st.kind == MediaKind::Audio {
        let l = art_layout(c);
        (
            l.rect.left + (l.cover.left + l.cover.right) / 2.0,
            l.rect.top + (l.cover.top + l.cover.bottom) / 2.0,
        )
    } else {
        (c.w / 2.0, c.h / 2.0)
    };
    // Above the bottom bar's shading, so that its caption is not darkened in a short window.
    let top = (ay - d / 2.0)
        .min(c.h - c.px(BOTTOM_SCRIM) - h)
        .max(c.px(TOP_H) + gap)
        .round();
    let left = (ax - w / 2.0).round().clamp(0.0, (c.w - w).max(0.0));
    let replay = rect((left + (w - d) / 2.0).round(), top, d, d);
    let caption = rect(left, top + d + gap, w, cap_h);
    let next = next.map(|label| {
        let pw = (c.measure(&label, &c.f.body_strong).ceil() + c.px(48.0)).clamp(c.px(160.0).min(w), w);
        let r = rect(
            (left + (w - pw) / 2.0).round(),
            caption.bottom + c.px(16.0),
            pw,
            pill_h,
        );
        (r, label)
    });
    Some(EndCard {
        rect: rect(left - pad, top - pad, w + 2.0 * pad, h + 2.0 * pad),
        replay,
        caption,
        text,
        next,
    })
}

/// The replay card, in window coordinates (the caller moves the origin to the card's surface).
pub fn draw_end(p: &Painter, c: &Ctx, e: &EndCard) {
    let r = e.replay;
    let (hover, pressed) = (c.hovered(Id::EndReplay), c.pressed(Id::EndReplay));
    let (cx, cy, rad) = (
        (r.left + r.right) / 2.0,
        (r.top + r.bottom) / 2.0,
        width(&r) / 2.0,
    );
    let fill = if pressed {
        Color::white(0.34)
    } else if hover {
        Color::white(0.22)
    } else {
        Color::black(0.5)
    };
    p.fill_circle(cx, cy, rad, fill);
    let ring = Color::white(if hover || pressed { 1.0 } else { 0.6 });
    p.stroke_circle(cx, cy, rad - c.px(1.0), ring, c.px(2.0));
    p.icon(glyph::REPLAY, &c.f.icon32, r, tokens::TEXT);
    if let Some(ctl) = c.control(Id::EndReplay) {
        focus_ring(p, c, ctl, (0.0, 0.0), rad);
    }
    p.text(
        e.text,
        &c.f.subtitle,
        e.caption,
        tokens::TEXT,
        DWRITE_TEXT_ALIGNMENT_CENTER,
    );
    if let (Some((_, label)), Some(ctl)) = (&e.next, c.control(Id::EndNext)) {
        draw_button(p, c, ctl, label, true);
    }
}

/// The size of a `w` × `h` cover drawn with its longer side `size` long: a cover that is not square keeps its shape.
fn cover_fit(w: u32, h: u32, size: f32) -> (f32, f32) {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    if w >= h {
        (size, (size * h / w).round().max(1.0))
    } else {
        ((size * w / h).round().max(1.0), size)
    }
}

/// Where the audio view's block sits (plans/02-ui.md §7.4): the cover's longer side at up to 40% of the window's
/// shorter side, the text to its right, or below it when the window is narrower than 720. Rectangles are relative to
/// `rect`.
pub struct ArtLayout {
    pub rect: Rect,
    pub cover: Rect,
    pub text: Rect,
    pub below: bool,
}

pub fn art_layout(c: &Ctx) -> ArtLayout {
    if c.mini {
        return mini_art_layout(c);
    }
    let top = content_top(c);
    let avail_h = (c.h - top - c.px(BOTTOM_SCRIM)).max(c.px(96.0));
    let Some(cv) = c.cover else {
        // The placeholder glyph, centred in the space between the bars.
        let s = c.px(96.0);
        let r = rect(
            ((c.w - s) / 2.0).round(),
            (top + (avail_h - s) / 2.0).round(),
            s,
            s,
        );
        return ArtLayout {
            rect: r,
            cover: rect(0.0, 0.0, s, s),
            text: rect(0.0, 0.0, 0.0, 0.0),
            below: false,
        };
    };
    let below = c.w < c.px(720.0);
    let size = (c.w.min(c.h) * 0.4)
        .min(avail_h - if below { c.px(110.0) } else { 0.0 })
        .max(c.px(64.0))
        .round();
    let (cw, ch) = cover_fit(cv.full.0, cv.full.1, size);
    let text_h = c.px(40.0 + 6.0 + 26.0 + 24.0);
    let text_w = if below {
        (c.w - c.px(48.0)).max(c.px(120.0))
    } else {
        (c.w * 0.36).min(c.px(480.0))
    };
    let gap = c.px(32.0);
    let (bw, bh) = if below {
        (cw.max(text_w), ch + c.px(16.0) + text_h)
    } else {
        (cw + gap + text_w, ch.max(text_h))
    };
    let x = ((c.w - bw) / 2.0).round();
    let y = (top + (avail_h - bh) / 2.0).round().max(top);
    let (cover, text) = if below {
        (
            rect(((bw - cw) / 2.0).round(), 0.0, cw, ch),
            rect(0.0, ch + c.px(16.0), bw, text_h),
        )
    } else {
        (
            rect(0.0, ((bh - ch) / 2.0).round(), cw, ch),
            rect(cw + gap, ((bh - text_h) / 2.0).round(), text_w, text_h),
        )
    };
    ArtLayout {
        rect: rect(x, y, bw.ceil(), bh.ceil()),
        cover,
        text,
        below,
    }
}

/// The same in the mini player: the whole cover as large as the window allows; without one the note, with what plays
/// under it.
fn mini_art_layout(c: &Ctx) -> ArtLayout {
    if let Some(cv) = c.cover {
        let (w, h) = (cv.full.0.max(1) as f32, cv.full.1.max(1) as f32);
        let s = (c.w / w).min(c.h / h);
        let (w, h) = ((w * s).round().max(1.0), (h * s).round().max(1.0));
        return ArtLayout {
            rect: rect(((c.w - w) / 2.0).round(), ((c.h - h) / 2.0).round(), w, h),
            cover: rect(0.0, 0.0, w, h),
            text: rect(0.0, 0.0, 0.0, 0.0),
            below: true,
        };
    }
    let (note, gap, side) = (c.px(64.0), c.px(4.0), c.px(12.0));
    let lines = if c.st.metadata.artist.is_empty() {
        c.px(24.0)
    } else {
        c.px(24.0 + 18.0)
    };
    let top = ((c.h - note - gap - lines) / 2.0).round().max(0.0);
    ArtLayout {
        rect: rect(0.0, 0.0, c.w, c.h),
        cover: rect(((c.w - note) / 2.0).round(), top, note, note),
        text: rect(side, top + note + gap, (c.w - 2.0 * side).max(1.0), lines),
        below: true,
    }
}

/// Area-average scaling of a BGRA picture (for reducing a large cover without shimmer).
fn scale_bgra(src: &[u8], w: u32, h: u32, dw: u32, dh: u32) -> Vec<u8> {
    let (dw, dh) = (dw.max(1), dh.max(1));
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for y in 0..dh {
        let (y0, y1) = (
            (y * h / dh) as usize,
            (((y + 1) * h).div_ceil(dh)).max(y * h / dh + 1).min(h) as usize,
        );
        for x in 0..dw {
            let (x0, x1) = (
                (x * w / dw) as usize,
                (((x + 1) * w).div_ceil(dw)).max(x * w / dw + 1).min(w) as usize,
            );
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            for sy in y0..y1 {
                let row = sy * w as usize * 4;
                for sx in x0..x1 {
                    let i = row + sx * 4;
                    for k in 0..4 {
                        acc[k] += src[i + k] as u32;
                    }
                    n += 1;
                }
            }
            let o = ((y * dw + x) * 4) as usize;
            for k in 0..4 {
                out[o + k] = (acc[k] / n.max(1)) as u8;
            }
        }
    }
    out
}

/// The audio view's backdrop at a quarter of the window's size (the compositor scales it up): the cover filling
/// it, blurred (radius 48 at full size), darkened by black 55%.
pub fn draw_art_backdrop(p: &Painter, c: &Ctx, w: f32, h: f32) {
    if let Some(cv) = c.cover {
        let (sw, sh, small) = cv.at_least(0);
        p.blurred_cover(small, *sw, *sh, rect(0.0, 0.0, w, h), 48.0 / 3.0 / 4.0);
        p.fill(rect(0.0, 0.0, w, h), Color::black(0.55));
    }
}

/// The audio view's block: the cover with rounded corners and a shadow, and title, artist and album; or the
/// placeholder glyph when the file has no cover.
pub fn draw_art(p: &Painter, c: &Ctx, l: &ArtLayout) {
    let md = &c.st.metadata;
    let Some(cv) = c.cover else {
        let note = if c.mini { &c.f.icon64 } else { &c.f.icon96 };
        p.icon(glyph::MUSIC, note, l.cover, tokens::TEXT3);
        // In a normal window the title stands above the bar.
        if c.mini {
            let t = l.text;
            let line = |y: f32, h: f32| rect(t.left, t.top + c.px(y), width(&t), c.px(h));
            for (s, font, r, colour) in [
                (c.title, &c.f.subtitle, line(0.0, 24.0), tokens::TEXT),
                (&md.artist, &c.f.caption, line(24.0, 18.0), tokens::TEXT2),
            ] {
                p.text(s, font, r, colour, DWRITE_TEXT_ALIGNMENT_CENTER);
            }
        }
        return;
    };
    let r = l.cover;
    let radius = if c.mini { 0.0 } else { c.px(8.0) };
    if !c.mini {
        p.shadow_round(r, radius, c.px(16.0));
    }
    let (w, h, px) = cv.at_least(width(&r) as u32);
    p.bitmap_round(px, *w, *h, r, radius);
    if c.mini {
        return;
    }
    let align = if l.below {
        DWRITE_TEXT_ALIGNMENT_CENTER
    } else {
        DWRITE_TEXT_ALIGNMENT_LEADING
    };
    let t = l.text;
    let tw = t.right - t.left;
    p.text(
        c.title,
        &c.f.display,
        rect(t.left, t.top, tw, c.px(40.0)),
        tokens::TEXT,
        align,
    );
    let mut y = t.top + c.px(46.0);
    for (s, font) in [
        (md.artist.as_str(), &c.f.subtitle),
        (md.album.as_str(), &c.f.body),
    ] {
        if !s.is_empty() {
            p.text(s, font, rect(t.left, y, tw, c.px(26.0)), tokens::TEXT2, align);
            y += c.px(26.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cover, cover_fit};

    #[test]
    fn a_cover_is_kept_no_larger_than_it_shows() {
        let plain = |w: u32, h: u32| (w, h, [10, 20, 30, 255].repeat((w * h) as usize));
        let sizes = |c: &Cover| c.sizes.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>();
        let large = Cover::new(plain(3000, 1500));
        assert_eq!(large.full, (3000, 1500));
        assert_eq!(sizes(&large), [(1024, 512), (512, 256), (256, 128), (128, 64)]);
        for (_, _, px) in &large.sizes {
            assert!(px.chunks(4).all(|p| p == [10, 20, 30, 255]));
        }
        // The next larger one, so that drawing it reduces by less than half.
        assert_eq!(large.at_least(513).0, 1024);
        assert_eq!(large.at_least(512).0, 512);
        assert_eq!(large.at_least(288).0, 512);
        assert_eq!(large.at_least(4000).0, 1024);
        assert_eq!(large.at_least(0).0, 128);
        // A small one stays as it came, and an upright one is measured by its height.
        assert_eq!(sizes(&Cover::new(plain(100, 100))), [(100, 100)]);
        assert_eq!(
            sizes(&Cover::new(plain(300, 600))),
            [(300, 600), (256, 512), (128, 256), (64, 128)]
        );
    }

    #[test]
    fn a_cover_keeps_its_shape() {
        assert_eq!(cover_fit(300, 300, 288.0), (288.0, 288.0));
        assert_eq!(cover_fit(640, 360, 288.0), (288.0, 162.0));
        assert_eq!(cover_fit(360, 640, 288.0), (162.0, 288.0));
        // A degenerate picture still gets a pixel.
        assert_eq!(cover_fit(10_000, 1, 288.0), (288.0, 1.0));
    }
}
