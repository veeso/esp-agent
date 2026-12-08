//! Board setup, serial console, and sample data shared by the example firmware.
//!
//! The chip is selected with one Cargo feature (`esp32s3`, `esp32s31`, `esp32c5`, `esp32c6`,
//! or `esp32p4`), which each example forwards from its own feature of the same name.

#![no_std]

extern crate alloc;

pub mod board;
pub mod console;
pub mod corpus;
pub mod output;
pub mod results;
