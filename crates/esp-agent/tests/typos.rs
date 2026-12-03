//! Types every line of the home assistant with every mistake of one key.

extern crate alloc;

#[path = "../../../examples/semantic-search/src/console.rs"]
#[expect(dead_code, reason = "the test submits whole lines without the editor")]
mod console;
#[path = "../../../examples/semantic-search/src/home.rs"]
mod home;

use esp_agent::{Agent, Embedder, Knowledge, Model, model};

static POTION: Model = model!("../../examples/semantic-search/model");

/// The rows of a QWERTY keyboard, where a finger can hit the next key.
const ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl;", "zxcvbnm,"];

/// What the home replies, and the state of both lamps.
type Reaction = (Option<String>, [Option<(bool, u8)>; 2]);

/// Says `lines` in a new conversation and returns the reaction to the last one.
fn react(knowledge: &Knowledge<home::Action>, lines: &[&str]) -> Reaction {
    let mut agent = Agent::builder(POTION, knowledge)
        .context(2)
        .build()
        .unwrap();
    let mut home = home::Home::new();
    let mut reply = None;
    for line in lines {
        let line = console::SubmittedLine::Complete((*line).into());
        reply = home.respond(&mut agent, &line);
    }
    (reply, [home.state(home::DESK), home.state(home::FLOOR)])
}

/// Returns `line` with each letter missing, doubled, swapped, or replaced by a neighbor key.
fn typos(line: &str) -> Vec<String> {
    let mut typos = Vec::new();
    for (index, key) in line.char_indices().filter(|(_, ch)| ch.is_alphabetic()) {
        let (before, rest) = (&line[..index], &line[index + 1..]);
        typos.push(format!("{before}{rest}"));
        typos.push(format!("{before}{key}{key}{rest}"));
        if let Some(next) = rest
            .chars()
            .next()
            .filter(|ch| ch.is_alphabetic() && *ch != key)
        {
            typos.push(format!("{before}{next}{key}{after}", after = &rest[1..]));
        }
        for row in ROWS {
            let Some(column) = row.find(key) else {
                continue;
            };
            for neighbor in [column.checked_sub(1), Some(column + 1)] {
                if let Some(other) = neighbor.and_then(|column| row.chars().nth(column)) {
                    typos.push(format!("{before}{other}{rest}"));
                }
            }
        }
    }
    typos
}

#[test]
fn one_wrong_key_never_runs_another_command() {
    let knowledge = Knowledge::new(Embedder::new(POTION));
    let (mut total, mut refused) = (0, Vec::new());
    for (setup, line) in [
        ("", "turn on the lamp"),
        ("", "switch on the floor lamp"),
        ("", "turn on the living room lights"),
        ("", "dim the floor lamp"),
        ("", "dim the floor lamp to 30 percent"),
        ("turn on the desk lamp", "turn off the desk lamp"),
        ("turn on the floor lamp", "turn it off"),
        ("turn on the floor lamp", "dim it to 30 percent"),
        ("turn on the lamp", "the desk one"),
        ("turn on the lamp", "floor lamp"),
        ("turn on the lamp", "never mind"),
        ("dim the floor lamp", "37 percent"),
    ] {
        let before = react(&knowledge, &[setup]).1;
        let expected = react(&knowledge, &[setup, line]);
        for typo in typos(line) {
            total += 1;
            let reaction = react(&knowledge, &[setup, &typo]);
            if reaction != expected {
                assert_eq!(reaction.1, before, "{typo} ran another command");
                refused.push(typo);
            }
        }
    }
    assert!(
        refused.len() * 100 < total,
        "refused of {total}: {refused:?}"
    );
}
