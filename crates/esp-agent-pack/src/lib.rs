//! Compiles `esp-agent` models for `model!` and packs them into one image.
//!
//! This crate is an internal part of `esp-agent`, except for the `esp-agent-pack` command
//! it installs. The command turns a model folder into one file that firmware loads with
//! `Model::from_bytes`.
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

mod compile;
mod image;
#[cfg(any(test, feature = "test-util"))]
#[doc(hidden)]
pub mod test_util;

#[doc(hidden)]
pub use compile::{CompileError, CompiledModel, DEFAULT_MAX_CHARS_PER_WORD, compile};
pub use image::{HEADER_LEN, MAGIC, PackError, VERSION, pack};
