//! Checks the allocation contracts of the command parsers and catalog lookups.

#[path = "../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;

use allocation_counter::{allocations_during, peak_heap_during};
use esp_agent_entity_resolution::{Entity, EntityCatalog};
use esp_agent_model::{Model, model};
use esp_agent_ranking::Ranking;
use esp_agent_turns::{CommandCandidate, Embedder, TurnQuery};

static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

#[test]
fn cue_checks_fold_whole_words_without_allocation() {
    use std::hint::black_box;

    let allocations = allocations_during(|| {
        let candidate = black_box(CommandCandidate::new(
            "(λέσβος), Straße",
            "(ΛΈΣΒΟΣ), STRASSE",
            false,
        ));
        assert!(candidate.intent_contains(black_box("ΛΈΣΒΟΣ")));
        assert!(candidate.phrase_contains(black_box("λέσβος")));
        assert!(candidate.intent_contains(black_box("STRASSE")));
        assert!(candidate.phrase_contains(black_box("Straße")));

        let candidate = black_box(CommandCandidate::new("λέσβος_2", "πΛΈΣΒΟΣ", false));
        assert!(!candidate.intent_contains(black_box("ΛΈΣΒΟΣ")));
        assert!(!candidate.phrase_contains(black_box("λέσβος")));
    });

    assert_eq!(allocations, 0);
}

#[test]
fn command_matcher_borrows_input_without_heap_allocation() {
    use esp_agent_turns::{TargetSelector, TurnCommands, vocabulary};
    #[derive(TurnCommands)]
    enum Op {
        #[command("read {target} at {sample}")]
        Read {
            sample: u8,
        },
        Stop,
    }
    let line = String::from("read météo at 7");
    assert_eq!(
        allocations_during(|| {
            let cmd = Op::parse_command(std::hint::black_box(&line)).unwrap();
            assert!(matches!(cmd.action, Op::Read { sample: 7 }));
            let TargetSelector::Explicit(target) = cmd.target else {
                panic!()
            };
            assert_eq!(target.as_ptr(), line[5..].as_ptr());
        }),
        0
    );

    let italian = vocabulary! {
        Op::Read { sample: u8 } => explicit ["leggi {target} a {sample}"];
        Op::Stop => previous ["fermati"];
    };
    let line = String::from("leggi météo a 7");
    assert_eq!(
        allocations_during(|| {
            let cmd = italian.parse(std::hint::black_box("Fermati!")).unwrap();
            assert!(matches!(cmd.action, Op::Stop));
            assert_eq!(cmd.target, TargetSelector::Previous);

            let cmd = italian.parse(std::hint::black_box(&line)).unwrap();
            assert!(matches!(cmd.action, Op::Read { sample: 7 }));
            let TargetSelector::Explicit(target) = cmd.target else {
                panic!("expected an explicit target")
            };
            assert_eq!(target, "météo");
            assert_eq!(target.as_ptr(), line[6..].as_ptr());
        }),
        0
    );
}

#[test]
fn dynamic_catalog_lookups_allocate_only_returned_target_lists() {
    use std::hint::black_box;

    let mut catalog = EntityCatalog::<u32, ()>::new();
    catalog
        .insert(Entity::new(1, "desk lamp").with_aliases(["desk one"]))
        .unwrap();
    catalog.insert(Entity::new(2, "floor lamp")).unwrap();
    catalog.insert_choice("lamp", [1, 2]).unwrap();
    catalog.insert_group(["all lights"], [1, 2]).unwrap();

    assert_eq!(
        allocations_during(|| {
            black_box(catalog.contains_selector(black_box(" THE LAMP?! ")));
        }),
        0,
        "contains_selector"
    );
    assert_eq!(
        allocations_during(|| {
            black_box(catalog.matches_target(1, black_box(" THE DESK ONE?! ")));
        }),
        0,
        "matches_target"
    );
    assert_eq!(
        allocations_during(|| {
            black_box(catalog.name(black_box(1)));
        }),
        0,
        "name"
    );

    for (selector, expected) in [
        (" THE UNKNOWN LAMP?! ", 0),
        (" THE DESK LAMP?! ", 1),
        (" THE LAMP?! ", 1),
        (" THE ALL LIGHTS?! ", 1),
    ] {
        assert_eq!(
            allocations_during(|| {
                black_box(catalog.resolve_targets(black_box(selector)));
            }),
            expected,
            "resolve_targets({selector:?})"
        );
    }
}

#[test]
fn runtime_vocabulary_parse_does_not_allocate() {
    use esp_agent_turns::{RuntimeVocabulary, TargetSelector, TurnCommands};
    #[derive(TurnCommands)]
    enum Op {
        #[command("stop {target}")]
        Stop,
        #[command("read {target} at {sample}")]
        Read { sample: u8 },
    }
    let mut words = RuntimeVocabulary::<Op>::new();
    words.insert_explicit("Stop", "spegni {target}").unwrap();
    words.insert_previous("Stop", "spegnila").unwrap();
    words
        .insert_explicit("Read", "leggi {target} a {sample}")
        .unwrap();
    let line = String::from("leggi météo a 7");

    let allocations = allocations_during(|| {
        let cmd = words.parse(std::hint::black_box("spegni Luna")).unwrap();
        assert!(matches!(cmd.action, Op::Stop));
        assert_eq!(cmd.target, TargetSelector::Explicit("Luna"));

        let cmd = words.parse(std::hint::black_box("Spegnila!")).unwrap();
        assert_eq!(cmd.target, TargetSelector::Previous);

        let cmd = words.parse(std::hint::black_box(&line)).unwrap();
        assert!(matches!(cmd.action, Op::Read { sample: 7 }));
        let TargetSelector::Explicit(target) = cmd.target else {
            panic!("expected an explicit target")
        };
        assert_eq!(target.as_ptr(), line[6..].as_ptr());
        assert!(words.parse(std::hint::black_box("niente")).is_none());
    });

    assert_eq!(allocations, 0);
}

#[test]
fn refusing_a_phrase_of_captures_stops_at_the_capture_limit() {
    use esp_agent_turns::{RuntimeVocabulary, TurnCommands, VocabularyError};
    #[derive(TurnCommands)]
    #[expect(dead_code, reason = "the test only offers phrases for the field")]
    enum Op {
        #[command("set {target} {a}")]
        Set { a: u8 },
    }
    let mut words = RuntimeVocabulary::<Op>::new();
    // As long as the default limits allow, and nothing but captures.
    let phrase = "{a}x".repeat(4096);

    let allocations = allocations_during(|| {
        assert_eq!(
            words.insert_previous("Set", &phrase),
            Err(VocabularyError::TooManyCaptures)
        );
    });

    assert!(allocations < 32, "{allocations} allocations");
}

#[test]
fn repeated_attached_units_do_not_allocate_candidate_lists() {
    use esp_agent_turns::{targets, vocabulary};

    #[derive(Debug, PartialEq, Eq)]
    enum Setting {
        Set { value: u8 },
    }
    let catalog = targets! { device Luna = 1, "Luna" {} };
    let words =
        vocabulary! { Setting::Set { value: u8 } => explicit ["hello {target} x{value}x"]; };
    let embedder = Embedder::new(TINY_2D);
    let count = |length| {
        let line = format!("fox Luna {}", "x".repeat(length));
        allocations_during(|| {
            assert_eq!(
                words
                    .parse_turn(
                        &line,
                        &embedder,
                        0.5,
                        &TurnQuery::new(Ranking::word_overlap()),
                        &catalog
                    )
                    .unwrap(),
                None
            )
        })
    };
    let short = count(64);
    let long = count(256);
    assert!(
        long <= short + 16,
        "{short} allocations for 64 characters, {long} for 256"
    );
}

#[test]
fn semantic_fallback_heap_does_not_grow_with_losing_phrases() {
    use esp_agent_turns::{RuntimeVocabulary, TurnCommands, targets};

    #[derive(Debug, PartialEq, Eq, TurnCommands)]
    enum Op {
        #[command("hello {target}")]
        Win,
        #[command("world {target}")]
        Lose,
    }
    let catalog = targets! { device Luna = 1, "Luna" {} };
    let mut words = RuntimeVocabulary::<Op>::new();
    words.insert_explicit("Win", "hello {target}").unwrap();
    let embedder = Embedder::new(TINY_2D);
    let peak = |words: &RuntimeVocabulary<Op>| {
        let line = "extra hello Luna";
        assert!(words.parse(line).is_none());
        peak_heap_during(|| {
            let command = words
                .parse_turn(
                    line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::semantic()),
                    &catalog,
                )
                .unwrap()
                .unwrap();
            assert_eq!(command.action, Op::Win);
        })
    };
    words.insert_explicit("Lose", "world {target} x0").unwrap();
    let small = peak(&words);
    for id in 10..110 {
        words
            .insert_explicit("Lose", &format!("world {{target}} x{id}"))
            .unwrap();
    }
    let large = peak(&words);
    assert!(
        large <= small + 32,
        "{small} bytes for two rows, {large} for 102"
    );
}
