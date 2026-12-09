//! Board setup, serial console, and sample data shared by the example firmware.
//!
//! The chip is selected with one Cargo feature (`esp32s3`, `esp32s31`, `esp32c5`, `esp32c6`,
//! or `esp32p4`), which each example forwards from its own feature of the same name. The
//! `search` feature adds the sample sentences and the result printer of the search demos.

#![no_std]

extern crate alloc;

pub mod baseline;
pub mod board;
pub mod console;
#[cfg(feature = "search")]
pub mod corpus;
#[cfg(feature = "measure")]
pub mod measure;
pub mod output;
#[cfg(feature = "search")]
pub mod results;
