#![no_std]
#![no_main]

extern crate alloc;

mod answer;
mod manual;
mod routes;

use esp_agent::evidence::EvidenceExtractor;
use esp_agent::ranking::Query;
use esp_agent::{Embedder, Model, model};
use esp_backtrace as _;
use esp_hal::main;
use example_common::board::{self, PROMPT};
use example_common::console::{LineEditor, SubmittedLine};
use example_common::{print, println};

esp_bootloader_esp_idf::esp_app_desc!();

static USEM: Model = model!("../common/model", encoding = "int8-row");
static EMBEDDER: Embedder = Embedder::new(USEM);

#[main]
fn main() -> ! {
    let mut input = board::init_serial();
    let corpus = manual::index(&EMBEDDER);
    let extractor = EvidenceExtractor::new(&EMBEDDER);
    let router =
        routes::route_classifier(&EMBEDDER).expect("route examples fit the default limits");

    println!(
        "Indexed {count} passages of the PX-200 pump controller manual.",
        count = corpus.len()
    );
    println!(
        "Ask a question about the pump. The console prints an excerpt with its source bytes or says no evidence was returned. A request to act on the pump is not a question, so the console leaves it to the firmware."
    );
    println!("Try:");
    println!("  At what motor temperature does the pump stop?");
    println!("  What does error E42 mean?");
    println!("  How often should the impeller seal be replaced?");
    println!("  How do I start a firmware update?");
    println!("  What does the controller cost?");
    println!("  Turn off the pump");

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
        // ANCHOR: route
        if routes::is_device_action(&router, question) {
            println!("That is a device action, not a question about the manual.");
            continue;
        }
        // ANCHOR_END: route
        // ANCHOR: answer
        let candidates = corpus
            .search(Query::new(question), manual::TOP_K)
            .expect("a semantic search cannot fail");
        let evidence = extractor
            .extract(question, &candidates, manual::LIMITS)
            .expect("the limits are valid");
        answer::render(&evidence, |line| println!("{line}"));
        // ANCHOR_END: answer
    }
}
