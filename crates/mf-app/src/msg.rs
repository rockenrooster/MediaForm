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
