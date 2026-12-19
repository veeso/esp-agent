#![no_std]
#![no_main]

#[cfg(all(feature = "compare", not(feature = "esp32s3")))]
compile_error!("the packed-corpus `compare` feature requires `esp32s3`");

extern crate alloc;

mod answer;
#[cfg(feature = "compare")]
mod compare;
mod manuals;

use esp_agent::evidence::EvidenceExtractor;
use esp_agent::{Embedder, Model, Query, model};
use esp_backtrace as _;
use esp_hal::main;
use example_common::board::{self, PROMPT};
use example_common::console::{LineEditor, SubmittedLine};
use example_common::{print, println};

use crate::manuals::pack_manuals;

esp_bootloader_esp_idf::esp_app_desc!();

// ANCHOR: embedder
static USEM: Model = model!("../common/model", encoding = "int8-row");
static EMBEDDER: Embedder = Embedder::new(USEM);
// ANCHOR_END: embedder

#[main]
fn main() -> ! {
    let mut input = board::init_serial();
    #[cfg(feature = "compare")]
    let (heap_before, start) = (
        example_common::measure::heap_used(),
        esp_hal::time::Instant::now(),
    );
    // ANCHOR: pack
    let corpus = pack_manuals!(
        EMBEDDER,
        "../common/model",
        ["manuals/px-200.md", "manuals/vx-50.md"],
    )
    .expect("the manuals were packed with this model");
    // ANCHOR_END: pack
    #[cfg(feature = "compare")]
    compare::run(&EMBEDDER, &corpus, start.elapsed().as_millis(), heap_before);

    let extractor = EvidenceExtractor::new(&EMBEDDER);
    log::info!(
        "corpus ready: {passages} passages, {bytes} bytes in flash",
        passages = corpus.len(),
        bytes = corpus.as_bytes().len()
    );
    println!(
        "Searching {count} passages of the manuals below. They were chunked, embedded and indexed on the host, and the console searches them in flash.",
        count = corpus.len()
    );
    for document in corpus.documents() {
        println!("  {name}", name = document.name);
    }
    println!(
        "Ask a question about either product. The console prints an excerpt with its manual and source bytes, or says there is no evidence in the manuals."
    );
    println!("Try:");
    for prompt in manuals::TRY {
        println!("  {prompt}");
    }

    let mut editor = LineEditor::new();
    loop {
        print!("{PROMPT}");
        let SubmittedLine::Complete(question) = board::read_line(&mut input, &mut editor) else {
            println!("The question is too long. Enter a shorter question.");
            continue;
        };
        let question = question.trim();
        if question.is_empty() {
            continue;
        }
        // ANCHOR: answer
        let query = Query::new(question).with_ranking(manuals::RANKING);
        let candidates = corpus
            .search(query, manuals::TOP_K)
            .expect("the corpus holds a lexical index");
        let evidence = extractor
            .extract(question, &candidates, manuals::LIMITS)
            .expect("the limits are valid");
        answer::render(&corpus, &evidence, |line| println!("{line}"));
        // ANCHOR_END: answer
    }
}
