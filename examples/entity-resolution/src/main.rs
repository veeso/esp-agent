#![no_std]
#![no_main]

mod catalog;

use catalog::{Lamp, ROOMS, home, scoped_reference};
use esp_agent::entity_resolution::{EntityResolver, Resolution, ResolvePolicy};
use esp_agent::{Embedder, Model, Query, model};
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
    let mut resolver = EntityResolver::new(&EMBEDDER, home(), ResolvePolicy::DEFAULT)
        .expect("demo catalog fits the limits");
    println!("Rooms and devices:");
    for (room, label) in ROOMS {
        println!("  {label}:");
        for device in resolver
            .catalog()
            .iter()
            .filter(|device| device.scope == Some(room))
        {
            println!("    {name} ({id:?})", name = device.name, id = device.id);
        }
    }
    println!();
    println!(
        "Enter a lamp name, alias, or description. Use 'kitchen:' or 'living room:' to search one room."
    );
    println!("Try:");
    println!("  standing lamp");
    println!("  the lamp by the couch");
    println!("  main light");
    println!("  kitchen: main light");
    println!("  remove ceiling lamp (then try 'main light' again)");

    let mut editor = LineEditor::new();
    loop {
        print!("{PROMPT}");
        let SubmittedLine::Complete(line) = board::read_line(&mut input, &mut editor) else {
            println!("The query is too long. Enter a shorter query.");
            continue;
        };
        if line.trim().eq_ignore_ascii_case("remove ceiling lamp") {
            if resolver.remove(Lamp::Ceiling).is_some() {
                println!("Removed the ceiling lamp. Try 'main light' again.");
            } else {
                println!("The ceiling lamp is already gone.");
            }
            continue;
        }
        let (reference, scope) = scoped_reference(&line);
        if reference.is_empty() {
            continue;
        }
        match resolver.resolve(Query::new(reference), scope) {
            Ok(Resolution::Resolved(ids)) => println!("Resolved: {ids:?}"),
            Ok(Resolution::Ambiguous(ids)) => {
                println!("Ambiguous: {ids:?}. Try a room prefix or a more specific name.")
            }
            Ok(Resolution::Unknown(reason)) => println!("No match: {reason}"),
            Err(error) => println!("Cannot resolve: {error}"),
        }
    }
}
