//! When to remember a position (plans/01-engine.md §7.4). The engine saves positions on quit and when
//! a file is replaced; this policy decides whether that save is kept.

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
    /// Write the position now (moving on with next or previous, which does not save by itself).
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

#[cfg(test)]
mod tests {
    use super::*;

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
