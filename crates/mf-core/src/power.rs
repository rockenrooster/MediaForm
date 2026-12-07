//! What playback asks of the power manager (PLAN M4.5): keep the display on while a picture plays, keep the
//! system awake while sound plays, and ask for nothing while paused, ended or idle.

use crate::state::{MediaKind, Phase};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Nothing,
    System,
    Display,
}

pub fn keep_awake(phase: Phase, kind: MediaKind, minimized: bool) -> Keep {
    match phase {
        Phase::Playing => match kind {
            MediaKind::Video if !minimized => Keep::Display,
            MediaKind::Image => Keep::Nothing,
            _ => Keep::System,
        },
        _ => Keep::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playing_video_keeps_the_display_on() {
        assert_eq!(keep_awake(Phase::Playing, MediaKind::Video, false), Keep::Display);
    }

    #[test]
    fn minimised_video_and_audio_keep_only_the_system_awake() {
        assert_eq!(keep_awake(Phase::Playing, MediaKind::Video, true), Keep::System);
        assert_eq!(keep_awake(Phase::Playing, MediaKind::Audio, false), Keep::System);
    }

    #[test]
    fn nothing_while_paused_ended_idle_or_showing_a_picture() {
        for phase in [
            Phase::Paused,
            Phase::Ended,
            Phase::Idle,
            Phase::Failed,
            Phase::Loading,
        ] {
            assert_eq!(keep_awake(phase, MediaKind::Video, false), Keep::Nothing);
        }
        assert_eq!(keep_awake(Phase::Playing, MediaKind::Image, false), Keep::Nothing);
    }
}
