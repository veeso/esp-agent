//! Board setup, serial console, and sample data shared by the example firmware.
//!
//! The chip is selected with one Cargo feature (`esp32`, `esp32c2`, `esp32c3`, `esp32c5`,
//! `esp32c6`, `esp32c61`, `esp32h2`, `esp32p4`, `esp32s2`, `esp32s3`, or `esp32s31`), which
//! each example forwards from its own feature of the same name. The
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
#[cfg(feature = "search")]
pub mod search_workload;
