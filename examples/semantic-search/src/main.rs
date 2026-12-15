#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use alloc::vec::Vec;

use esp_agent::model::{Embedder, Model, Scratch};
use esp_agent::search::{Agent, Hit, Knowledge, SearchQuery};
use esp_backtrace as _;
use esp_hal::main;
use esp_hal::time::Instant;
use example_common::board::{self, PROMPT};
use example_common::console::LineEditor;
use example_common::corpus::{CORPUS, TOP_K};
use example_common::{print, println, results};
use log::info;

extern crate alloc;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

/// The usem-500k-en static embedding model, embedded in the firmware image and read in place
/// from flash. The path is relative to this crate.
static USEM: Model = esp_agent::model::model!("../common/model", encoding = "int8-row");

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[main]
fn main() -> ! {
    // generator version: 1.4.0
    // generator parameters: -o esp32s3 -o esp32s3-wroom-2 -o alloc -o log -o esp-backtrace -o ci -o agents -o zed -o esp

    let mut input = board::init_serial();

    // Building the embedder copies nothing: the model stays in flash.
    let embedder = Embedder::new(USEM);
    info!(
        "model ready: {vocab_size} tokens x {dim} dims, {encoding} table in flash",
        vocab_size = USEM.vocab_size(),
        dim = USEM.dim(),
        encoding = USEM.encoding()
    );

    // The `hybrid` feature keeps a lexical index next to the vectors, so the search also
    // matches exact terms such as error codes.
    #[cfg(not(feature = "hybrid"))]
    // ANCHOR: search_store
    let mut knowledge = Knowledge::with_capacity(embedder, CORPUS.len());
    // ANCHOR_END: search_store
    #[cfg(feature = "hybrid")]
    let mut knowledge = Knowledge::with_capacity(embedder, CORPUS.len())
        .with_lexical_index(esp_agent::search::LexicalConfig::default());
    // ANCHOR: search_setup
    knowledge.extend(CORPUS.map(|text| (text, ())));
    let agent = Agent::new(USEM, &knowledge).expect("the corpus is embedded with usem-500k-en");
    // ANCHOR_END: search_setup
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
    #[cfg(feature = "hybrid")]
    let mut lexical = esp_agent::search::LexicalScratch::new();
    loop {
        print!("{PROMPT}");
        let line = board::read_line(&mut input, &mut editor);
        let query = line.text().trim();
        if query.is_empty() {
            continue;
        }
        #[cfg(not(feature = "hybrid"))]
        answer(&agent, query, &mut scratch, &mut hits);
        #[cfg(feature = "hybrid")]
        answer(&agent, query, &mut scratch, &mut hits, &mut lexical);
    }
}

#[cfg(not(feature = "hybrid"))]
// ANCHOR: search_answer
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
// ANCHOR_END: search_answer

/// Searches `agent` for `query` with hybrid ranking and prints the [`TOP_K`] closest indexed
/// sentences.
#[cfg(feature = "hybrid")]
fn answer<'a>(
    agent: &Agent<'a, ()>,
    query: &str,
    scratch: &mut Scratch,
    hits: &mut Vec<Hit<'a, ()>>,
    lexical: &mut esp_agent::search::LexicalScratch,
) {
    use esp_agent::search::{FusionConfig, SearchStrategy};

    let start = Instant::now();
    agent
        .search(
            SearchQuery::new(query, TOP_K)
                .with_strategy(SearchStrategy::Hybrid(FusionConfig::Weighted {
                    semantic_weight: 0.7,
                }))
                .scratch(scratch)
                .lexical_scratch(lexical)
                .context_hits(hits),
        )
        .expect("the store has a lexical index");
    let total_us = start.elapsed().as_micros();

    println!("{total_us} us");
    results::render_hits(hits, &CORPUS, |line| println!("{line}"));
    println!();
}
