//! MediaForm's player logic: engine session, state, queue, resume, settings, logs and the
//! updater's rules. No window, no Direct3D, and no `unsafe`.
#![forbid(unsafe_code)]

pub mod options;
pub mod paths;

pub use options::{EngineConfig, OptionSpec, StartError, Started, start_core, startup_options};
pub use paths::{Paths, dev_instance};
