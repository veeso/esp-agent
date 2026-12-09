//! Prints the host baseline: configuration, fixture quality, allocations, and timings.
//!
//! Usage: `baseline_report [DIR]`, where `DIR` defaults to `target/criterion` and holds the
//! results of the last benchmark run.

use std::path::PathBuf;
use std::process::ExitCode;

use esp_agent::model::{Embedder, Scratch};
use esp_agent::search::{Agent, Knowledge};
use esp_agent::turns::Conversation;
use esp_agent_bench::baseline::{MODEL_REVISION, MODEL_SHA256, TOKENIZER_SHA256};
use esp_agent_bench::console::SubmittedLine;
use esp_agent_bench::corpus::{CORPUS, TOP_K};
use esp_agent_bench::home::Home;
use esp_agent_bench::{POTION, SENTENCE, quality, report};

// The counter replaces the global allocator of this binary only, never of the benchmarks.
#[path = "../../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;

/// Counts the allocations of the first call and of a second call that reuses its buffers.
fn first_and_warmed(mut call: impl FnMut()) -> (usize, usize) {
    let first = allocation_counter::allocations_during(&mut call);
    let warmed = allocation_counter::allocations_during(&mut call);
    (first, warmed)
}

fn configuration() -> String {
    let embedder = Embedder::new(POTION);
    let config = embedder.config();
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let rows = [
        (
            "Target",
            format!(
                "{arch}-{os}",
                arch = std::env::consts::ARCH,
                os = std::env::consts::OS
            ),
        ),
        ("Profile", profile.to_string()),
        ("Model revision", MODEL_REVISION.to_string()),
        ("model.safetensors SHA-256", MODEL_SHA256.to_string()),
        ("tokenizer.json SHA-256", TOKENIZER_SHA256.to_string()),
        ("max_length", config.max_length.to_string()),
        ("normalize", config.normalize.to_string()),
        ("Dimensions", POTION.dim().to_string()),
        ("Vocabulary size", POTION.vocab_size().to_string()),
        ("Corpus size", CORPUS.len().to_string()),
        ("Hits per search", TOP_K.to_string()),
    ];
    let mut table = String::from("### Configuration\n\n| Setting | Value |\n| --- | --- |\n");
    for (name, value) in rows {
        table.push_str(&format!("| {name} | {value} |\n"));
    }
    table
}

fn allocations() -> String {
    let embedder = Embedder::new(POTION);
    let mut scratch = Scratch::new();
    let mut out = vec![0.0; POTION.dim()];
    let embed = first_and_warmed(|| embedder.embed_with(SENTENCE, &mut scratch, &mut out));

    let mut knowledge = Knowledge::with_capacity(embedder, CORPUS.len());
    knowledge.extend(CORPUS.map(|text| (text, ())));
    let agent = Agent::new(POTION, &knowledge).expect("the corpus is embedded with POTION");
    let mut scratch = Scratch::new();
    let mut hits = Vec::with_capacity(TOP_K);
    let search = first_and_warmed(|| agent.search_with(SENTENCE, TOP_K, &mut scratch, &mut hits));

    let mut conversation = Conversation::builder(embedder).context(2).build();
    let mut home = Home::new();
    let line = SubmittedLine::Complete(String::from("turn on the desk lamp"));
    let turn = first_and_warmed(|| {
        let _ = home.respond(&mut conversation, &line);
    });

    let mut table =
        String::from("### Allocations\n\n| Path | First use | Warmed |\n| --- | ---: | ---: |\n");
    for (path, (first, warmed)) in [
        ("Embedder::embed_with (SENTENCE)", embed),
        ("Agent::search_with (8 texts, top 3)", search),
        ("Home::respond (\"turn on the desk lamp\")", turn),
    ] {
        table.push_str(&format!("| {path} | {first} | {warmed} |\n"));
    }
    table
}

fn main() -> ExitCode {
    let dir = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/criterion"), PathBuf::from);
    let timing = match report::markdown(&dir) {
        Ok(table) => table,
        Err(error) => {
            eprintln!("baseline_report: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut results = quality::run_search(POTION);
    results.extend(quality::run_turns(POTION));
    println!("## Host baseline\n");
    println!("{}", configuration());
    println!("{}", quality::markdown(&results));
    println!("{}", allocations());
    println!("### Timing\n\n{timing}");
    ExitCode::SUCCESS
}
