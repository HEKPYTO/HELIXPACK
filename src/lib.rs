#![deny(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod archive;
pub mod cli;
pub mod codec;
pub mod error;
pub mod ffi;
pub mod format;
