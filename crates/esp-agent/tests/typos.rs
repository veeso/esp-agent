//! Types every line of the home assistant with every mistake of one key.

extern crate alloc;

#[path = "../../../examples/common/src/console.rs"]
#[expect(dead_code, reason = "the test submits whole lines without the editor")]
mod console;
#[path = "../../../examples/home-assistant/src/home.rs"]
mod home;

use esp_agent::entity_resolution::TargetCatalog;
use esp_agent::model::{Embedder, Model, model};
use esp_agent::ranking::{LexicalConfig, Query, Ranking};
use esp_agent::turns::{
    CommandCandidate, CommandHandler, Conversation, DraftLimits, RuntimeVocabulary, TurnCommands,
    TurnOutcome, targets,
};

type TargetId = u32;

static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");

/// The rows of a QWERTY keyboard, where a finger can hit the next key.
const ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl;", "zxcvbnm,"];

/// What the home replies, and the state of both lamps.
type Reaction = (Option<String>, [Option<(bool, u8)>; 2]);

/// Says `lines` in a new conversation and returns the reaction to the last one.
fn react(lines: &[&str]) -> Reaction {
    let embedder = Embedder::new(USEM);
    let mut conversation = Conversation::builder(embedder)
        .context(2)
        .drafts(DraftLimits::default())
        .build();
    let mut home = home::Home::new(&embedder);
    let mut reply = None;
    for line in lines {
        let line = console::SubmittedLine::Complete((*line).into());
        reply = home.respond(&mut conversation, &line);
    }
    (
        reply,
        [home.state(home::Lamp::Desk), home.state(home::Lamp::Floor)],
    )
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
        let before = react(&[setup]).1;
        let expected = react(&[setup, line]);
        for typo in typos(line) {
            total += 1;
            let reaction = react(&[setup, &typo]);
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

#[test]
fn rejected_phrases_cannot_make_fallback_spelling_ambiguous() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
    enum Action {
        #[command("switch {target}")]
        On,
        #[command("swatch {target}")]
        Off,
    }

    static LIGHTS: TargetCatalog<TargetId> = targets! {
        device Lights = 1, "the lights" {}
    };

    let on = ("On", "switch {target}");
    let off = ("Off", "swatch {target}");
    for phrases in [&[on][..], &[on, off], &[off, on]] {
        let mut vocabulary = RuntimeVocabulary::<Action>::new();
        for &(name, phrase) in phrases {
            vocabulary.insert_explicit(name, phrase).unwrap();
        }
        let mut handler = CommandHandler::new(&LIGHTS, vocabulary, |action, ids: &[TargetId]| {
            Ok::<_, core::convert::Infallible>((action, ids.to_vec()))
        })
        .with_lexical_index(LexicalConfig::default())
        .unwrap();
        let mut conversation = Conversation::new(Embedder::new(USEM));
        let filter = |candidate: &CommandCandidate<'_>| {
            candidate.intent == "please switch" && !candidate.phrase_contains("swatch")
        };
        let lexical = |input| Query::new(input).with_ranking(Ranking::lexical());
        assert_eq!(
            conversation
                .turn(
                    lexical("please swtch the lights").filter(filter),
                    0.2,
                    &mut handler,
                )
                .unwrap(),
            TurnOutcome::Executed((Action::On, vec![1])),
            "{phrases:?}",
        );
        if phrases.len() == 2 {
            assert_eq!(
                conversation
                    .turn(lexical("please swtch the lights"), 0.2, &mut handler)
                    .unwrap(),
                TurnOutcome::Unrecognized,
                "{phrases:?}",
            );
            assert_eq!(
                conversation
                    .turn(
                        lexical("swatch the lights").filter(filter),
                        0.2,
                        &mut handler,
                    )
                    .unwrap(),
                TurnOutcome::Executed((Action::Off, vec![1])),
                "{phrases:?}",
            );
            assert_eq!(
                conversation
                    .turn(
                        lexical("please swatch the lights").filter(filter),
                        0.2,
                        &mut handler,
                    )
                    .unwrap(),
                TurnOutcome::Unrecognized,
                "{phrases:?}",
            );
        }
    }
}
