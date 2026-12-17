//! Media keys and the Windows media overlay through the System Media Transport Controls
//! (plans/03-platform-release.md §2). Created on the first loaded file, never on the start-up path.
//! Its events arrive on thread-pool threads and only post a message to the UI thread.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use mf_core::PlayerState;
use mf_core::state::{MediaKind, Phase};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
    SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::FileProperties::{ThumbnailMode, ThumbnailType};
use windows::Storage::StorageFile;
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, Ref};

use crate::msg;

/// `msg::COMMAND` codes (wParam); a seek carries milliseconds in lParam.
pub const PLAY: usize = 1;
pub const PAUSE: usize = 2;
pub const STOP: usize = 3;
pub const NEXT: usize = 4;
pub const PREVIOUS: usize = 5;
pub const SEEK: usize = 6;

/// A file's picture for the overlay, from the worker that fetched it to the UI thread (`TASK_DONE` 6).
type ThumbSlot = Arc<Mutex<Option<(String, RandomAccessStreamReference)>>>;

pub struct Smtc {
    controls: SystemMediaTransportControls,
    hwnd: isize,
    status: Option<MediaPlaybackStatus>,
    display: (String, String, String, bool),
    buttons: (bool, bool),
    timeline: (f64, f64, Instant),
    /// The file the overlay's picture is for, the picture once fetched, and where the fetch leaves it.
    thumb_for: String,
    thumb: Option<RandomAccessStreamReference>,
    thumb_slot: ThumbSlot,
}

fn span(seconds: f64) -> TimeSpan {
    TimeSpan {
        duration: (seconds.max(0.0) * 10_000_000.0) as i64,
    }
}

impl Smtc {
    pub fn new(hwnd: HWND) -> Option<Smtc> {
        let interop =
            windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()
                .ok()?;
        // SAFETY: our own top-level window.
        let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd) }.ok()?;
        controls.SetIsEnabled(true).ok()?;
        let _ = controls.SetIsPlayEnabled(true);
        let _ = controls.SetIsPauseEnabled(true);
        let _ = controls.SetIsStopEnabled(true);
        let h = hwnd.0 as isize;
        let post = move |code: usize, lp: isize| {
            // SAFETY: posting to our own window from a thread-pool thread.
            let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), msg::COMMAND, WPARAM(code), LPARAM(lp)) };
        };
        let _ = controls.ButtonPressed(&TypedEventHandler::new(
            move |_: Ref<SystemMediaTransportControls>,
                  args: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                if let Some(a) = args.as_ref() {
                    let code = match a.Button()? {
                        SystemMediaTransportControlsButton::Play => PLAY,
                        SystemMediaTransportControlsButton::Pause => PAUSE,
                        SystemMediaTransportControlsButton::Stop => STOP,
                        SystemMediaTransportControlsButton::Next => NEXT,
                        SystemMediaTransportControlsButton::Previous => PREVIOUS,
                        _ => 0,
                    };
                    if code != 0 {
                        post(code, 0);
                    }
                }
                Ok(())
            },
        ));
        let _ = controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(
            move |_: Ref<SystemMediaTransportControls>,
                  args: Ref<PlaybackPositionChangeRequestedEventArgs>| {
                if let Some(a) = args.as_ref() {
                    let t = a.RequestedPlaybackPosition()?;
                    let ms = (t.duration / 10_000) as isize;
                    // SAFETY: posting to our own window from a thread-pool thread.
                    let _ = unsafe {
                        PostMessageW(Some(HWND(h as *mut _)), msg::COMMAND, WPARAM(SEEK), LPARAM(ms))
                    };
                }
                Ok(())
            },
        ));
        Some(Smtc {
            controls,
            hwnd: h,
            status: None,
            display: Default::default(),
            buttons: (false, false),
            timeline: (-1.0, -1.0, Instant::now()),
            thumb_for: String::new(),
            thumb: None,
            thumb_slot: Arc::new(Mutex::new(None)),
        })
    }

    /// Fetches the file's shell thumbnail (240, plans/03-platform-release.md §2) on a worker thread: the shell may read
    /// the file, which can be on a share that does not answer. A file without a picture of its own (the shell offers
    /// only its type's icon) leaves the overlay without one.
    fn fetch_thumbnail(&self, path: String) {
        let (h, slot) = (self.hwnd, self.thumb_slot.clone());
        let _ = std::thread::Builder::new()
            .name("mf-smtc-picture".into())
            .spawn(move || {
                // SAFETY: COM for the Storage calls on this thread. Not uninitialised: the picture outlives the thread.
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let picture = (|| -> windows::core::Result<Option<RandomAccessStreamReference>> {
                    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_str()))?.join()?;
                    let thumb = file
                        .GetThumbnailAsyncOverloadDefaultOptions(ThumbnailMode::SingleItem, 240)?
                        .join()?;
                    if thumb.Type()? != ThumbnailType::Image {
                        return Ok(None);
                    }
                    RandomAccessStreamReference::CreateFromStream(&thumb).map(Some)
                })();
                if let Ok(Some(picture)) = picture {
                    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((path, picture));
                    // SAFETY: posting to our own window.
                    let _ = unsafe {
                        PostMessageW(Some(HWND(h as *mut _)), msg::TASK_DONE, WPARAM(6), LPARAM(0))
                    };
                }
            });
    }

    /// The fetched picture arrived (`TASK_DONE` 6): shown if its file is still the one in the overlay.
    pub fn take_thumbnail(&mut self) {
        let Some((path, picture)) = self.thumb_slot.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        if path != self.thumb_for {
            return;
        }
        if let Ok(d) = self.controls.DisplayUpdater() {
            let _ = d.SetThumbnail(&picture);
            let _ = d.Update();
        }
        self.thumb = Some(picture);
    }

    /// Brings the overlay in line with the player: once per change, the timeline every 5 s while playing.
    pub fn update(&mut self, st: &PlayerState) {
        let status = match st.phase {
            Phase::Playing => MediaPlaybackStatus::Playing,
            Phase::Paused => MediaPlaybackStatus::Paused,
            Phase::Ended => MediaPlaybackStatus::Stopped,
            Phase::Loading | Phase::Starting => MediaPlaybackStatus::Changing,
            _ => MediaPlaybackStatus::Closed,
        };
        let status_changed = self.status != Some(status);
        if status_changed {
            let _ = self.controls.SetPlaybackStatus(status);
            self.status = Some(status);
        }
        let pos = st.queue_pos.unwrap_or(0);
        let buttons = (
            pos + 1 < st.queue.len() || !st.chapters.is_empty(),
            pos > 0 || !st.chapters.is_empty(),
        );
        if buttons != self.buttons {
            let _ = self.controls.SetIsNextEnabled(buttons.0);
            let _ = self.controls.SetIsPreviousEnabled(buttons.1);
            self.buttons = buttons;
        }
        if st.path != self.thumb_for && !st.path.is_empty() {
            self.thumb_for = st.path.clone();
            self.thumb = None;
            if !st.path.contains("://") {
                self.fetch_thumbnail(st.path.clone());
            }
        }
        let audio = st.kind == MediaKind::Audio;
        let display = (
            st.display_title(),
            st.metadata.artist.clone(),
            st.metadata.album.clone(),
            audio,
        );
        if display != self.display && !st.path.is_empty() {
            if let Ok(d) = self.controls.DisplayUpdater() {
                let _ = d.ClearAll();
                if audio {
                    let _ = d.SetType(MediaPlaybackType::Music);
                    if let Ok(m) = d.MusicProperties() {
                        let _ = m.SetTitle(&HSTRING::from(display.0.as_str()));
                        let _ = m.SetArtist(&HSTRING::from(display.1.as_str()));
                        let _ = m.SetAlbumTitle(&HSTRING::from(display.2.as_str()));
                    }
                } else {
                    let _ = d.SetType(MediaPlaybackType::Video);
                    if let Ok(v) = d.VideoProperties() {
                        let _ = v.SetTitle(&HSTRING::from(display.0.as_str()));
                    }
                }
                // `ClearAll` took the picture too.
                if let Some(picture) = self.thumb.as_ref() {
                    let _ = d.SetThumbnail(picture);
                }
                let _ = d.Update();
            }
            self.display = display;
        }
        // Timeline: on a change of length, a jump (seek), a status change, or every 5 s while playing.
        let (last_pos, last_dur, at) = self.timeline;
        let expected = last_pos
            + if status == MediaPlaybackStatus::Playing {
                at.elapsed().as_secs_f64() * st.speed
            } else {
                0.0
            };
        let jumped = (st.position - expected).abs() > 1.5;
        let stale = status == MediaPlaybackStatus::Playing && at.elapsed().as_secs() >= 5;
        if st.duration > 0.0 && (status_changed || jumped || stale || (st.duration - last_dur).abs() > 0.5) {
            if let Ok(t) = SystemMediaTransportControlsTimelineProperties::new() {
                let _ = t.SetStartTime(span(0.0));
                let _ = t.SetEndTime(span(st.duration));
                let _ = t.SetMinSeekTime(span(0.0));
                let _ = t.SetMaxSeekTime(span(if st.seekable { st.duration } else { 0.0 }));
                let _ = t.SetPosition(span(st.position));
                let _ = self.controls.UpdateTimelineProperties(&t);
            }
            self.timeline = (st.position, st.duration, Instant::now());
        }
    }
}
