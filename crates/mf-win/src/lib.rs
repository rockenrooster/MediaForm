//! Windows helpers shared by `MediaForm.exe` and `mfcheck.exe`. Everything here that touches
//! Windows directly is `unsafe` underneath and safe to call.

pub mod crypto;
pub mod d3d;
pub mod http;
pub mod wide;

pub use wide::{from_wide, to_wide};
