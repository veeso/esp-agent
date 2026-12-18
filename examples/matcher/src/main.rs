#![no_std]
#![no_main]

use esp_agent::classifier::MatchDecision;
use esp_agent::{Embedder, Model, Query, model};
use esp_backtrace as _;
use esp_hal::main;
use example_common::board::{self, PROMPT};
use example_common::console::{LineEditor, SubmittedLine};
use example_common::{print, println};

mod routes;

esp_bootloader_esp_idf::esp_app_desc!();

// ANCHOR: agent
static USEM: Model = model!("../common/model", encoding = "int8-row");
static EMBEDDER: Embedder = Embedder::new(USEM);
// ANCHOR_END: agent

#[main]
fn main() -> ! {
    let mut input = board::init_serial();
    // ANCHOR: classifier_setup
    let classifier =
        routes::route_classifier(&EMBEDDER).expect("route examples fit the default limits");
    // ANCHOR_END: classifier_setup
    println!("Ask for diagnostics, a manual page, or a device action, such as 'turn on the pump'.");
    let mut editor = LineEditor::new();
    loop {
        print!("{PROMPT}");
        let SubmittedLine::Complete(request) = board::read_line(&mut input, &mut editor) else {
            println!("The request is too long. Enter a shorter request.");
            continue;
        };
        if request.trim().is_empty() {
            continue;
        }
        // ANCHOR: decide
        match classifier.decide(Query::new(&request), &routes::POLICY) {
            Ok(MatchDecision::Matched(route, evidence)) => {
                println!(
                    "{label:?} {score:.3}",
                    label = route.label,
                    score = route.score
                );
                if let Some(lead) = evidence.runner_up_margin {
                    println!("lead over the next route: {lead:.3}");
                }
            }
            Ok(MatchDecision::Ambiguous(routes, _)) => {
                print!("Did you mean");
                for (position, route) in routes.iter().enumerate() {
                    let joiner = if position == 0 { " " } else { " or " };
                    print!("{joiner}{label:?}", label = route.label);
                }
                println!("?");
            }
            Ok(MatchDecision::Unknown(reason, _)) => println!("Not supported: {reason}"),
            Err(error) => println!("Cannot decide: {error}"),
        }
        // ANCHOR_END: decide
    }
}
