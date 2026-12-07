//! MediaForm's player logic: engine session, state, queue, resume, settings, logs and the
//! updater's rules. No window, no Direct3D, and no `unsafe`.
#![forbid(unsafe_code)]

pub mod errors;
pub mod filetypes;
pub mod format;
pub mod lang;
pub mod log;
pub mod natural;
pub mod options;
pub mod paths;
pub mod player;
pub mod power;
pub mod props;
pub mod resume;
pub mod settings;
pub mod state;
pub mod update;

pub use options::{EngineConfig, OptionSpec, StartError, Started, start_core, startup_options};
pub use paths::{Paths, dev_instance};
pub use player::{OpenMode, Player};
pub use props::Prop;
pub use settings::Settings;
pub use state::{Effect, LoopMode, MediaKind, Phase, PlayerState, Track, reduce};
