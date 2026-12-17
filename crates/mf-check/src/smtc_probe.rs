//! `mfcheck smtc-probe` (plans/03-platform-release.md §2, gate G4.2): starts an off-screen development instance
//! with the media controls enabled, finds its session through the system's session manager, checks title,
//! artist, cover picture and status, and pauses and resumes it from outside. The session is visible in the Windows media
//! overlay for the few seconds the probe runs.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

fn find(
    mgr: &GlobalSystemMediaTransportControlsSessionManager,
    id: &str,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    let sessions = mgr.GetSessions().ok()?;
    (0..sessions.Size().ok()?)
        .filter_map(|i| sessions.GetAt(i).ok())
        .find(|s| {
            s.SourceAppUserModelId()
                .map(|a| a.to_string_lossy() == id)
                .unwrap_or(false)
        })
}

fn status(s: &GlobalSystemMediaTransportControlsSession) -> Option<Status> {
    s.GetPlaybackInfo().ok()?.PlaybackStatus().ok()
}

fn wait_status(s: &GlobalSystemMediaTransportControlsSession, want: Status) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if status(s) == Some(want) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

pub fn run(root: &Path) -> i32 {
    let exe = root.join("target").join("release").join("MediaForm.exe");
    let clip = root
        .join("tools")
        .join("corpus")
        .join("out")
        .join("tracks")
        .join("cover.mp3");
    let mut child = match Command::new(&exe)
        .arg(&clip)
        .env("MEDIAFORM_DEV", "smtc")
        .env("MEDIAFORM_DEV_OFFSCREEN", "1")
        .env("MEDIAFORM_DEV_SMTC", "1")
        .env("MEDIAFORM_ENGINE_DIR", root.join("engine").join("bin"))
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            println!("FAIL could not start MediaForm: {e}");
            return 1;
        }
    };
    let result = (|| -> Result<String, String> {
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .and_then(|op| op.join())
            .map_err(|e| format!("session manager: {e}"))?;
        let deadline = Instant::now() + Duration::from_secs(8);
        let session = loop {
            if let Some(s) = find(&mgr, "MediaForm.Dev.smtc") {
                break s;
            }
            if Instant::now() >= deadline {
                return Err("no MediaForm session appeared within 8 s".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        if !wait_status(&session, Status::Playing) {
            return Err(format!("status is {:?}, expected Playing", status(&session)));
        }
        let props = session
            .TryGetMediaPropertiesAsync()
            .and_then(|op| op.join())
            .map_err(|e| format!("media properties: {e}"))?;
        let title = props.Title().map(|t| t.to_string_lossy()).unwrap_or_default();
        let artist = props.Artist().map(|t| t.to_string_lossy()).unwrap_or_default();
        if title != "Corpus Title" || artist != "Corpus Artist" {
            return Err(format!("title {title:?}, artist {artist:?}"));
        }
        // The cover comes from the file's shell thumbnail, fetched after the title (DEC-066).
        let deadline = Instant::now() + Duration::from_secs(5);
        let picture_bytes = loop {
            let bytes = session
                .TryGetMediaPropertiesAsync()
                .and_then(|op| op.join())
                .and_then(|p| p.Thumbnail())
                .and_then(|t| t.OpenReadAsync()?.join())
                .and_then(|s| s.Size())
                .unwrap_or(0);
            if bytes > 0 || Instant::now() >= deadline {
                break bytes;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        if picture_bytes == 0 {
            return Err("the overlay shows no cover picture within 5 s".into());
        }
        let _ = session.TryPauseAsync().and_then(|op| op.join());
        if !wait_status(&session, Status::Paused) {
            return Err(format!("after pause the status is {:?}", status(&session)));
        }
        let _ = session.TryPlayAsync().and_then(|op| op.join());
        if !wait_status(&session, Status::Playing) {
            return Err(format!("after play the status is {:?}", status(&session)));
        }
        Ok(format!(
            "session found; title {title:?}, artist {artist:?}, cover picture {picture_bytes} bytes; paused and resumed from outside"
        ))
    })();
    for h in crate::firstframe::process_windows(child.id()) {
        // SAFETY: a posted close request to the instance we started.
        let _ = unsafe {
            windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                Some(h),
                windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                windows::Win32::Foundation::WPARAM(0),
                windows::Win32::Foundation::LPARAM(0),
            )
        };
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while !matches!(child.try_wait(), Ok(Some(_))) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    match result {
        Ok(m) => {
            println!("PASS smtc-probe: {m}");
            0
        }
        Err(e) => {
            println!("FAIL smtc-probe: {e}");
            1
        }
    }
}
