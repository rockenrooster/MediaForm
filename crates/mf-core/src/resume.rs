//! When to remember a position (plans/01-engine.md §7.4). MediaForm alone writes and deletes the engine's resume entries,
//! by this policy; the engine's own saving stays off (DEC-021, DEC-069).

use std::time::Duration;

/// Only files of five minutes or more are resumed, and only when the position is past the first minute
/// and before the last.
pub fn worth_remembering(duration: f64, position: f64) -> bool {
    duration.is_finite()
        && position.is_finite()
        && duration >= 300.0
        && position >= 60.0
        && position <= duration - 60.0
}

/// What to do with the current file's saved position before leaving it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// Write the position now.
    Write,
    /// Remove any saved position (short file, near the start or the end).
    Forget,
    /// Nothing to do (the setting is off, or nothing is loaded).
    Nothing,
}

pub fn on_leave(enabled: bool, loaded: bool, duration: f64, position: f64) -> Leave {
    if !enabled || !loaded {
        Leave::Nothing
    } else if worth_remembering(duration, position) {
        Leave::Write
    } else {
        Leave::Forget
    }
}

/// A crash or a power cut costs at most this much of a film.
pub const EVERY: Duration = Duration::from_secs(60);

/// What to do with the entry of a file that goes on playing, so that its place outlives a crash: the engine deletes the
/// entry it resumed from. It is written as soon as the position is worth it, when playback has just `paused`, and once a
/// minute; it goes when the position is no longer worth it (started over, or into the last minute). `written`: how long
/// ago that was, none while there is no entry.
pub fn while_playing(
    enabled: bool,
    loaded: bool,
    duration: f64,
    position: f64,
    paused: bool,
    written: Option<Duration>,
) -> Leave {
    match on_leave(enabled, loaded, duration, position) {
        Leave::Write if !paused && written.is_some_and(|t| t < EVERY) => Leave::Nothing,
        Leave::Forget if written.is_none() => Leave::Nothing,
        action => action,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playing_film_keeps_its_entry_up_to_date() {
        let ago = |s| Some(Duration::from_secs(s));
        let film = |at, paused, written| while_playing(true, true, 6000.0, at, paused, written);
        // Resumed at 50 minutes: the engine has just deleted the entry, so it is written at once, and then every minute.
        assert_eq!(film(3000.0, false, None), Leave::Write);
        assert_eq!(film(3001.0, false, ago(1)), Leave::Nothing);
        assert_eq!(film(3059.0, false, ago(59)), Leave::Nothing);
        assert_eq!(film(3060.0, false, ago(60)), Leave::Write);
        // A pause writes it whatever its age.
        assert_eq!(film(3010.0, true, ago(1)), Leave::Write);
        // Too early for an entry: nothing to write, and nothing to delete.
        assert_eq!(film(30.0, false, None), Leave::Nothing);
        assert_eq!(film(30.0, true, None), Leave::Nothing);
        // Started over, or into the last minute, with an entry on disk: it goes, once.
        assert_eq!(film(2.0, false, ago(5)), Leave::Forget);
        assert_eq!(film(5950.0, false, ago(5)), Leave::Forget);
        assert_eq!(film(5951.0, false, None), Leave::Nothing);
        // Never for a short file, before the file has loaded, or with the setting off.
        assert_eq!(
            while_playing(true, true, 200.0, 100.0, true, None),
            Leave::Nothing
        );
        assert_eq!(
            while_playing(true, false, 6000.0, 3000.0, true, None),
            Leave::Nothing
        );
        assert_eq!(
            while_playing(false, true, 6000.0, 3000.0, true, None),
            Leave::Nothing
        );
    }

    #[test]
    fn policy_table() {
        assert!(!worth_remembering(120.0, 60.0));
        assert!(!worth_remembering(600.0, 30.0));
        assert!(!worth_remembering(600.0, 560.0));
        assert!(worth_remembering(600.0, 300.0));
        assert!(worth_remembering(300.0, 120.0));
        assert!(!worth_remembering(f64::NAN, 100.0));
        assert_eq!(on_leave(true, true, 600.0, 300.0), Leave::Write);
        assert_eq!(on_leave(true, true, 100.0, 50.0), Leave::Forget);
        assert_eq!(on_leave(false, true, 600.0, 300.0), Leave::Nothing);
    }
}
