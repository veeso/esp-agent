#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use alloc::vec::Vec;
use core::fmt::Display;

use esp_agent::model::{Embedder, Model, Scratch};
use esp_agent::search::{Agent, Hit, Knowledge, SearchQuery};
use esp_backtrace as _;
use esp_bootloader_esp_idf::partitions::{PARTITION_TABLE_MAX_LEN, read_partition_table};
use esp_hal::flash::{Config as FlashConfig, Flash};
use esp_hal::main;
use esp_hal::time::Instant;
use example_common::board::{self, PROMPT, SerialInput};
use example_common::console::LineEditor;
use example_common::corpus::{CORPUS, TOP_K};
use example_common::{print, println, results};
use log::info;

extern crate alloc;

mod flash_map;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[main]
fn main() -> ! {
    // generator version: 1.4.0
    // generator parameters: -o esp32s3 -o esp32s3-wroom-2 -o alloc -o log -o esp-backtrace -o ci -o agents -o zed -o esp

    // ANCHOR: partition_find
    let (mut input, flash) = board::init_board();
    let mut flash =
        Flash::new(flash, FlashConfig::default()).expect("the bootloader identified the flash");
    let mut table_buffer = [0u8; PARTITION_TABLE_MAX_LEN];
    let table = read_partition_table(&mut flash, &mut table_buffer)
        .unwrap_or_else(|error| flash_hint(&mut input, error, "just run_s3_partition"));
    let Some(partition) = table.iter().find(|entry| entry.label_as_str() == "model") else {
        flash_hint(
            &mut input,
            "no partition is labelled `model`",
            "just run_s3_partition",
        );
    };
    // ANCHOR_END: partition_find

    // ANCHOR: partition_load
    // SAFETY: this is the only call, nothing writes the `model` partition while the firmware
    // runs, and the demo does not enable PSRAM, which would claim the same addresses.
    let bytes = unsafe { flash_map::map_flash(partition.offset(), partition.len()) };
    let model = match Model::from_bytes(bytes) {
        Ok(model) => model,
        Err(error) => flash_hint(&mut input, error, "just flash_model_s3"),
    };
    // ANCHOR_END: partition_load

    // Building the embedder copies nothing: the model stays in flash.
    let embedder = Embedder::new(model);
    info!(
        "model ready: {vocab_size} tokens x {dim} dims, {encoding} table in flash",
        vocab_size = model.vocab_size(),
        dim = model.dim(),
        encoding = model.encoding()
    );

    let mut knowledge = Knowledge::with_capacity(embedder, CORPUS.len());
    knowledge.extend(CORPUS.map(|text| (text, ())));
    let agent = Agent::new(model, &knowledge).expect("the corpus is embedded with the model");
    info!("indexed {count} sentences", count = CORPUS.len());

    println!();
    println!(
        "Type a question or a sentence and press Enter to find the closest indexed sentences."
    );
    println!("Indexed sentences:");
    CORPUS.iter().for_each(|text| println!("  - {text}"));
    println!();

    let mut editor = LineEditor::new();
    // Reused by every query, so searching does not touch the heap once they are warm.
    let mut scratch = Scratch::new();
    let mut hits = Vec::with_capacity(TOP_K);
    loop {
        print!("{PROMPT}");
        let line = board::read_line(&mut input, &mut editor);
        let query = line.text().trim();
        if query.is_empty() {
            continue;
        }
        answer(&agent, query, &mut scratch, &mut hits);
    }
}

/// Tells the user that the model is missing or unreadable and how to flash it, then keeps
/// the console quiet instead of panicking.
fn flash_hint(input: &mut SerialInput<'_>, reason: impl Display, command: &str) -> ! {
    println!("model partition: {reason}");
    println!("flash it with: {command}");
    let mut editor = LineEditor::new();
    loop {
        let _ = board::read_line(input, &mut editor);
    }
}

/// Searches `agent` for `query` and prints the [`TOP_K`] closest indexed sentences.
fn answer<'a>(
    agent: &Agent<'a, ()>,
    query: &str,
    scratch: &mut Scratch,
    hits: &mut Vec<Hit<'a, ()>>,
) {
    let start = Instant::now();
    agent
        .search(
            SearchQuery::new(query, TOP_K)
                .scratch(scratch)
                .context_hits(hits),
        )
        .expect("a semantic search cannot fail");
    let total_us = start.elapsed().as_micros();

    println!("{total_us} us");
    results::render_hits(hits, &CORPUS, |line| println!("{line}"));
    println!();
}
