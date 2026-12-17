//! Checks that firmware can switch the command vocabulary during a conversation.

use esp_agent_entity_resolution::{Entity, EntityCatalog, TargetCatalog, TargetLookup};
use esp_agent_model::{Model, model};
use esp_agent_ranking::{Query, Ranking};
use esp_agent_turns::{
    Command, CommandHandler, Conversation, Embedder, TargetSelector, TurnCommands, TurnHandler,
    TurnOutcome, TurnQuery, Vocabulary, targets, vocabulary,
};

type TargetId = u32;

static TINY: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");

// ANCHOR: catalog
static LAMPS: TargetCatalog<u32> = targets! {
    device Luna = 1, "Luna" {}
    device Sole = 2, "Sole" {}
    choose "lamp" from [Luna, Sole];
    group ["living room", "salotto"] = [Luna, Sole];
};
// ANCHOR_END: catalog

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Level(u8);

impl core::str::FromStr for Level {
    type Err = ();
    fn from_str(text: &str) -> Result<Self, ()> {
        let level = text.parse::<u8>().map_err(|_| ())?;
        (level <= 100).then_some(Self(level)).ok_or(())
    }
}

// ANCHOR: actions
#[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it", cancel("cancel", "never mind"))]
enum Action {
    #[command("turn on {target}", "turn {target} on")]
    TurnOn,
    #[command("turn off {target}", "turn {target} off")]
    TurnOff,
    #[command("dim {target} to {level}%")]
    SetBrightness { level: Level },
}
// ANCHOR_END: actions

include!("support/italian_vocabulary.rs");

fn previous(action: Action) -> Option<Command<'static, Action>> {
    Some(Command {
        action,
        target: TargetSelector::Previous,
    })
}

fn explicit(action: Action, target: &str) -> Option<Command<'_, Action>> {
    Some(Command {
        action,
        target: TargetSelector::Explicit(target),
    })
}

#[test]
fn vocabulary_phrases_match_the_whole_normalized_input() {
    for (line, expected) in [
        ("  SPEGNILA! ", previous(Action::TurnOff)),
        ("accendi  Luna .", explicit(Action::TurnOn, "Luna")),
        ("Basta così!", previous(Action::TurnOff)),
        ("Basta così!\u{2003}?", previous(Action::TurnOff)),
        // Literals fold ASCII case only, so an upper-case Ì is a different letter.
        ("BASTA COSÌ", None),
        ("spegnila adesso", None),
        ("accendila Luna", None),
        ("spegni", None),
        ("", None),
        (" .!? ", None),
    ] {
        assert_eq!(ITALIAN.parse(line), expected, "{line}");
    }
}

#[test]
fn vocabulary_captures_legacy_previous_word_as_an_explicit_target() {
    assert_eq!(ITALIAN.parse("accendi it"), explicit(Action::TurnOn, "it"));
    assert_eq!(
        Action::parse_command("turn on it"),
        previous(Action::TurnOn)
    );
    assert_eq!(
        Action::parse_command("turn on it! ?"),
        previous(Action::TurnOn)
    );
    assert_eq!(
        Action::parse_command("turn on Luna! ?"),
        explicit(Action::TurnOn, "Luna!")
    );
    assert_eq!(
        ITALIAN.parse("accendi Luna! ?"),
        explicit(Action::TurnOn, "Luna")
    );
}

#[test]
fn vocabulary_fields_convert_typed_values() {
    let dim = Action::SetBrightness { level: Level(40) };
    assert_eq!(ITALIAN.parse("Imposta Luna al 40%"), explicit(dim, "Luna"));
    assert_eq!(ITALIAN.parse("impostala al 40%"), previous(dim));
    assert_eq!(ITALIAN.parse("impostala al 140%"), None);
    assert_eq!(ITALIAN.parse("imposta Luna al tanto%"), None);
}

#[test]
fn vocabulary_converts_fields_by_name_not_capture_position() {
    #[derive(Debug, PartialEq, Eq)]
    enum Preset {
        Set { level: u8, enabled: bool },
    }

    let words = vocabulary! {
        Preset::Set { level: u8, enabled: bool } =>
            explicit ["imposta {target} a {enabled} con livello {level}"],
            previous ["impostala a {enabled} con livello {level}"];
    };
    for (input, target) in [
        (
            "imposta Luna a true con livello 42",
            TargetSelector::Explicit("Luna"),
        ),
        ("impostala a true con livello 42", TargetSelector::Previous),
    ] {
        assert_eq!(
            words.parse(input),
            Some(Command {
                action: Preset::Set {
                    level: 42,
                    enabled: true
                },
                target,
            }),
            "{input}"
        );
    }
}

#[test]
fn vocabulary_factory_uses_an_enclosing_type_parameter() {
    #[derive(Debug, PartialEq, Eq)]
    enum Dim<T> {
        Set { level: T },
    }

    fn italian<T: core::str::FromStr>() -> Vocabulary<Dim<T>> {
        vocabulary! {
            Dim::<T>::Set { level: T } => previous ["impostalo a {level}"];
        }
    }

    assert_eq!(
        italian::<u8>().parse("impostalo a 42"),
        Some(Command {
            action: Dim::Set { level: 42 },
            target: TargetSelector::Previous,
        })
    );
}

#[test]
fn previous_phrase_accepts_a_capture_as_the_entire_input() {
    #[derive(Debug, PartialEq, Eq)]
    enum Dim {
        Set { level: u8 },
    }

    static BARE_LEVEL: Vocabulary<Dim> = vocabulary! {
        Dim::Set { level: u8 } => previous ["{level}"];
    };
    assert_eq!(
        BARE_LEVEL.parse(" 255! "),
        Some(Command {
            action: Dim::Set { level: 255 },
            target: TargetSelector::Previous,
        })
    );
    assert_eq!(BARE_LEVEL.parse("256"), None);
    assert_eq!(BARE_LEVEL.parse(""), None);
}

#[test]
#[expect(non_upper_case_globals, reason = "match the generated binding names")]
fn vocabulary_bindings_do_not_resolve_to_caller_constants() {
    const __input: u8 = 4;
    const __found: u8 = 1;
    const __target: &str = "collision";
    const __index: usize = 0;
    const __part: &str = "collision";
    const __field_0: u8 = 2;
    const __esp_agent_vocabulary: u8 = 3;

    #[derive(Debug, PartialEq, Eq)]
    enum Op<const N: u8> {
        Off,
        Dim { level: u8 },
    }

    let words = vocabulary! {
        Op::<1>::Off => previous ["spegnila"];
        Op::<1>::Dim { level: u8 } => explicit ["imposta {target} al {level}%"];
    };
    assert_eq!(
        words.parse("spegnila").unwrap().target,
        TargetSelector::Previous
    );
    assert_eq!(
        words.parse("imposta Luna al 40%"),
        Some(Command {
            action: Op::Dim { level: 40 },
            target: TargetSelector::Explicit("Luna"),
        })
    );
    let _ = (__target, __index, __part, __field_0);

    let words: Vocabulary<Op<4>> = vocabulary! { Op::<__input>::Off => previous ["spegnila"] };
    assert_eq!(words.parse("spegnila").unwrap().action, Op::Off);
    let words: Vocabulary<Op<1>> = vocabulary! { Op::<__found>::Off => previous ["spegnila"] };
    assert_eq!(words.parse("spegnila").unwrap().action, Op::Off);
    let words: Vocabulary<Op<3>> = vocabulary! {
        Op::<__esp_agent_vocabulary>::Off => previous ["spegnila"]
    };
    assert_eq!(words.parse("spegnila").unwrap().action, Op::Off);
}

#[test]
#[expect(non_upper_case_globals, reason = "match generated binding names")]
fn vocabulary_resolves_constants_emitted_by_nested_macros() {
    const __found: usize = 3;
    const __field_0: usize = 3;
    macro_rules! setting {
        () => {
            __found
        };
    }
    macro_rules! field_setting {
        () => {
            __field_0
        };
    }

    #[derive(Debug, PartialEq, Eq)]
    struct Level<const N: usize>(u8);

    impl<const N: usize> core::str::FromStr for Level<N> {
        type Err = core::num::ParseIntError;

        fn from_str(text: &str) -> Result<Self, Self::Err> {
            text.parse().map(Self)
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Op<const N: usize> {
        Off,
        Dim { level: Level<N> },
    }

    static WORDS: Vocabulary<Op<3>> = vocabulary! {
        Op::<{ setting!() }>::Off => previous ["spegnila"];
        Op::<{ setting!() }>::Dim { level: Level<{ field_setting!() }> } =>
            previous ["impostala a {level}"];
    };
    assert_eq!(WORDS.parse("spegnila").unwrap().action, Op::Off);
    assert_eq!(
        WORDS.parse("impostala a 42").unwrap().action,
        Op::Dim { level: Level(42) }
    );
}

#[test]
fn vocabulary_accepts_an_associated_type_projection_alias() {
    #[derive(Debug, PartialEq, Eq)]
    enum Op {
        Dim { level: u8 },
    }

    trait ActionType {
        type Action;
    }

    struct Key<const N: usize>;

    impl ActionType for Key<3> {
        type Action = Op;
    }

    type Selected<const N: usize> = <Key<N> as ActionType>::Action;

    static WORDS: Vocabulary<Selected<3>> = vocabulary! {
        Selected::<3>::Dim { level: u8 } => previous ["impostala a {level}"];
    };
    assert_eq!(
        WORDS.parse("impostala a 42").unwrap().action,
        Op::Dim { level: 42 }
    );
}

#[test]
fn previous_phrase_requires_a_unique_valid_split() {
    #[derive(Debug, PartialEq, Eq)]
    enum Names<T> {
        Rename { first: String, second: T },
    }

    static OWNED: Vocabulary<Names<String>> = vocabulary! {
        Names::<String>::Rename { first: String, second: String } => previous ["rename it {first} / {second}"]
    };
    let vocabulary = OWNED;
    assert_eq!(vocabulary.parse("rename it a / b / c"), None);
    assert_eq!(
        vocabulary.parse("rename it a / b"),
        Some(Command {
            action: Names::Rename {
                first: String::from("a"),
                second: String::from("b"),
            },
            target: TargetSelector::Previous,
        })
    );

    let typed = vocabulary! {
        Names::<u8>::Rename { first: String, second: u8 } => previous ["rename it {first} / {second}"]
    };
    assert_eq!(
        typed.parse("rename it a / b / 7"),
        Some(Command {
            action: Names::Rename {
                first: String::from("a / b"),
                second: 7,
            },
            target: TargetSelector::Previous,
        })
    );
}

#[test]
fn previous_phrase_can_parse_eight_typed_fields() {
    #[derive(Debug, PartialEq, Eq)]
    enum Preset {
        Set {
            a: u8,
            b: u8,
            c: u8,
            d: u8,
            e: u8,
            f: u8,
            g: u8,
            h: u8,
        },
    }

    let vocabulary = vocabulary! {
        Preset::Set { a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8 } =>
            previous ["{a} {b} {c} {d} {e} {f} {g} {h}"];
    };
    assert_eq!(
        vocabulary.parse("1 2 3 4 5 6 7 8"),
        Some(Command {
            action: Preset::Set {
                a: 1,
                b: 2,
                c: 3,
                d: 4,
                e: 5,
                f: 6,
                g: 7,
                h: 8
            },
            target: TargetSelector::Previous,
        })
    );
}

#[test]
fn vocabulary_declines_input_two_entries_accept() {
    static OVERLAP: Vocabulary<Action> = vocabulary! {
        Action::TurnOn => explicit ["metti {target}"];
        Action::TurnOff => previous ["mettila via", "metti subito"], explicit ["metti {target} via"];
    };
    static PREVIOUS_FIRST: Vocabulary<Action> = vocabulary! {
        Action::TurnOff => previous ["mettila via", "metti subito"], explicit ["metti {target} via"];
        Action::TurnOn => explicit ["metti {target}"];
    };
    assert_eq!(OVERLAP.parse("metti Luna via"), None);
    assert_eq!(PREVIOUS_FIRST.parse("metti Luna via"), None);
    assert_eq!(OVERLAP.parse("metti subito"), None);
    assert_eq!(PREVIOUS_FIRST.parse("metti subito"), None);
    assert_eq!(
        OVERLAP.parse("metti Luna"),
        explicit(Action::TurnOn, "Luna")
    );
    assert_eq!(OVERLAP.parse("mettila via"), previous(Action::TurnOff));
}

#[test]
fn vocabulary_only_counts_overlapping_entries_with_valid_fields() {
    #[derive(Debug, PartialEq, Eq)]
    enum Setting {
        SetLevel { level: u8 },
        SetEnabled { enabled: bool },
    }

    let numeric_first = vocabulary! {
        Setting::SetLevel { level: u8 } => previous ["impostala a {level}"];
        Setting::SetEnabled { enabled: bool } => previous ["impostala a {enabled}"];
    };
    let boolean_first = vocabulary! {
        Setting::SetEnabled { enabled: bool } => previous ["impostala a {enabled}"];
        Setting::SetLevel { level: u8 } => previous ["impostala a {level}"];
    };
    for words in [numeric_first, boolean_first] {
        assert_eq!(
            words.parse("impostala a 7"),
            Some(Command {
                action: Setting::SetLevel { level: 7 },
                target: TargetSelector::Previous,
            })
        );
        assert_eq!(
            words.parse("impostala a true"),
            Some(Command {
                action: Setting::SetEnabled { enabled: true },
                target: TargetSelector::Previous,
            })
        );
    }
}

type Done = (Action, Vec<TargetId>);

fn run(action: Action, ids: &[TargetId]) -> Result<Done, ()> {
    Ok((action, ids.to_vec()))
}

fn done(action: Action, ids: &[TargetId]) -> TurnOutcome<Done, (), TargetId> {
    TurnOutcome::Executed((action, ids.to_vec()))
}

#[test]
fn turns_match_the_active_phrases_with_the_firmware_model() {
    let mut conversation = Conversation::new(Embedder::new(USEM));
    let mut handler = Action::handler(&LAMPS, run);

    for (input, expected) in [
        ("switch on Luna", done(Action::TurnOn, &[1])),
        ("switch off Sole", done(Action::TurnOff, &[2])),
        ("trun on Sole", done(Action::TurnOn, &[2])),
        ("set Sole to 75%", TurnOutcome::Unrecognized),
        ("set Sole to 150%", TurnOutcome::Unrecognized),
        ("set Sole to 7% or 75%", TurnOutcome::Unrecognized),
    ] {
        assert_eq!(
            conversation
                .turn(
                    Query::new(input).with_ranking(Ranking::word_overlap()),
                    0.20,
                    &mut handler
                )
                .unwrap(),
            expected,
            "{input}"
        );
    }
    // With the number removed, "set to %" scores between the two thresholds.
    assert_eq!(
        conversation
            .turn(
                Query::new("set Sole to 75%").with_ranking(Ranking::word_overlap()),
                0.16,
                &mut handler
            )
            .unwrap(),
        done(Action::SetBrightness { level: Level(75) }, &[2])
    );
}

#[test]
fn ranked_turns_keep_the_entire_selector() {
    let catalog = targets! {
        device Short = 1, "lamp" {}
        device Long = 2, "one two three four five six seven eight lamp" {}
    };
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let words = vocabulary! { Action::TurnOn => explicit ["hello {target}"]; };
    let mut handler = CommandHandler::new(&catalog, words, run);
    for verb in ["hello", "fox"] {
        let line = format!("{verb} one two three four five six seven eight lamp");
        assert_eq!(
            conversation
                .turn(
                    Query::new(&line).with_ranking(Ranking::word_overlap()),
                    0.5,
                    &mut handler
                )
                .unwrap(),
            done(Action::TurnOn, &[2])
        );
    }
}

#[test]
fn ranked_turns_preserve_punctuation_in_device_names() {
    let catalog = targets! {
        device James = 1, "James" {}
        device Possessive = 2, "James'" {}
        device Quoted = 3, "'James'" {}
        device Parenthesized = 4, "(James)" {}
    };
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let words = vocabulary! { Action::TurnOn => explicit ["hello {target}"]; };
    let mut handler = CommandHandler::new(&catalog, words, run);
    for (line, id) in [
        ("hello James'", 2),
        ("fox James'", 2),
        ("fox James', please", 2),
        ("fox James, please", 1),
        ("fox 'James', please", 3),
        ("fox (James), please", 4),
        ("fox “(James)”, please", 4),
    ] {
        assert_eq!(
            conversation
                .turn(
                    Query::new(line).with_ranking(Ranking::word_overlap()),
                    0.5,
                    &mut handler
                )
                .unwrap(),
            done(Action::TurnOn, &[id]),
            "{line}"
        );
    }
}

#[test]
fn ranked_turns_reject_an_extra_percentage() {
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let words = vocabulary! {
        Action::SetBrightness { level: Level } => explicit [
            "hello {target} to {level} percent", "hello {target} to {level}%"
        ];
    };
    let mut handler = CommandHandler::new(&LAMPS, words, run);
    for line in ["fox Luna to 75 percent", "fox Luna to 75%"] {
        assert_eq!(
            conversation
                .turn(
                    Query::new(line).with_ranking(Ranking::word_overlap()),
                    0.5,
                    &mut handler
                )
                .unwrap(),
            done(Action::SetBrightness { level: Level(75) }, &[1]),
            "{line}"
        );
    }
    for line in [
        "fox Luna to seventy percent or 75 percent",
        "fox Luna to 75 percent or seventy percent",
        "fox Luna to seventy percent or 75%",
        "fox Luna to 75% or seventy percent",
        "fox Luna to seventy% or 75 percent",
        "fox Luna to 75 percent or seventy%",
        "fox Luna to 75% or .5%",
        "fox Luna to .5% or 75%",
        "fox Luna to 75% or 1e2%",
        "fox Luna to 1e2% or 75%",
        "fox Luna to 75% or invalid%",
        "fox Luna to invalid% or 75%",
        "fox Luna to invalid%! or 75%",
        "fox Luna to invalid%. or 75%",
        "fox Luna to 75% or “invalid%”",
        "fox Luna to {invalid%} or 75%",
        "fox Luna to 75% or invalid ‘percent’",
        "fox Luna to {invalid percent} or 75%",
        "fox Luna to 75% or (50%)",
        "fox Luna to (50%) or 75%",
    ] {
        assert_eq!(
            conversation
                .turn(
                    Query::new(line).with_ranking(Ranking::word_overlap()),
                    0.5,
                    &mut handler
                )
                .unwrap(),
            TurnOutcome::Unrecognized,
            "{line}"
        );
    }
}

#[test]
fn ranked_turns_distinguish_unit_suffixes_from_ordinary_words() {
    let words = vocabulary! {
        Action::SetBrightness { level: Level } => explicit ["hello {target} {level}s", "hello {target} {level} seconds"];
    };
    let embedder = Embedder::new(TINY);
    for (line, expected) in [
        (
            "perhaps fox Luna 7s",
            explicit(Action::SetBrightness { level: Level(7) }, "Luna"),
        ),
        ("fox Luna 7 seconds or 1e2 seconds", None),
        ("fox Luna 7s or 1e2s", None),
    ] {
        assert_eq!(
            words
                .parse_turn(
                    line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &LAMPS
                )
                .unwrap(),
            expected,
            "{line}"
        );
    }
}

#[test]
fn ranked_turns_require_the_written_brightness_unit() {
    let mut conversation = Conversation::new(Embedder::new(USEM));
    let words = vocabulary! {
        Action::SetBrightness { level: Level } => explicit [
            "dim {target} to {level} percent", "dim {target} to {level}%"
        ];
    };
    let mut handler = CommandHandler::new(&LAMPS, words, run);
    for (unit, expected) in [
        ("%", done(Action::SetBrightness { level: Level(75) }, &[1])),
        (
            " percent",
            done(Action::SetBrightness { level: Level(75) }, &[1]),
        ),
        (" volts", TurnOutcome::Unrecognized),
        (" minutes", TurnOutcome::Unrecognized),
        ("%volts", TurnOutcome::Unrecognized),
    ] {
        let line = format!("set Luna to 75{unit}");
        assert_eq!(
            conversation
                .turn(
                    Query::new(&line).with_ranking(Ranking::word_overlap()),
                    0.20,
                    &mut handler
                )
                .unwrap(),
            expected,
            "{line}"
        );
    }
    let before_target = vocabulary! {
        Action::SetBrightness { level: Level } => explicit ["dim {level} percent on {target}"];
    };
    handler.set_vocabulary(before_target);
    for (unit, expected) in [
        (
            "percent",
            done(Action::SetBrightness { level: Level(75) }, &[1]),
        ),
        ("volts", TurnOutcome::Unrecognized),
    ] {
        let line = format!("set 75 {unit} on Luna");
        assert_eq!(
            conversation
                .turn(
                    Query::new(&line).with_ranking(Ranking::word_overlap()),
                    0.20,
                    &mut handler
                )
                .unwrap(),
            expected,
            "{line}"
        );
    }
}

#[test]
fn ranked_turns_count_previous_references_outside_device_names() {
    let catalog = targets! {
        device Luna = 1, "Luna" {}
        device Sole = 2, "Sole" {}
        device Kitchen = 3, "it lamp" {}
    };
    let mut conversation = Conversation::builder(Embedder::new(USEM))
        .context(2)
        .build();
    let mut handler = Action::handler(&catalog, run);
    assert_eq!(
        conversation
            .turn(
                Query::new("turn on Luna").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1])
    );
    for line in ["switch on it and Sole", "switch on Sole and it"] {
        assert_eq!(
            conversation
                .turn(
                    Query::new(line).with_ranking(Ranking::word_overlap()),
                    0.20,
                    &mut handler
                )
                .unwrap(),
            TurnOutcome::Unrecognized
        );
    }
    assert_eq!(
        conversation
            .turn(
                Query::new("switch on it lamp").with_ranking(Ranking::word_overlap()),
                0.20,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[3])
    );
}

#[test]
fn ranked_turns_prefer_known_words_in_any_declaration_order() {
    let mut conversation = Conversation::new(Embedder::new(TINY));
    for phrases in [
        ["hallo {target}", "hells {target}", "hello {target}"],
        ["hello {target}", "hells {target}", "hallo {target}"],
    ] {
        let mut words = esp_agent_turns::RuntimeVocabulary::<Action>::new();
        for phrase in phrases {
            words.insert_explicit("TurnOn", phrase).unwrap();
        }
        let mut handler = CommandHandler::new(&LAMPS, words, run);
        assert_eq!(
            conversation
                .turn(
                    Query::new("please hello Luna").with_ranking(Ranking::word_overlap()),
                    0.5,
                    &mut handler
                )
                .unwrap(),
            done(Action::TurnOn, &[1])
        );
    }
}

#[test]
fn ranked_turns_bound_field_validation_for_unbindable_input() {
    use core::sync::atomic::{AtomicUsize, Ordering};
    static PARSES: AtomicUsize = AtomicUsize::new(0);
    #[derive(Debug, PartialEq, Eq)]
    struct Number;
    impl core::str::FromStr for Number {
        type Err = core::num::ParseIntError;
        fn from_str(text: &str) -> Result<Self, Self::Err> {
            PARSES.fetch_add(1, Ordering::Relaxed);
            text.parse::<u8>().map(|_| Self)
        }
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Setting {
        Set {
            a: Number,
            b: Number,
            c: Number,
            d: Number,
            e: Number,
            f: Number,
            enabled: bool,
        },
    }
    let words = vocabulary! {
        Setting::Set { a: Number, b: Number, c: Number, d: Number, e: Number, f: Number, enabled: bool }
            => explicit ["hello {target} {a} {b} {c} {d} {e} {f} {enabled}"];
    };
    let line = format!("fox Luna{}", " 1".repeat(20));
    assert_eq!(
        words
            .parse_turn(
                &line,
                &Embedder::new(TINY),
                0.5,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        None
    );
    let calls = PARSES.load(Ordering::Relaxed);
    assert!(calls <= 1024, "{calls} field validations");
}

#[test]
fn semantic_score_accepts_equality_and_tracks_the_installed_vocabulary() {
    let embedder = Embedder::new(TINY);
    let cutoff =
        esp_agent_model::cosine_similarity(&embedder.embed("fox"), &embedder.embed("hello"));
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let words = vocabulary! { Action::TurnOn => explicit ["hello {target}"]; };
    let mut handler = CommandHandler::new(&LAMPS, words, run);

    assert_eq!(
        conversation
            .turn(
                Query::new("fox Luna").with_ranking(Ranking::word_overlap()),
                cutoff,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("fox Luna").with_ranking(Ranking::word_overlap()),
                cutoff.next_up(),
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("zzzzz Luna").with_ranking(Ranking::word_overlap()),
                0.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("Luna").with_ranking(Ranking::word_overlap()),
                0.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );

    let mut replacement = esp_agent_turns::RuntimeVocabulary::<Action>::new();
    replacement
        .insert_explicit("TurnOff", "world {target}")
        .unwrap();
    handler.set_vocabulary(replacement);
    assert_eq!(
        conversation
            .turn(
                Query::new("fox Luna").with_ranking(Ranking::word_overlap()),
                cutoff,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOff, &[1])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("hello Luna").with_ranking(Ranking::word_overlap()),
                0.5,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );
}

#[test]
fn semantic_score_distinguishes_aliases_from_competing_actions() {
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let aliases = vocabulary! {
        Action::TurnOn => explicit ["hello {target}", "hello hello {target}"];
    };
    let mut handler = CommandHandler::new(&LAMPS, aliases, run);
    assert_eq!(
        conversation
            .turn(
                Query::new("fox Luna").with_ranking(Ranking::word_overlap()),
                0.5,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1])
    );

    handler.set_vocabulary(vocabulary! {
        Action::TurnOn => explicit ["hello {target}"];
        Action::TurnOff => explicit ["world {target}"];
    });
    assert_eq!(
        conversation
            .turn(
                Query::new("fox Luna").with_ranking(Ranking::word_overlap()),
                0.5,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );
}

#[test]
fn invalid_winning_phrase_never_falls_back_to_another_action() {
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let words = vocabulary! {
        Action::SetBrightness { level: Level } => explicit ["hello {target} at {level}%"];
        Action::TurnOn => explicit ["fox {target}"];
    };
    let mut handler = CommandHandler::new(&LAMPS, words, run);
    for input in [
        "hello Luna please",
        "hello Luna at 150%",
        "hello Luna at -1%",
    ] {
        assert_eq!(
            conversation
                .turn(
                    Query::new(input).with_ranking(Ranking::word_overlap()),
                    0.5,
                    &mut handler
                )
                .unwrap(),
            TurnOutcome::Unrecognized,
            "{input}"
        );
    }
    assert_eq!(
        conversation
            .turn(
                Query::new("hello Luna at 40%").with_ranking(Ranking::word_overlap()),
                0.5,
                &mut handler
            )
            .unwrap(),
        done(Action::SetBrightness { level: Level(40) }, &[1])
    );
}

#[test]
fn semantic_turns_read_one_complete_target_from_the_line() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let words = vocabulary! { Action::TurnOn => explicit ["hello {target}"]; };
    let mut handler = CommandHandler::new(&LAMPS, words, run);
    for (input, expected) in [
        ("fox the living room", done(Action::TurnOn, &[1, 2])),
        ("fox please THE LUNA.", done(Action::TurnOn, &[1])),
        ("fox Luna and Sole", TurnOutcome::Unrecognized),
        ("fox 'Luna' or Sole", TurnOutcome::Unrecognized),
        (r#"fox Luna or "Sole""#, TurnOutcome::Unrecognized),
        ("fox Luna or “Sole”", TurnOutcome::Unrecognized),
        ("fox “Sole”, or Luna", TurnOutcome::Unrecognized),
        ("fox “Sole”. Or Luna", TurnOutcome::Unrecognized),
        ("fox (Luna) or Sole", TurnOutcome::Unrecognized),
        ("fox Sole or (Luna)", TurnOutcome::Unrecognized),
        ("fox “Sole”", done(Action::TurnOn, &[2])),
        ("fox [Luna], please", done(Action::TurnOn, &[1])),
        ("fox 'Luna'", done(Action::TurnOn, &[1])),
        ("fox Mars", TurnOutcome::Unrecognized),
        ("fox lamp", TurnOutcome::Clarify(vec![1, 2])),
    ] {
        assert_eq!(
            conversation
                .turn(
                    Query::new(input).with_ranking(Ranking::word_overlap()),
                    0.5,
                    &mut handler
                )
                .unwrap(),
            expected,
            "{input}"
        );
    }
}

#[test]
fn semantic_previous_phrase_cannot_discard_a_named_device() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let words = vocabulary! {
        Action::TurnOn => explicit ["world {target}"];
        Action::TurnOff => previous ["hello"];
    };
    let mut handler = CommandHandler::new(&LAMPS, words, run);
    assert_eq!(
        conversation
            .turn(
                Query::new("fox").with_ranking(Ranking::word_overlap()),
                0.5,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("world Luna").with_ranking(Ranking::word_overlap()),
                0.5,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("hullo hello").with_ranking(Ranking::word_overlap()),
                0.5,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOff, &[1])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("hello Sole").with_ranking(Ranking::word_overlap()),
                0.5,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );
}

#[test]
fn semantic_turns_decline_a_line_that_two_phrases_spell() {
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let words = vocabulary! {
        Action::TurnOn => explicit ["hello {target}"];
        Action::TurnOff => explicit ["{target} world"];
    };
    let mut handler = CommandHandler::new(&LAMPS, words, run);
    assert_eq!(
        conversation
            .turn(
                Query::new("hello Luna world").with_ranking(Ranking::word_overlap()),
                0.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );
}

#[test]
fn semantic_turns_correct_only_one_unambiguous_edit_of_a_command_word() {
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let words = vocabulary! {
        Action::TurnOn => explicit ["hello {target}"];
        Action::TurnOff => explicit ["hallo {target}"];
    };
    let mut handler = CommandHandler::new(&LAMPS, words, run);
    for (input, expected) in [
        ("helo Luna", done(Action::TurnOn, &[1])),
        ("hlelo Luna", done(Action::TurnOn, &[1])),
        ("hellos Luna", done(Action::TurnOn, &[1])),
        // Both command words are one edit away.
        ("hxllo Luna", TurnOutcome::Unrecognized),
        ("hllo Luna", TurnOutcome::Unrecognized),
        // A word too short to correct, and one that is two edits away.
        ("hel Luna", TurnOutcome::Unrecognized),
        ("hlo Luna", TurnOutcome::Unrecognized),
        ("hexxo Luna", TurnOutcome::Unrecognized),
    ] {
        assert_eq!(
            conversation
                .turn(
                    Query::new(input).with_ranking(Ranking::word_overlap()),
                    0.99,
                    &mut handler
                )
                .unwrap(),
            expected,
            "{input}"
        );
    }
}

#[test]
fn cancel_words_compete_with_command_words_during_spelling_correction() {
    let embedder = Embedder::new(USEM);
    let words = vocabulary! {
        cancel ["stop"];
        Action::TurnOn => explicit ["step {target}"];
    };
    for line in ["stop Luna", "stip Luna"] {
        assert_eq!(
            words
                .parse_turn(
                    line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &LAMPS
                )
                .unwrap(),
            None,
            "{line}"
        );
    }
}

#[test]
fn an_ambiguous_value_rejects_the_turn_in_either_alias_order() {
    #[derive(Debug, PartialEq, Eq)]
    enum Switch {
        Set { value: bool },
    }
    for words in [
        vocabulary! {
            Switch::Set { value: bool } => explicit ["hello {target} {value}", "hello {target} {value} now"];
        },
        vocabulary! {
            Switch::Set { value: bool } => explicit ["hello {target} {value} now", "hello {target} {value}"];
        },
    ] {
        assert_eq!(
            words
                .parse_turn(
                    "fox Luna true false now",
                    &Embedder::new(TINY),
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &LAMPS
                )
                .unwrap(),
            None
        );
    }
}

#[test]
fn ranked_turns_reject_conflicting_boolean_values_before_a_literal() {
    #[derive(Debug, PartialEq, Eq)]
    enum Switch {
        Set { enabled: bool },
    }
    let words = vocabulary! {
        Switch::Set { enabled: bool } => explicit [
            "hello {target} {enabled} now", "hello {target} val:{enabled} now",
        ];
    };
    let embedder = Embedder::new(TINY);
    for line in [
        "fox Luna true or false now",
        "fox Luna false or true now",
        "fox Luna val:true or false now",
        "fox Luna false now or val:true",
        "fox Luna true, or false now",
        "fox Luna false, or true now",
        r#"fox Luna "true" or false now"#,
        r#"fox Luna "false" or true now"#,
        "fox Luna 'false', or true now",
        "fox Luna (true) or false now",
        "fox Luna [false] or true now",
        "fox false then Luna true now",
        "fox true then Luna false now",
    ] {
        assert_eq!(
            words
                .parse_turn(
                    line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &LAMPS
                )
                .unwrap(),
            None,
            "{line}"
        );
    }
    assert_eq!(
        words
            .parse_turn(
                "fox Luna false now",
                &embedder,
                0.5,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        Some(Command {
            action: Switch::Set { enabled: false },
            target: TargetSelector::Explicit("Luna"),
        })
    );
}

#[test]
fn ranked_turns_consume_each_declared_boolean_literal_once() {
    #[derive(Debug, PartialEq, Eq)]
    enum Switch {
        Set { enabled: bool },
    }
    let words = vocabulary! {
        Switch::Set { enabled: bool } => explicit ["hello {target} from true to {enabled} now"];
    };
    let embedder = Embedder::new(TINY);
    for line in [
        "fox Luna from true to true or false now",
        "fox Luna from true to false or true now",
    ] {
        assert_eq!(
            words
                .parse_turn(
                    line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &LAMPS
                )
                .unwrap(),
            None,
            "{line}"
        );
    }
    assert_eq!(
        words
            .parse_turn(
                "fox Luna from true to false now",
                &embedder,
                0.5,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        Some(Command {
            action: Switch::Set { enabled: false },
            target: TargetSelector::Explicit("Luna"),
        })
    );
}

#[test]
fn ranked_turns_preserve_numeric_command_literals() {
    let words = vocabulary! { Action::TurnOn => explicit ["hello 2 {target}"]; };
    let embedder = Embedder::new(TINY);
    for (line, expected) in [
        ("please hello 2 Luna", explicit(Action::TurnOn, "Luna")),
        ("please hello 2 Luna 3", None),
        ("please hello 2 2 Luna", None),
        ("please hello Luna", None),
    ] {
        assert_eq!(
            words
                .parse_turn(
                    line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &LAMPS
                )
                .unwrap(),
            expected,
            "{line}"
        );
    }
}

#[test]
fn ranked_turns_preserve_names_similar_to_command_words() {
    #[derive(Debug, PartialEq, Eq)]
    enum Change {
        Rename { name: String },
        Ring,
    }
    let words = vocabulary! {
        Change::Rename { name: String } => explicit ["hello {target} #{name} end"];
        Change::Ring => explicit ["bell {target}", "ball {target}"];
    };
    let embedder = Embedder::new(TINY);
    assert_eq!(
        words
            .parse_turn(
                "fox Luna #Bill end",
                &embedder,
                0.5,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        Some(Command {
            action: Change::Rename {
                name: "Bill".into()
            },
            target: TargetSelector::Explicit("Luna"),
        })
    );
    assert_eq!(
        words
            .parse_turn(
                "fox bill Luna #Jill end",
                &embedder,
                0.5,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        None
    );
}

#[test]
fn ranked_turns_require_a_boundary_before_a_field_prefix() {
    let words = vocabulary! {
        Action::SetBrightness { level: Level } => explicit ["hello {target} ${level}"];
    };
    let embedder = Embedder::new(TINY);
    for (line, expected) in [
        (
            "fox Luna $75",
            explicit(Action::SetBrightness { level: Level(75) }, "Luna"),
        ),
        ("fox Luna -$75", None),
        ("fox Luna $-75", None),
    ] {
        assert_eq!(
            words
                .parse_turn(
                    line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &LAMPS
                )
                .unwrap(),
            expected,
            "{line}"
        );
    }
}

#[test]
fn ranked_turns_keep_command_words_attached_to_captures() {
    let before_target = vocabulary! { Action::TurnOn => explicit ["hello:{target}"]; };
    let after_target = vocabulary! { Action::TurnOn => explicit ["{target}:hello"]; };
    let embedder = Embedder::new(TINY);
    for (words, line) in [
        (before_target, "please hello:Luna"),
        (after_target, "Luna:hello please"),
    ] {
        assert_eq!(
            words
                .parse_turn(
                    line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &LAMPS
                )
                .unwrap(),
            explicit(Action::TurnOn, "Luna"),
            "{line}"
        );
    }

    let words = vocabulary! {
        Action::SetBrightness { level: Level } => explicit ["hello:{level} {target}"];
    };
    assert_eq!(
        words
            .parse_turn(
                "please hello:75 Luna",
                &embedder,
                0.5,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        explicit(Action::SetBrightness { level: Level(75) }, "Luna")
    );
}

#[test]
fn ranked_turns_accept_at_most_sixty_four_target_starts_or_ends() {
    let prefix = vocabulary! { Action::TurnOn => explicit ["hello :{target}"]; };
    let suffix = vocabulary! { Action::TurnOn => explicit ["hello {target}:"]; };
    let embedder = Embedder::new(TINY);
    for words in [prefix, suffix] {
        for (separators, expected) in [(60, explicit(Action::TurnOn, "Luna")), (61, None)] {
            let line = format!("fox please Luna x{}y", ":".repeat(separators));
            assert_eq!(
                words
                    .parse_turn(
                        &line,
                        &embedder,
                        0.5,
                        &TurnQuery::new(Ranking::word_overlap()),
                        &LAMPS
                    )
                    .unwrap(),
                expected,
                "{line}"
            );
        }
    }
}

#[test]
fn ranked_turns_accept_at_most_thirty_two_input_words() {
    let words = vocabulary! { Action::TurnOn => explicit ["hello {target}"]; };
    let embedder = Embedder::new(TINY);
    for (padding, expected) in [(30, explicit(Action::TurnOn, "Luna")), (31, None)] {
        let line = format!("fox {}Luna", "please ".repeat(padding));
        assert_eq!(
            words
                .parse_turn(
                    &line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &LAMPS
                )
                .unwrap(),
            expected
        );
    }
}

#[test]
fn ranked_turns_accept_at_most_six_words_in_a_value() {
    #[derive(Debug, PartialEq, Eq)]
    enum Change {
        Rename { name: String },
    }
    let words = vocabulary! {
        Change::Rename { name: String } => explicit ["hello {target} #{name} end"];
    };
    let embedder = Embedder::new(TINY);
    let name = "one two three four five six";
    assert_eq!(
        words
            .parse_turn(
                &format!("fox Luna #{name} end"),
                &embedder,
                0.5,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        Some(Command {
            action: Change::Rename { name: name.into() },
            target: TargetSelector::Explicit("Luna"),
        })
    );
    assert_eq!(
        words
            .parse_turn(
                &format!("fox Luna #{name} seven end"),
                &embedder,
                0.5,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        None
    );
}

#[test]
fn ranked_turns_require_command_evidence_outside_the_name() {
    #[derive(Debug, PartialEq, Eq)]
    enum Change {
        Rename { name: String },
    }
    let words = vocabulary! {
        Change::Rename { name: String } => explicit ["hello {name} {target}"];
    };
    let embedder = Embedder::new(TINY);
    let named = vocabulary! {
        Change::Rename { name: String } => explicit ["hello {target} #{name}"];
    };
    assert_eq!(
        named
            .parse_turn(
                "world Luna #hello",
                &embedder,
                0.65,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        None
    );
    for line in ["hello Luna", "fox Luna"] {
        assert_eq!(
            words
                .parse_turn(
                    line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &LAMPS
                )
                .unwrap(),
            None,
            "{line}"
        );
    }
    assert_eq!(
        words
            .parse_turn(
                "hello Alice Luna",
                &embedder,
                0.5,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        Some(Command {
            action: Change::Rename {
                name: "Alice".into()
            },
            target: TargetSelector::Explicit("Luna"),
        })
    );
}

#[test]
fn ranked_turns_preserve_units_between_fields() {
    #[derive(Debug, PartialEq, Eq)]
    enum Meter {
        Set { watts: u8, amps: u8 },
    }
    let words = vocabulary! {
        Meter::Set { watts: u8, amps: u8 } => explicit ["hello {target} {watts} watts {amps} amps"];
    };
    let embedder = Embedder::new(TINY);
    assert_eq!(
        words
            .parse_turn(
                "fox Luna 10 20 amps",
                &embedder,
                0.5,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        None
    );
    assert_eq!(
        words
            .parse_turn(
                "fox Luna 10 watts 20 amps",
                &embedder,
                0.5,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        Some(Command {
            action: Meter::Set {
                watts: 10,
                amps: 20
            },
            target: TargetSelector::Explicit("Luna"),
        })
    );
}

#[test]
fn ranked_turns_bind_a_target_joined_to_a_value() {
    let catalog = targets! {
        device Luna = 1, "Luna" {}
        device Desk = 2, "Luna:Desk" {}
    };
    let words = vocabulary! {
        Action::SetBrightness { level: Level } => explicit [
            "hello {target}:{level}%", "hello {level}%:{target}",
        ];
    };
    let embedder = Embedder::new(TINY);
    for (line, name) in [
        ("hello Luna:75%", "Luna"),
        ("please hello Luna:75%", "Luna"),
        ("fox Luna:75%", "Luna"),
        ("fox Luna:Desk:75%", "Luna:Desk"),
        ("fox 75%:Luna:Desk", "Luna:Desk"),
    ] {
        assert_eq!(
            words
                .parse_turn(
                    line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &catalog
                )
                .unwrap(),
            explicit(Action::SetBrightness { level: Level(75) }, name),
            "{line}"
        );
    }
}

#[test]
fn ranked_turns_require_the_winner_to_declare_the_target_separator() {
    let words = vocabulary! {
        Action::TurnOn => explicit ["hello {target}"];
        Action::SetBrightness { level: Level } => explicit ["world {target}:{level}%"];
    };
    assert_eq!(
        words
            .parse_turn(
                "please hello Luna:Desk",
                &Embedder::new(TINY),
                0.5,
                &TurnQuery::new(Ranking::word_overlap()),
                &LAMPS
            )
            .unwrap(),
        None
    );
}

#[test]
fn ranked_turns_bind_fields_joined_by_a_separator() {
    #[derive(Debug, PartialEq, Eq)]
    enum Window {
        Between { low: u8, high: u8 },
    }
    let words = vocabulary! {
        Window::Between { low: u8, high: u8 } => explicit [
            "hello {target} {low}-{high}", "hello {target} {low}.{high}",
        ];
    };
    let embedder = Embedder::new(TINY);
    for line in ["hello Luna 10-20", "fox Luna 10-20", "fox Luna 10.20"] {
        assert_eq!(
            words
                .parse_turn(
                    line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &LAMPS
                )
                .unwrap(),
            Some(Command {
                action: Window::Between { low: 10, high: 20 },
                target: TargetSelector::Explicit("Luna"),
            }),
            "{line}"
        );
    }
    for line in [
        "fox Luna 10- or -20",
        "fox Luna 10-20 or 30-40",
        "fox 30-40 Luna 10-20",
        "fox 30-40 Luna 10.20",
    ] {
        assert_eq!(
            words
                .parse_turn(
                    line,
                    &embedder,
                    0.5,
                    &TurnQuery::new(Ranking::word_overlap()),
                    &LAMPS
                )
                .unwrap(),
            None,
            "{line}"
        );
    }
}

#[test]
fn semantic_turns_bind_several_typed_values_in_phrase_order() {
    #[derive(Debug, PartialEq, Eq)]
    enum Window {
        Between { low: u8, high: u8 },
    }

    let mut conversation = Conversation::new(Embedder::new(TINY));
    let words = vocabulary! {
        Window::Between { low: u8, high: u8 } => explicit ["hello {target} from {low} to {high}", "hello {target} {low} {high}"];
    };
    let mut handler = CommandHandler::new(&LAMPS, words, |action: Window, ids: &[TargetId]| {
        Ok::<_, ()>((action, ids.to_vec()))
    });
    let between = |low, high| TurnOutcome::Executed((Window::Between { low, high }, vec![1]));
    for (input, expected) in [
        ("fox Luna 10 20", between(10, 20)),
        ("fox Luna 10 to 300", TurnOutcome::Unrecognized),
        ("fox Luna 10 20 30", TurnOutcome::Unrecognized),
        ("fox Luna 1.5 20", TurnOutcome::Unrecognized),
        ("fox 10 Luna 20", TurnOutcome::Unrecognized),
        ("fox Luna 10", TurnOutcome::Unrecognized),
    ] {
        assert_eq!(
            conversation
                .turn(
                    Query::new(input).with_ranking(Ranking::word_overlap()),
                    0.5,
                    &mut handler
                )
                .unwrap(),
            expected,
            "{input}"
        );
    }
}

#[test]
fn ranked_turns_never_read_a_typo_as_the_opposite_command() {
    let mut conversation = Conversation::builder(Embedder::new(USEM))
        .context(2)
        .build();
    let mut handler = Action::handler(&LAMPS, run);
    for input in ["turn of Luna", "turn Luna of", "no, Sole"] {
        assert_eq!(
            conversation
                .turn(
                    Query::new(input).with_ranking(Ranking::word_overlap()),
                    0.20,
                    &mut handler
                )
                .unwrap(),
            TurnOutcome::Unrecognized,
            "{input}"
        );
    }
    assert_eq!(
        conversation
            .turn(
                Query::new("turn on Luna").with_ranking(Ranking::word_overlap()),
                0.20,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1])
    );
    // The cancel words compete with the commands, and a cancel never dispatches.
    assert_eq!(
        conversation
            .turn(
                Query::new("cancel it").with_ranking(Ranking::word_overlap()),
                0.20,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("turn off it").with_ranking(Ranking::word_overlap()),
                0.20,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOff, &[1])
    );
}

#[test]
fn a_minimum_of_one_accepts_exact_commands_only() {
    let mut conversation = Conversation::new(Embedder::new(USEM));
    let mut handler = Action::handler(&LAMPS, run);
    for input in ["trun on Luna", "on turn Luna", "Luna turn on now"] {
        assert_eq!(
            conversation
                .turn(
                    Query::new(input).with_ranking(Ranking::word_overlap()),
                    1.0,
                    &mut handler
                )
                .unwrap(),
            TurnOutcome::Unrecognized,
            "{input}"
        );
    }
    assert_eq!(
        conversation
            .turn(
                Query::new("turn on Luna").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1])
    );
}

#[test]
fn a_pending_question_is_answered_before_a_ranked_command() {
    let mut conversation = Conversation::builder(Embedder::new(USEM))
        .context(2)
        .build();
    let mut handler = Action::handler(&LAMPS, run);
    assert_eq!(
        conversation
            .turn(
                Query::new("turn on the lamp").with_ranking(Ranking::word_overlap()),
                0.20,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 2])
    );
    // Not an answer, and not an exact command: the question stays open.
    assert_eq!(
        conversation
            .turn(
                Query::new("no, the floor lamp").with_ranking(Ranking::word_overlap()),
                0.20,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 2])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("switch off Luna").with_ranking(Ranking::word_overlap()),
                0.20,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 2])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("turn off Luna").with_ranking(Ranking::word_overlap()),
                0.20,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOff, &[1])
    );
}

#[test]
fn semantic_turns_ignore_a_comma_after_the_target() {
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let words = vocabulary! { Action::TurnOn => explicit ["hello {target}"]; };
    let mut handler = CommandHandler::new(&LAMPS, words, run);
    assert_eq!(
        conversation
            .turn(
                Query::new("fox Luna, hello").with_ranking(Ranking::word_overlap()),
                0.5,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("fox the living room; now").with_ranking(Ranking::word_overlap()),
                0.5,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1, 2])
    );
}

#[test]
fn exact_turns_respect_the_threshold_domain() {
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let mut handler = Action::handler(&LAMPS, run);
    assert_eq!(
        conversation
            .turn(
                Query::new("turn on Luna").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1])
    );
    for invalid in [-0.01, 1.01, f32::NAN, f32::INFINITY] {
        assert_eq!(
            conversation
                .turn(
                    Query::new("turn on Luna").with_ranking(Ranking::word_overlap()),
                    invalid,
                    &mut handler
                )
                .unwrap(),
            TurnOutcome::Unrecognized
        );
    }
}

#[test]
fn invalid_thresholds_still_allow_answering_and_cancelling_a_pending_question() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut handler = Action::handler(&LAMPS, run);
    for (reply, expected) in [
        ("Luna", done(Action::TurnOn, &[1])),
        ("cancel", TurnOutcome::Cancelled),
    ] {
        assert_eq!(
            conversation
                .turn(
                    Query::new("turn on the lamp").with_ranking(Ranking::word_overlap()),
                    1.0,
                    &mut handler
                )
                .unwrap(),
            TurnOutcome::Clarify(vec![1, 2])
        );
        assert_eq!(
            conversation
                .turn(
                    Query::new(reply).with_ranking(Ranking::word_overlap()),
                    f32::NAN,
                    &mut handler
                )
                .unwrap(),
            expected
        );
        assert!(!conversation.cancel());
    }
}

#[test]
fn italian_follow_ups_act_on_the_lamp_an_english_command_selected() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    // ANCHOR: switch
    let mut handler = CommandHandler::new(&LAMPS, Vocabulary::derived(), run);
    assert_eq!(
        conversation
            .turn(
                Query::new("Turn on Luna").with_ranking(Ranking::word_overlap()),
                0.20,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1])
    );

    handler.set_vocabulary(ITALIAN);
    assert_eq!(
        conversation
            .turn(
                Query::new("Spegnila! ?").with_ranking(Ranking::word_overlap()),
                0.20,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOff, &[1])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("Accendila").with_ranking(Ranking::word_overlap()),
                0.20,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("Turn off Luna").with_ranking(Ranking::word_overlap()),
                0.20,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    // ANCHOR_END: switch
}

#[test]
fn italian_follow_up_without_memory_needs_a_target() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut handler = CommandHandler::new(&LAMPS, ITALIAN, run);
    assert_eq!(
        conversation
            .turn(
                Query::new("Spegnila").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::NeedTarget
    );
}

#[test]
fn italian_follow_up_after_a_group_asks_which_lamp() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut handler = CommandHandler::new(&LAMPS, Vocabulary::derived(), run);
    assert_eq!(
        conversation
            .turn(
                Query::new("Turn on the living room").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1, 2])
    );
    handler.set_vocabulary(ITALIAN);
    assert_eq!(
        conversation
            .turn(
                Query::new("Spegnila").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 2])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("Luna").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOff, &[1])
    );
}

#[test]
fn italian_follow_up_only_offers_available_group_members() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut lamps = EntityCatalog::<TargetId, ()>::new();
    lamps.insert(Entity::new(1, "Luna")).unwrap();
    lamps.insert(Entity::new(2, "Sole")).unwrap();
    lamps.insert_group(["living room"], [1, 2]).unwrap();
    assert_eq!(
        conversation
            .turn(
                Query::new("Turn on the living room").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut CommandHandler::new(&lamps, Vocabulary::derived(), run)
            )
            .unwrap(),
        done(Action::TurnOn, &[1, 2])
    );

    lamps.remove(2).unwrap();
    let catalog: &dyn TargetLookup<Target = TargetId> = &lamps;
    let mut handler = CommandHandler::new(catalog, Vocabulary::derived(), run);
    handler.set_vocabulary(ITALIAN);
    assert_eq!(
        conversation
            .turn(
                Query::new("Spegnila").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("Luna").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOff, &[1])
    );
}

#[test]
fn italian_follow_up_keeps_the_last_successful_target_after_failure() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut handler =
        CommandHandler::new(&LAMPS, Vocabulary::<Action>::derived(), |action, ids| {
            if ids == [2] {
                Err("offline")
            } else {
                Ok((action, ids.to_vec()))
            }
        });
    assert_eq!(
        conversation
            .turn(
                Query::new("Turn on Luna").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOn, vec![1]))
    );
    handler.set_vocabulary(ITALIAN);
    assert_eq!(
        conversation
            .turn(
                Query::new("Accendi Sole").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Failed("offline")
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("Spegnila").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOff, vec![1]))
    );
}

#[test]
fn italian_follow_up_cannot_reuse_a_group_that_does_not_fit_in_memory() {
    for limit in [0, 1] {
        let mut conversation = Conversation::builder(Embedder::new(TINY))
            .context(limit)
            .build();
        let mut handler = CommandHandler::new(&LAMPS, Vocabulary::derived(), run);
        assert_eq!(
            conversation
                .turn(
                    Query::new("Turn on the living room").with_ranking(Ranking::word_overlap()),
                    1.0,
                    &mut handler
                )
                .unwrap(),
            done(Action::TurnOn, &[1, 2])
        );
        handler.set_vocabulary(ITALIAN);
        assert_eq!(
            conversation
                .turn(
                    Query::new("Spegnila").with_ranking(Ranking::word_overlap()),
                    1.0,
                    &mut handler
                )
                .unwrap(),
            TurnOutcome::NeedTarget,
            "context limit {limit}"
        );
    }
}

#[test]
fn pending_question_survives_a_language_switch() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut handler = CommandHandler::new(&LAMPS, Vocabulary::derived(), run);
    assert_eq!(
        conversation
            .turn(
                Query::new("Turn on the lamp").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 2])
    );
    handler.set_vocabulary(ITALIAN);
    assert_eq!(
        conversation
            .turn(
                Query::new("Sole").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[2])
    );
}

#[test]
fn switching_back_restores_the_derived_commands() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut handler = CommandHandler::new(&LAMPS, ITALIAN, run);
    assert_eq!(
        conversation
            .turn(
                Query::new("Accendi Luna").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOn, &[1])
    );
    handler.set_vocabulary(Vocabulary::derived());
    assert_eq!(
        conversation
            .turn(
                Query::new("Spegnila").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("Turn it off").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        done(Action::TurnOff, &[1])
    );
}

#[test]
fn derived_cancel_phrases_match_the_whole_normalized_input() {
    assert_eq!(Action::CANCEL, ["cancel", "never mind"]);
    let handler = Action::handler(&LAMPS, run);
    for input in ["never mind", "  NEVER MIND!? ", "Cancel."] {
        assert!(handler.cancels(input), "{input}");
    }
    for input in ["never", "never mind the lamp", "turn on Luna"] {
        assert!(!handler.cancels(input), "{input}");
    }
}

#[test]
fn a_language_switch_also_switches_the_cancel_phrases() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut handler = CommandHandler::new(&LAMPS, Vocabulary::derived(), run);

    assert_eq!(
        conversation
            .turn(
                Query::new("Turn on the lamp").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 2])
    );
    handler.set_vocabulary(ITALIAN);
    assert!(!handler.cancels("never mind"));
    assert_eq!(
        conversation
            .turn(
                Query::new("Lascia stare!").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Cancelled
    );
    handler.set_vocabulary(Vocabulary::derived());
    assert!(!handler.cancels("annulla"));
    assert!(handler.cancels("never mind"));
}

#[test]
fn cancel_hook_receives_the_dropped_action() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut cancelled = Vec::new();
    let mut handler = CommandHandler::new(&LAMPS, Vocabulary::derived(), run)
        .with_cancel(|pending| cancelled.push(pending));

    assert_eq!(
        conversation
            .turn(
                Query::new("Turn on the lamp").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 2])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("never mind").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Cancelled
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("cancel").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Cancelled
    );
    drop(handler);
    assert_eq!(cancelled, [Some(Action::TurnOn), None]);
}

mod without_prelude {
    #![no_implicit_prelude]

    use ::esp_agent_turns::{TurnCommands, vocabulary};

    #[derive(TurnCommands)]
    enum Action {
        #[command("hello {target}")]
        Hello,
    }

    #[test]
    fn both_macros_parse_without_the_prelude() {
        let words = vocabulary! { Action::Hello => explicit ["hello {target}"]; };
        ::core::assert!(Action::parse_command("hello Luna").is_some());
        ::core::assert!(words.parse("hello Luna").is_some());
    }
}
