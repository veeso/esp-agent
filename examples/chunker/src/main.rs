#![no_std]
#![no_main]

extern crate alloc;

mod manual;

use esp_agent::model::{Model, model};
use esp_agent::search::{Agent, SearchQuery};
use esp_backtrace as _;
use esp_hal::main;
use example_common::board::{self, PROMPT};
use example_common::console::{LineEditor, SubmittedLine};
use example_common::{print, println};

esp_bootloader_esp_idf::esp_app_desc!();

static USEM: Model = model!("../common/model", encoding = "int8-row");

#[main]
fn main() -> ! {
    let mut input = board::init_serial();
    let knowledge = manual::index(USEM);
    let agent = Agent::new(USEM, &knowledge).expect("the store is embedded with usem-500k-en");

    println!(
        "Indexed {count} passages of the SQLite guide. Try: {query}",
        query = manual::QUERY,
        count = knowledge.len()
    );
    let mut editor = LineEditor::new();
    loop {
        print!("{PROMPT}");
        let SubmittedLine::Complete(question) = board::read_line(&mut input, &mut editor) else {
            println!("The question is too long. Enter a shorter question.");
            continue;
        };
        if question.trim().is_empty() {
            continue;
        }
        // ANCHOR: trace
        for hit in agent
            .search(SearchQuery::new(question.trim(), 1))
            .expect("a semantic search cannot fail")
        {
            let manual::Payload {
                metadata,
                reference,
            } = hit.payload;
            println!(
                "{score:.3} document {doc}, passage {ordinal} {tag}, {reference}, bytes {start}..{end}",
                score = hit.score,
                doc = metadata.doc_id,
                ordinal = metadata.ordinal,
                tag = metadata.tag.unwrap_or("untagged"),
                start = metadata.range.start,
                end = metadata.range.end,
            );
            println!("{excerpt}", excerpt = &manual::TEXT[metadata.range.clone()]);
        }
        // ANCHOR_END: trace
    }
}
