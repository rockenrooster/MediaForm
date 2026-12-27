//! Private window messages. Some ids are reserved for later milestones.
#![allow(dead_code)]

use windows::Win32::UI::WindowsAndMessaging::WM_APP;

/// The engine has events waiting (posted by its wake-up callback, coalesced).
pub const ENGINE_WAKE: u32 = WM_APP + 1;
/// The engine finished starting (result in the start-up slot).
pub const ENGINE_READY: u32 = WM_APP + 2;
/// The render thread has events waiting.
pub const VIDEO: u32 = WM_APP + 3;
/// A background task finished.
pub const TASK_DONE: u32 = WM_APP + 4;
/// Re-run layout (posted when a size change arrived re-entrantly).
pub const RELAYOUT: u32 = WM_APP + 5;
/// Media-key or taskbar command from another thread.
pub const COMMAND: u32 = WM_APP + 6;
/// `COMMAND` code for the update drill (development instances): check, then install if newer.
pub const DEV_UPDATE_NOW: usize = 100;
/// The interface's renderer is ready (result in the app's renderer slot).
pub const RENDERER: u32 = WM_APP + 7;
/// A later launch handed over paths (see `instance`).
pub const FORWARDED: u32 = WM_APP + 8;
/// A seek-bar thumbnail is ready (see `thumbs`).
pub const THUMB: u32 = WM_APP + 9;
/// Decoded photos are ready (see `photos`).
pub const PHOTO: u32 = WM_APP + 10;

/// Timer ids.
pub const TIMER_POSITION: usize = 1;
pub const TIMER_HIDE: usize = 2;
pub const TIMER_TOAST: usize = 3;
pub const TIMER_SPINNER: usize = 4;
pub const TIMER_COALESCE: usize = 5;
pub const TIMER_THUMB: usize = 6;
pub const TIMER_TOOLTIP: usize = 7;
pub const TIMER_UPDATE: usize = 8;
pub const TIMER_MISC: usize = 9;
/// One-shot: start-up work that may wait (accent colour, exact folders) when no first frame triggers it.
pub const TIMER_POST_START: usize = 10;
/// A visual that is fading out is detached once its animation has ended.
pub const TIMER_LEAVE: usize = 12;
/// Repaints the update banner's progress while the update downloads (DEC-055).
pub const TIMER_DOWNLOAD: usize = 13;
/// A held arrow in the photo view steps when its next step is due (plans/05-photos.md §3.3).
pub const TIMER_PHOTO_STEP: usize = 14;
/// The zoom has rested for 150 ms: decode the photo sharp for it.
pub const TIMER_PHOTO_ZOOM: usize = 15;
/// The slideshow's next photo.
pub const TIMER_SLIDESHOW: usize = 16;
/// One-shot: the picture's shape changed in the mini player (`fit_mini`).
pub const TIMER_FIT_MINI: usize = 17;
/// One-shot: the cover of the song before has stayed long enough (`App::cover_is_old`).
pub const TIMER_OLD_COVER: usize = 18;
/// One-shot: a song with a cover has started, and the news of its picture has not come (`App::ask_cover`).
pub const TIMER_COVER: usize = 19;
