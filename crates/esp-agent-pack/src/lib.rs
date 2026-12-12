//! Compiles `esp-agent` models for `model!` and packs them into one image.
//!
//! The `esp-agent-pack` command and [`pack_with`] turn a model folder into one file
//! that firmware loads with `Model::from_bytes`.
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

mod compile;
mod encode;
mod image;
#[cfg(any(test, feature = "test-util"))]
#[doc(hidden)]
pub mod test_util;

#[doc(hidden)]
pub use compile::{CompileError, CompiledModel, DEFAULT_MAX_CHARS_PER_WORD, compile};
#[doc(inline)]
pub use encode::Encoding;
#[doc(hidden)]
pub use encode::{EncodedTable, encode_table};
#[doc(hidden)]
pub use image::fingerprint;
pub use image::{HEADER_LEN, MAGIC, PackError, VERSION, pack, pack_with};
