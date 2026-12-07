//! Run-time loader and FFI for the libmpv engine (`libmpv-2.dll`).
//!
//! This crate is the only place with `unsafe` code that touches the engine. Everything it exposes
//! is safe: owned values, checked return codes, and a core that is destroyed only after its render
//! context. Declarations follow the headers vendored in `engine/include/mpv/` at the pinned commit.

pub mod handle;
pub mod loader;
pub mod node;
pub mod render;
pub mod sys;

pub use handle::{EndReason, Event, Format, Handle, MpvError};
pub use loader::{EngineError, LoadInfo};
pub use node::Node;
pub use render::{RenderContext, Renderer};
