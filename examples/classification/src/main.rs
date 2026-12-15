#![no_std]
#![no_main]

use esp_agent::model::{Embedder, Model, model};
use esp_agent::ranking::Query;
use esp_backtrace as _;
use esp_hal::main;
use example_common::board::{self, PROMPT};
use example_common::console::{LineEditor, SubmittedLine};
use example_common::{print, println};

mod faults;

esp_bootloader_esp_idf::esp_app_desc!();

static USEM: Model = model!("../common/model", encoding = "int8-row");

#[main]
fn main() -> ! {
    let mut input = board::init_serial();
    // ANCHOR: classifier_setup
    let embedder = Embedder::new(USEM);
    let classifier =
        faults::fault_classifier(&embedder).expect("fault examples fit the default limits");
    // ANCHOR_END: classifier_setup
    println!("Describe a technical fault, such as 'the bearing is making a strange noise'.");
    let mut editor = LineEditor::new();
    loop {
        print!("{PROMPT}");
        let SubmittedLine::Complete(report) = board::read_line(&mut input, &mut editor) else {
            println!("The fault report is too long. Enter a shorter report.");
            continue;
        };
        if report.trim().is_empty() {
            continue;
        }
        // ANCHOR: classify
        for result in classifier
            .classify(Query::new(&report), 2)
            .expect("a semantic ranking cannot fail")
        {
            println!("{:?} {:.3}", result.label, result.score);
        }
        // ANCHOR_END: classify
    }
}
