//! Exercises the declarative catalog and command macros the way firmware uses them.

use esp_agent_entity_resolution::{
    Entity, EntityCatalog, TargetCatalog, TargetLookup, TargetMatch,
};
use esp_agent_ranking::{Query as RankQuery, Ranking};
use esp_agent_turns::{TurnQuery, target, targets};

type TargetId = u32;

static TINY: esp_agent_model::Model =
    esp_agent_model::model!("../esp-agent-model/tests/fixtures/tiny-2d");

fn embedder() -> esp_agent_turns::Embedder {
    esp_agent_turns::Embedder::new(TINY)
}

static LIGHTS: TargetCatalog<TargetId> = targets! {
    device Desk = 1, "desk lamp" { aliases ["near", "desk one"]; }
    device Floor = 2, "floor lamp" { aliases ["near"]; }
    choose "lamp" from [Desk, Floor];
    group ["room", "room lights"] = [Desk, Floor];
};

static DESK_ONLY: TargetCatalog<TargetId> = targets! { device Desk = 1, "desk lamp" {} };

static HALL_ONLY: TargetCatalog<TargetId> = targets! { device Hall = 3, "hall lamp" {} };

#[test]
fn catalog_distinguishes_commands_from_replies() {
    use TargetMatch::{Ambiguous, Missing, Resolved};
    for (input, expected) in [
        (" THE DESK LAMP?! ", Resolved(vec![1])),
        ("lamp", Ambiguous(vec![1, 2])),
        ("the ROOM lights", Resolved(vec![1, 2])),
        ("desk one", Missing),
    ] {
        assert_eq!(LIGHTS.resolve_targets(input), expected);
    }
    assert!(LIGHTS.matches_target(1, "the desk lamp"));
    assert!(LIGHTS.matches_target(1, "desk one"));
    assert!(!LIGHTS.matches_target(2, "desk one"));
    assert!([1, 2].iter().all(|&id| LIGHTS.matches_target(id, "near")));
    assert_eq!(LIGHTS.name(1), Some("desk lamp"));
    assert_eq!(LIGHTS.name(3), None);
}

use esp_agent_turns::{
    Command, CommandHandler, TargetSelector, TurnCommands, TurnHandler, Vocabulary,
};

#[derive(Debug, PartialEq, Eq)]
struct Level(u8);

impl core::str::FromStr for Level {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        let n = s.parse::<u8>().map_err(|_| ())?;
        (n <= 100).then_some(Self(n)).ok_or(())
    }
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(previous = "that")]
enum Op {
    #[command("dim {target} to {level}%", "dim {target} to {level} percent")]
    Dim {
        level: Level,
    },
    #[command("select {target}")]
    Select,
    #[command("select the {target}")]
    SelectNamed,
    Handwritten,
}

#[test]
fn commands_extract_validated_values_from_whole_input() {
    let _ = Op::Handwritten;
    for (line, target, n) in [
        ("DIM that to 0%!", TargetSelector::Previous, 0),
        ("dim it to 10%", TargetSelector::Explicit("it"), 10),
        (
            "dim entrée to hall to 100 percent",
            TargetSelector::Explicit("entrée to hall"),
            100,
        ),
    ] {
        assert_eq!(
            Op::parse_command(line),
            Some(Command {
                action: Op::Dim { level: Level(n) },
                target,
            })
        );
    }
    for line in [
        "dim  to 2%",
        "dim it to 101%",
        "dim it to 2% later",
        "select the desk",
        "Handwritten",
    ] {
        assert_eq!(Op::parse_command(line), None, "{line}");
    }
}

#[test]
fn adapter_preserves_callback_errors_and_rejects_unrelated_input() {
    let mut adapter = Op::handler(&LIGHTS, |_, ids: &[u32]| {
        assert_eq!(ids, &[2]);
        Err::<(), _>("offline")
    });
    assert!(
        adapter
            .parse(
                "unrelated",
                &embedder(),
                1.0,
                &TurnQuery::new(Ranking::word_overlap())
            )
            .unwrap()
            .is_none()
    );
    assert_eq!(
        adapter.resolve_targets("floor lamp"),
        TargetMatch::Resolved(vec![2])
    );
    assert!(adapter.matches_target(2, "near"));
    assert_eq!(adapter.dispatch(Op::Select, &[2]), Err("offline"));
}

#[test]
fn adapter_accepts_concrete_and_erased_catalog_references() {
    let catalog = LIGHTS;
    let reference = &catalog;
    let adapter = Op::handler::<_, _, (), ()>(&reference, |_, _| Ok(()));
    assert_eq!(
        adapter.resolve_targets("desk lamp"),
        TargetMatch::Resolved(vec![1])
    );
    assert_eq!(
        Op::handler(&&catalog, |_, _| Ok::<(), ()>(())).resolve_targets("floor lamp"),
        TargetMatch::Resolved(vec![2])
    );
    let lookup: &dyn TargetLookup<Target = TargetId> = &catalog;
    assert_eq!(
        Op::handler(lookup, |_, _| Ok::<(), ()>(())).resolve_targets("desk lamp"),
        TargetMatch::Resolved(vec![1])
    );
}

#[test]
fn derived_commands_do_not_shadow_a_firmware_vocabulary() {
    #[derive(Debug, PartialEq, Eq, TurnCommands)]
    #[commands(previous = "it")]
    enum Light {
        #[command("turn {target} off")]
        Off,
    }

    trait SpokenActions: Sized {
        fn vocabulary() -> Vocabulary<Self>;
    }

    impl SpokenActions for Light {
        fn vocabulary() -> Vocabulary<Self> {
            esp_agent_turns::vocabulary! { Light::Off => previous ["spegnila"]; }
        }
    }

    let dispatch = |_, _: &[u32]| Ok::<_, ()>(());
    let fixed = Light::handler(&LIGHTS, dispatch);
    let switchable = CommandHandler::new(&LIGHTS, Light::vocabulary(), dispatch);
    let off = Some(Command {
        action: Light::Off,
        target: TargetSelector::Previous,
    });
    assert_eq!(
        fixed
            .parse(
                "turn it off",
                &embedder(),
                1.0,
                &TurnQuery::new(Ranking::word_overlap())
            )
            .unwrap(),
        off
    );
    assert_eq!(
        fixed
            .parse(
                "spegnila",
                &embedder(),
                1.0,
                &TurnQuery::new(Ranking::word_overlap())
            )
            .unwrap(),
        None
    );
    assert_eq!(
        switchable
            .parse(
                "turn it off",
                &embedder(),
                1.0,
                &TurnQuery::new(Ranking::word_overlap())
            )
            .unwrap(),
        None
    );
    assert_eq!(
        switchable
            .parse(
                "spegnila",
                &embedder(),
                1.0,
                &TurnQuery::new(Ranking::word_overlap())
            )
            .unwrap(),
        off
    );
}

#[test]
fn default_handler_does_not_store_a_parser_pointer() {
    let fixed = Op::handler(&LIGHTS, |_, _: &[u32]| Ok::<_, ()>(()));
    assert_eq!(
        core::mem::size_of_val(&fixed),
        size_of::<&TargetCatalog<TargetId>>()
    );
}

#[test]
fn manual_turn_commands_can_override_the_handler() {
    struct Select;
    struct CustomHandler<'a, C: ?Sized, F>(&'a C, F);

    impl<C, F, S, E> TurnHandler<Select> for CustomHandler<'_, C, F>
    where
        C: TargetLookup + ?Sized,
        F: FnMut(Select, &[C::Target]) -> Result<S, E>,
    {
        type Target = C::Target;
        type Success = S;
        type Error = E;

        fn parse<'a>(
            &self,
            input: &'a str,
            _: &esp_agent_turns::Embedder,
            _: f32,
            _: &esp_agent_turns::TurnQuery<'_>,
        ) -> Result<Option<Command<'a, Select>>, esp_agent_ranking::SearchError> {
            Ok(input.strip_prefix("pick ").map(|target| Command {
                action: Select,
                target: TargetSelector::Explicit(target),
            }))
        }

        fn resolve_targets(&self, selector: &str) -> TargetMatch<C::Target> {
            self.0.resolve_targets(selector)
        }

        fn matches_target(&self, target: C::Target, reply: &str) -> bool {
            self.0.matches_target(target, reply)
        }

        fn dispatch(&mut self, action: Select, targets: &[C::Target]) -> Result<S, E> {
            (self.1)(action, targets)
        }
    }

    impl TurnCommands for Select {
        fn parse_command(input: &str) -> Option<Command<'_, Self>> {
            Some(Command {
                action: Select,
                target: TargetSelector::Explicit(input.strip_prefix("select ")?),
            })
        }

        fn handler<C, F, S, E>(
            catalog: &C,
            dispatch: F,
        ) -> impl TurnHandler<Self, Target = C::Target, Success = S, Error = E>
        where
            C: TargetLookup + ?Sized,
            F: FnMut(Self, &[C::Target]) -> Result<S, E>,
        {
            CustomHandler(catalog, dispatch)
        }
    }

    let dispatch = |_, _: &[TargetId]| Ok::<_, ()>(());
    let adapter = Select::handler(&LIGHTS, dispatch);
    let switchable = CommandHandler::new(&LIGHTS, Vocabulary::<Select>::derived(), dispatch);
    let target = Some(TargetSelector::Explicit("desk lamp"));
    for (input, direct, legacy, switched) in [
        ("select desk lamp", target, None, target),
        ("pick desk lamp", None, target, None),
    ] {
        assert_eq!(Select::parse_command(input).map(|cmd| cmd.target), direct);
        assert_eq!(
            adapter
                .parse(
                    input,
                    &embedder(),
                    1.0,
                    &TurnQuery::new(Ranking::semantic())
                )
                .unwrap()
                .map(|cmd| cmd.target),
            legacy
        );
        assert_eq!(
            switchable
                .parse(
                    input,
                    &embedder(),
                    1.0,
                    &TurnQuery::new(Ranking::semantic())
                )
                .unwrap()
                .map(|cmd| cmd.target),
            switched
        );
    }
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
enum Query {
    #[command("is {target} on?")]
    IsOn,
}

#[test]
fn pattern_punctuation_and_outer_spaces_do_not_block_a_match() {
    for (line, target) in [
        ("is it on", "it"),
        ("Is the lamp on?", "the lamp"),
        ("  is the lamp on ?! ", "the lamp"),
    ] {
        assert_eq!(
            Query::parse_command(line),
            Some(Command {
                action: Query::IsOn,
                target: TargetSelector::Explicit(target),
            }),
            "{line}"
        );
    }
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
enum Captures {
    #[command("switch {target}")]
    Switch {},
    #[command("set {{{g}}} {__parts} {c} {d} {e} {f} {a} on {target}")]
    Set {
        a: u8,
        __parts: u8,
        c: u8,
        d: u8,
        e: u8,
        f: u8,
        g: u8,
    },
    #[command("describe {target} as {label}")]
    Describe { label: String },
}

#[test]
fn commands_keep_named_fields_and_target_in_pattern_order() {
    assert_eq!(
        Captures::parse_command("switch desk"),
        Some(Command {
            action: Captures::Switch {},
            target: TargetSelector::Explicit("desk")
        })
    );
    assert_eq!(
        Captures::parse_command("set {7} 2 3 4 5 6 1 on floor lamp"),
        Some(Command {
            action: Captures::Set {
                a: 1,
                __parts: 2,
                c: 3,
                d: 4,
                e: 5,
                f: 6,
                g: 7
            },
            target: TargetSelector::Explicit("floor lamp")
        })
    );
    assert_eq!(
        Captures::parse_command("describe desk as near as possible"),
        None
    );
}

#[test]
fn typed_fields_prune_invalid_prefixes() {
    use core::str::FromStr;
    use core::sync::atomic::{AtomicUsize, Ordering};
    static CALLS: AtomicUsize = AtomicUsize::new(0);

    #[derive(Debug, PartialEq, Eq)]
    struct Number(u8);
    impl FromStr for Number {
        type Err = core::num::ParseIntError;
        fn from_str(text: &str) -> Result<Self, Self::Err> {
            CALLS.fetch_add(1, Ordering::Relaxed);
            text.parse().map(Self)
        }
    }
    #[derive(Debug, PartialEq, Eq, TurnCommands)]
    enum Op {
        #[command("set {target} {a} {b} {c} {d}")]
        Set {
            a: Number,
            b: Number,
            c: Number,
            d: Number,
        },
    }
    let target = "the lamp in the far corner of the living room by the door";
    let input = format!("set {target} 1 2 3 4");
    let expected = Some(Command {
        action: Op::Set {
            a: Number(1),
            b: Number(2),
            c: Number(3),
            d: Number(4),
        },
        target: TargetSelector::Explicit(target),
    });
    assert_eq!(Op::parse_command(&input), expected);
    let calls = CALLS.swap(0, Ordering::Relaxed);
    assert!(calls < 200, "{calls} derived field conversions");
    let mut words = esp_agent_turns::RuntimeVocabulary::<Op>::new();
    words
        .insert_explicit("Set", "set {target} {a} {b} {c} {d}")
        .unwrap();
    assert_eq!(words.parse(&input), expected);
    let calls = CALLS.load(Ordering::Relaxed);
    assert!(calls < 200, "{calls} field conversions");
}

#[test]
fn adapter_runs_a_complete_agent_turn() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};
    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let mut conversation = Conversation::new(Embedder::new(MODEL));
    let mut adapter = Op::handler(&LIGHTS, |action, ids| {
        assert_eq!(action, Op::Dim { level: Level(37) });
        assert_eq!(ids, &[1, 2]);
        Ok::<_, ()>("both dimmed")
    });
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("dim room to 37%").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut adapter
            )
            .unwrap(),
        TurnOutcome::Executed("both dimmed")
    );
}

#[test]
fn standard_handler_and_catalog_agree_on_spaced_trailing_punctuation() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};
    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let mut conversation = Conversation::new(Embedder::new(MODEL));
    let lights = runtime_lights(discovered());
    let mut adapter = Op::handler(&lights, |action, ids| {
        assert_eq!(action, Op::Select);
        assert_eq!(ids, &[1]);
        Ok::<(), ()>(())
    });
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("select Desk Lamp ! ? .").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut adapter
            )
            .unwrap(),
        TurnOutcome::Executed(())
    );
    assert_eq!(
        lights.resolve_targets("Desk Lamp ! ? ."),
        TargetMatch::Resolved(vec![1])
    );
}

/// One discovery result, as a scan or a coordinator reports it at runtime.
struct Discovered {
    id: u32,
    name: String,
    aliases: Vec<String>,
}

fn discovered() -> Vec<Discovered> {
    vec![
        Discovered {
            id: 1,
            name: "desk lamp".into(),
            aliases: vec!["near".into(), "desk one".into()],
        },
        Discovered {
            id: 2,
            name: "floor lamp".into(),
            aliases: vec!["near".into()],
        },
    ]
}

/// Builds the runtime twin of `LIGHTS` from discovery results in any order.
fn runtime_lights(devices: impl IntoIterator<Item = Discovered>) -> EntityCatalog<TargetId, ()> {
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    for device in devices {
        catalog
            .insert(target!(device.id, device.name, aliases = device.aliases))
            .unwrap();
    }
    catalog.insert_choice(String::from("lamp"), [1, 2]).unwrap();
    catalog
        .insert_group(["room", "room lights"], [1, 2])
        .unwrap();
    catalog
}

#[test]
fn runtime_catalog_answers_like_the_static_one() {
    let empty = EntityCatalog::<TargetId, ()>::default();
    let lights = runtime_lights(discovered());
    for selector in [
        " THE DESK LAMP?! ",
        "floor lamp",
        "lamp",
        "the ROOM lights",
        "room",
        "desk one",
        "near",
        "garage",
        "",
        "the",
    ] {
        assert_eq!(
            empty.resolve_targets(selector),
            TargetMatch::Missing,
            "{selector}"
        );
        assert!(!empty.contains_selector(selector), "{selector}");
        assert_eq!(
            lights.resolve_targets(selector),
            LIGHTS.resolve_targets(selector),
            "{selector}"
        );
        assert_eq!(
            lights.contains_selector(selector),
            LIGHTS.contains_selector(selector),
            "{selector}"
        );
    }
    for id in [1, 2, 3] {
        assert_eq!(empty.name(id), None);
        assert_eq!(lights.name(id), LIGHTS.name(id));
        for reply in [
            "the desk lamp",
            "Desk one!",
            "near",
            "floor",
            "lamp",
            "room",
        ] {
            assert!(!empty.matches_target(id, reply));
            assert_eq!(
                lights.matches_target(id, reply),
                LIGHTS.matches_target(id, reply),
                "{id} {reply}"
            );
        }
    }

    let static_overlap: TargetCatalog<TargetId> = targets! {
        device Desk = 1, "desk lamp" { aliases ["desk one"]; }
        device Other = 2, "desk one" {}
    };
    let mut runtime_overlap = EntityCatalog::<TargetId, ()>::new();
    runtime_overlap
        .insert(target!(1, "desk lamp", aliases = ["desk one"]))
        .unwrap();
    runtime_overlap.insert(target!(2, "desk one")).unwrap();
    for catalog in [
        &static_overlap as &dyn TargetLookup<Target = TargetId>,
        &runtime_overlap,
    ] {
        assert_eq!(
            catalog.resolve_targets("desk one"),
            TargetMatch::Resolved(vec![2])
        );
        assert!(catalog.matches_target(1, "desk one"));
    }
}

#[test]
fn runtime_catalog_dispatches_names_and_groups_through_the_handler() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};
    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let mut conversation = Conversation::new(Embedder::new(MODEL));
    let mut lights = EntityCatalog::<TargetId, ()>::new();
    for (id, name) in [
        (0, "entrée lamp"),
        (u32::MAX, "floor lamp"),
        (7, "desk lamp"),
    ] {
        lights.insert(target!(id, String::from(name))).unwrap();
    }
    lights
        .insert_group(["room lights"], [u32::MAX, 0, 7])
        .unwrap();
    let mut calls = Vec::new();
    let mut handler = Op::handler(&lights, |action, ids: &[u32]| {
        calls.push((action, ids.to_vec()));
        Ok::<_, ()>(())
    });
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("dim the ENTRéE LAMP to 5%").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Executed(())
    );
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("dim room lights to 37%").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Executed(())
    );
    drop(handler);
    assert_eq!(
        calls,
        [
            (Op::Dim { level: Level(5) }, vec![0]),
            (Op::Dim { level: Level(37) }, vec![u32::MAX, 0, 7])
        ]
    );
}

#[test]
fn runtime_choice_clarifies_and_a_reply_alias_answers_after_a_refresh() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};
    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let mut conversation = Conversation::builder(Embedder::new(MODEL))
        .context(2)
        .build();
    let lights = runtime_lights(discovered());
    let mut handler = Op::handler(&lights, |_, _: &[u32]| -> Result<(), ()> {
        panic!("a choice must not dispatch before the user answers")
    });
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("dim lamp to 20%").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 2])
    );
    drop(handler);
    // The coordinator reports the devices again, in another order and with the same IDs.
    let mut devices = discovered();
    devices[0].aliases.push("bureau près".into());
    let refreshed = runtime_lights(devices.into_iter().rev());
    let mut calls = Vec::new();
    let mut handler = Op::handler(&refreshed, |action, ids: &[u32]| {
        calls.push((action, ids.to_vec()));
        Ok::<_, ()>("dimmed")
    });
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("bureau près").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Executed("dimmed")
    );
    drop(handler);
    assert_eq!(calls, [(Op::Dim { level: Level(20) }, vec![1])]);
}

#[test]
fn runtime_catalog_removes_and_clears_entries() {
    use TargetMatch::{Ambiguous, Missing, Resolved};
    let mut lights = runtime_lights(discovered());
    lights.insert_group(["desk corner"], [1]).unwrap();
    lights.insert_choice("reading lamp", [1]).unwrap();
    let before: Vec<_> = ["desk lamp", "lamp", "room"]
        .map(|s| lights.resolve_targets(s))
        .into();
    assert_eq!(lights.remove(9), None);
    assert_eq!(
        before,
        ["desk lamp", "lamp", "room"].map(|s| lights.resolve_targets(s))
    );
    assert_eq!(
        lights.remove(1),
        Some(Entity::new(1, "desk lamp").with_aliases(["near", "desk one"]))
    );
    assert_eq!(lights.remove(1), None);
    for (selector, expected) in [
        ("desk lamp", Missing),
        ("floor lamp", Resolved(vec![2])),
        ("lamp", Ambiguous(vec![2])),
        ("room lights", Resolved(vec![2])),
        // The group and choice lost their only member and were dropped.
        ("desk corner", Missing),
        ("reading lamp", Missing),
    ] {
        assert_eq!(lights.resolve_targets(selector), expected, "{selector}");
    }
    assert_eq!(lights.name(1), None);
    assert!(!lights.matches_target(1, "desk one"));
    assert!(lights.matches_target(2, "near"));
    lights.insert_choice("reading lamp", [2]).unwrap();
    assert_eq!(lights.resolve_targets("reading lamp"), Ambiguous(vec![2]));
    // The ID, the name, and the phrase of the dropped group are free again.
    lights.insert(Entity::new(1, "desk lamp")).unwrap();
    lights.insert_group(["desk corner"], [1]).unwrap();
    assert_eq!(lights.resolve_targets("desk corner"), Resolved(vec![1]));
    lights.clear();
    for selector in ["desk lamp", "floor lamp", "lamp", "room", "desk corner"] {
        assert_eq!(lights.resolve_targets(selector), Missing, "{selector}");
    }
    assert!(
        [1, 2]
            .iter()
            .all(|&id| lights.name(id).is_none() && !lights.matches_target(id, "near"))
    );
    // A cleared catalog accepts the same entries again.
    lights.insert(Entity::new(2, "floor lamp")).unwrap();
    lights.insert_choice("lamp", [2]).unwrap();
    assert_eq!(lights.resolve_targets("lamp"), Ambiguous(vec![2]));
}

#[test]
fn refreshing_a_device_replaces_and_clears_its_reply_aliases() {
    let mut lights = runtime_lights(discovered());
    assert!(lights.matches_target(1, "desk one"));

    let desk = lights.remove(1).unwrap().with_aliases(["bureau"]);
    lights.insert(desk).unwrap();
    assert!(lights.matches_target(1, "bureau"));
    assert!(!lights.matches_target(1, "desk one"));

    let desk = lights
        .remove(1)
        .unwrap()
        .with_aliases(core::iter::empty::<&str>());
    lights.insert(desk).unwrap();
    assert!(!lights.matches_target(1, "bureau"));
    assert!(lights.matches_target(1, "desk lamp"));
}

fn three_lamps() -> EntityCatalog<TargetId, ()> {
    let mut lights = EntityCatalog::<TargetId, ()>::new();
    lights.insert(target!(1, "desk lamp")).unwrap();
    lights.insert(target!(2, "floor lamp")).unwrap();
    lights
        .insert(target!(3, "wall lamp", ["wall one"]))
        .unwrap();
    lights.insert_choice("lamp", [1, 2, 3]).unwrap();
    lights.insert_group(["room"], [1, 2, 3]).unwrap();
    lights
}

#[test]
fn pending_choice_keeps_members_after_a_missing_middle_member() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};
    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let mut conversation = Conversation::builder(Embedder::new(MODEL))
        .context(3)
        .build();
    let mut lights = three_lamps();
    let dispatch = |_, ids: &[u32]| Ok::<_, ()>(ids.to_vec());
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("dim lamp to 20%").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut Op::handler(&lights, dispatch)
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 2, 3])
    );
    lights.remove(2).unwrap();
    let mut handler = Op::handler(&lights, dispatch);
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("floor lamp").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 3])
    );
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("wall one").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Executed(vec![3])
    );
}

#[test]
fn remembered_group_only_offers_members_that_are_still_available() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};
    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    for (removed, previous, reply) in [
        (
            &[2][..],
            TurnOutcome::Clarify(vec![1, 3]),
            TurnOutcome::Executed(vec![3]),
        ),
        (
            &[1, 2],
            TurnOutcome::Clarify(vec![3]),
            TurnOutcome::Executed(vec![3]),
        ),
        (
            &[1, 2, 3],
            TurnOutcome::NeedTarget,
            TurnOutcome::Unrecognized,
        ),
    ] {
        let mut conversation = Conversation::builder(Embedder::new(MODEL))
            .context(3)
            .build();
        let mut lights = three_lamps();
        let mut handler = Op::handler(&lights, |action, ids: &[u32]| {
            assert_eq!(action, Op::Select);
            assert_eq!(ids, [1, 2, 3]);
            Ok::<_, ()>(())
        });
        assert_eq!(
            conversation
                .turn(
                    RankQuery::new("select room").with_ranking(Ranking::word_overlap()),
                    1.0,
                    &mut handler
                )
                .unwrap(),
            TurnOutcome::Executed(())
        );
        drop(handler);

        for &id in removed {
            lights.remove(id).unwrap();
        }
        let no_dispatch = |_, ids: &[u32]| -> Result<Vec<u32>, ()> {
            panic!("dispatched to {ids:?} before the user answered; removed {removed:?}")
        };
        assert_eq!(
            conversation
                .turn(
                    RankQuery::new("dim that to 20%").with_ranking(Ranking::word_overlap()),
                    1.0,
                    &mut Op::handler(&lights, no_dispatch)
                )
                .unwrap(),
            previous,
            "removed {removed:?}"
        );
        let mut handler = Op::handler(&lights, |action, ids: &[u32]| {
            assert_eq!(action, Op::Dim { level: Level(20) });
            Ok::<_, ()>(ids.to_vec())
        });
        assert_eq!(
            conversation
                .turn(
                    RankQuery::new("wall one").with_ranking(Ranking::word_overlap()),
                    1.0,
                    &mut handler
                )
                .unwrap(),
            reply,
            "removed {removed:?}"
        );
    }
}

#[test]
fn remembered_device_must_be_in_the_current_static_catalog() {
    use esp_agent_turns::{Conversation, TurnOutcome};

    for (line, id, expected, expected_dispatches) in [
        ("select desk lamp", 1, TurnOutcome::Executed(()), vec![1, 1]),
        ("select floor lamp", 2, TurnOutcome::NeedTarget, vec![2]),
    ] {
        let mut conversation = Conversation::builder(embedder()).context(2).build();
        let mut dispatched = Vec::new();
        let mut dispatch = |_, ids: &[TargetId]| {
            dispatched.extend_from_slice(ids);
            Ok::<_, ()>(())
        };
        assert_eq!(
            conversation
                .turn(
                    RankQuery::new(line).with_ranking(Ranking::word_overlap()),
                    1.0,
                    &mut Op::handler(&LIGHTS, &mut dispatch),
                )
                .unwrap(),
            TurnOutcome::Executed(())
        );
        assert_eq!(
            conversation
                .turn(
                    RankQuery::new("select that").with_ranking(Ranking::word_overlap()),
                    1.0,
                    &mut Op::handler(&DESK_ONLY, &mut dispatch),
                )
                .unwrap(),
            expected,
            "remembered target {id}"
        );
        assert_eq!(dispatched, expected_dispatches);
    }
}

#[test]
fn removed_remembered_device_needs_a_target() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};
    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let mut conversation = Conversation::builder(Embedder::new(MODEL))
        .context(2)
        .build();
    let mut lights = runtime_lights(discovered());
    let mut handler = Op::handler(&lights, |_, _| Ok::<_, &str>(()));
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("select floor lamp").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Executed(())
    );
    drop(handler);

    lights.remove(2).unwrap();
    let mut handler = Op::handler(&lights, |_, _| -> Result<(), &str> {
        panic!("a removed device is never dispatched")
    });
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("select that").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::NeedTarget
    );
}

#[test]
fn rediscovered_device_does_not_rejoin_a_narrowed_pending_question() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};
    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let mut conversation = Conversation::builder(Embedder::new(MODEL))
        .context(2)
        .build();
    let mut lights = runtime_lights(discovered());
    let no_dispatch = |_, _: &[u32]| -> Result<(), ()> {
        panic!("a choice must not dispatch before the user answers")
    };
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("dim lamp to 20%").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut Op::handler(&lights, no_dispatch)
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 2])
    );
    // The floor lamp disappears from the network before the user answers.
    let floor = lights.remove(2).unwrap();
    let lookup: &dyn TargetLookup<Target = TargetId> = &lights;
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("floor lamp").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut Op::handler(&lookup, no_dispatch)
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1])
    );
    // Rediscovery restores the shared alias, but the last question only offered the desk lamp.
    lights.insert(floor).unwrap();
    let mut calls = Vec::new();
    let mut handler = Op::handler(&lights, |action, ids: &[u32]| {
        calls.push((action, ids.to_vec()));
        Ok::<_, ()>(())
    });
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("near").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Executed(())
    );
    drop(handler);
    assert_eq!(calls, [(Op::Dim { level: Level(20) }, vec![1])]);
}

#[test]
fn sentence_punctuation_does_not_dispatch_to_a_device_named_like_the_previous_word() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};

    #[derive(TurnCommands)]
    #[commands(previous = "it")]
    enum Action {
        #[command("select {target}")]
        Select,
    }

    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let mut conversation = Conversation::builder(Embedder::new(MODEL))
        .context(2)
        .build();
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    catalog.insert(target!(1, "desk")).unwrap();
    catalog.insert(target!(2, "it")).unwrap();
    let mut handler = Action::handler(&catalog, |_, ids| Ok::<_, ()>(ids.to_vec()));
    for (input, expected) in [
        ("select desk", 1),
        ("select it?!", 1),
        ("select it . ! ?", 1),
        ("select the it", 2),
    ] {
        assert_eq!(
            conversation
                .turn(
                    RankQuery::new(input).with_ranking(Ranking::word_overlap()),
                    1.0,
                    &mut handler
                )
                .unwrap(),
            TurnOutcome::Executed(vec![expected]),
            "{input}"
        );
    }
}

#[test]
fn configured_previous_punctuation_is_preserved_before_trailing_marks() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};

    #[derive(TurnCommands)]
    #[commands(previous = "it!")]
    enum Action {
        #[command("pick {target} now")]
        Pick,
    }

    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let mut conversation = Conversation::builder(Embedder::new(MODEL))
        .context(1)
        .build();
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    catalog.insert(target!(1, "desk")).unwrap();
    catalog.insert(target!(2, "it")).unwrap();
    catalog.insert(target!(3, "ité")).unwrap();
    let mut handler = Action::handler(&catalog, |_, ids| Ok::<_, ()>(ids.to_vec()));
    for (input, expected) in [
        ("pick desk now", 1),
        ("pick it! now", 1),
        ("pick IT! ? now", 1),
        ("pick it now", 2),
        ("pick ité now", 3),
    ] {
        assert_eq!(
            conversation
                .turn(
                    RankQuery::new(input).with_ranking(Ranking::word_overlap()),
                    1.0,
                    &mut handler
                )
                .unwrap(),
            TurnOutcome::Executed(vec![expected]),
            "{input}"
        );
    }
}

#[test]
fn ranked_turns_respect_punctuation_in_the_previous_target_word() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};

    #[derive(TurnCommands)]
    #[commands(previous = "it!")]
    enum Action {
        #[command("hello {target} now")]
        Select,
    }

    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let mut conversation = Conversation::builder(Embedder::new(MODEL))
        .context(1)
        .build();
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    catalog.insert(target!(1, "desk")).unwrap();
    catalog.insert(target!(2, "floor")).unwrap();
    let mut handler = Action::handler(&catalog, |_, ids| Ok::<_, ()>(ids.to_vec()));
    for (input, expected) in [
        ("hello desk now", TurnOutcome::Executed(vec![1])),
        ("fox it! now", TurnOutcome::Executed(vec![1])),
        ("fox it! and floor now", TurnOutcome::Unrecognized),
    ] {
        assert_eq!(
            conversation
                .turn(
                    RankQuery::new(input).with_ranking(Ranking::word_overlap()),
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
fn removing_all_dynamic_choices_clears_the_pending_question() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};
    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let mut conversation = Conversation::builder(Embedder::new(MODEL))
        .context(2)
        .build();
    let mut lights = runtime_lights(discovered());
    let dispatch = |_, _: &[u32]| -> Result<(), ()> { panic!("no choice was made") };
    let mut handler = Op::handler(&lights, dispatch);
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("dim lamp to 20%").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 2])
    );
    drop(handler);
    lights.clear();
    let mut handler = Op::handler(&lights, dispatch);
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("desk one").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::NeedTarget
    );
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("near").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );
}

#[test]
fn switching_static_catalogs_prunes_unavailable_pending_choices() {
    use esp_agent_model::{Model, model};
    use esp_agent_turns::{Conversation, Embedder, TurnOutcome};
    static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let mut conversation = Conversation::builder(Embedder::new(MODEL))
        .context(2)
        .build();
    let dispatch = |_, _: &[u32]| -> Result<(), ()> { panic!("no choice was made") };
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("dim lamp to 20%").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut Op::handler(&LIGHTS, dispatch)
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1, 2])
    );
    assert_eq!(
        conversation
            .turn(
                RankQuery::new("floor lamp").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut Op::handler(&DESK_ONLY, dispatch)
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![1])
    );
}

#[test]
fn target_macro_owns_borrowed_temporary_arguments() {
    let id = 8;
    let entry = target!(
        id,
        format!("lamp {id}").as_str(),
        aliases = [format!("alias {id}")].iter(),
    );
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    catalog.insert(entry).unwrap();
    assert_eq!(catalog.name(id), Some("lamp 8"));
    assert!(catalog.matches_target(id, "alias 8"));
}

#[test]
fn target_macro_accepts_positional_and_named_fields() {
    let hall = String::from("hall light");
    let hall_aliases = vec![String::from("hall one")];
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    for entry in [
        target!(1, "desk lamp", ["desk one"]),
        target!(2, "floor lamp"),
        target!(3, &hall, aliases = &hall_aliases),
        target!(
            aliases = vec!["porch one"],
            name = String::from("porch light"),
            id = 4,
        ),
        target!(5, name = "attic light", aliases = ["attic one"]),
        target!(id = 6, name = "cellar light"),
        target!(
            aliases = [&String::from("garden one")],
            id = 7,
            name = "garden light"
        ),
        target!(
            r#name = "kitchen light",
            r#id = 8,
            r#aliases = ["kitchen one"]
        ),
    ] {
        catalog.insert(entry).unwrap();
    }
    for (id, name, alias) in [
        (1, "desk lamp", Some("desk one")),
        (2, "floor lamp", None),
        (3, "hall light", Some("hall one")),
        (4, "porch light", Some("porch one")),
        (5, "attic light", Some("attic one")),
        (6, "cellar light", None),
        (7, "garden light", Some("garden one")),
        (8, "kitchen light", Some("kitchen one")),
    ] {
        assert_eq!(catalog.name(id), Some(name));
        assert_eq!(
            catalog.resolve_targets(name),
            TargetMatch::Resolved(vec![id])
        );
        if let Some(alias) = alias {
            assert!(catalog.matches_target(id, alias), "{alias}");
            assert_eq!(catalog.resolve_targets(alias), TargetMatch::Missing);
        }
    }
}

#[test]
fn target_macro_evaluates_arguments_once_in_source_order() {
    use core::cell::Cell;

    let id = Cell::new(8);
    let mut calls = Vec::new();
    let entry = target!(
        aliases = {
            calls.push("aliases");
            ["second one"]
        },
        name = {
            calls.push("name");
            id.set(9);
            "second lamp"
        },
        id = {
            calls.push("id");
            id.get()
        },
    );
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    catalog.insert(entry).unwrap();
    assert_eq!(calls, ["aliases", "name", "id"]);
    assert_eq!(
        catalog.resolve_targets("second lamp"),
        TargetMatch::Resolved(vec![9])
    );
    assert!(catalog.matches_target(9, "second one"));
}

#[test]
#[expect(non_upper_case_globals, reason = "Matches generated parameter names")]
fn target_macro_does_not_resolve_its_bindings_to_caller_constants() {
    const id: u32 = 17;
    const name: &str = "desk";
    const aliases: &str = "desk one";

    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    catalog
        .insert(target!(id - 16, format!("{name} lamp"), [aliases]))
        .unwrap();
    assert_eq!(catalog.name(1), Some("desk lamp"));
    assert!(catalog.matches_target(1, "desk one"));
}

#[test]
fn target_macro_preserves_the_callers_dynamic_target_name() {
    struct DynamicTarget;
    impl DynamicTarget {
        const ID: u32 = 17;
    }

    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    catalog
        .insert(target!(DynamicTarget::ID, "desk lamp"))
        .unwrap();
    assert_eq!(
        catalog.resolve_targets("desk lamp"),
        TargetMatch::Resolved(vec![17])
    );
}

#[test]
fn adapter_parses_with_the_vocabulary_it_was_given() {
    fn scegli(input: &str) -> Option<Command<'_, Op>> {
        input.strip_prefix("scegli ").map(|target| Command {
            action: Op::Select,
            target: TargetSelector::Explicit(target),
        })
    }
    let select = |target| {
        Some(Command {
            action: Op::Select,
            target: TargetSelector::Explicit(target),
        })
    };
    let mut adapter = CommandHandler::new(&LIGHTS, Vocabulary::<Op>::derived(), |action, ids| {
        assert_eq!(action, Op::Select);
        assert_eq!(ids, &[1]);
        Err::<(), _>("offline")
    });
    assert_eq!(
        adapter
            .parse(
                "select desk",
                &embedder(),
                1.0,
                &TurnQuery::new(Ranking::word_overlap())
            )
            .unwrap(),
        select("desk")
    );
    adapter.set_vocabulary(Vocabulary::new(scegli));
    assert_eq!(
        adapter
            .parse(
                "select desk",
                &embedder(),
                1.0,
                &TurnQuery::new(Ranking::semantic())
            )
            .unwrap(),
        None
    );
    let command = adapter
        .parse(
            "scegli desk",
            &embedder(),
            1.0,
            &TurnQuery::new(Ranking::semantic()),
        )
        .unwrap();
    assert_eq!(command, select("desk"));
    assert_eq!(
        adapter.dispatch(command.unwrap().action, &[1]),
        Err("offline")
    );
    adapter.set_vocabulary(Vocabulary::derived());
    assert_eq!(
        adapter
            .parse(
                "select desk",
                &embedder(),
                1.0,
                &TurnQuery::new(Ranking::word_overlap())
            )
            .unwrap(),
        select("desk")
    );
}

use esp_agent_turns::{DraftError, DraftLimits, ParseOutcome, Rejection};

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it", cancel("cancel"), drafts)]
enum Task {
    #[command("dim {target} to {level}%", "dim {target} to {level} percent")]
    Dim { level: Level },
    #[command("move {target} from {source} to {destination}")]
    Move { source: u8, destination: u8 },
    #[command("pick {target}")]
    Pick,
    #[command("pick the {target}")]
    Choose,
}

#[test]
fn draft_suffixes_preserve_the_selector_and_validate_before_mutation() {
    let limits = DraftLimits::default();
    for line in ["dim the lamp", "dim the lamp to"] {
        let ParseOutcome::Incomplete(mut d) = Task::parse_draft(line, &limits).unwrap() else {
            panic!("expected draft: {line}")
        };
        assert!(d.missing_fields().eq([TaskField::DimLevel]));
        assert_eq!(
            d.fill(TaskField::DimLevel, "150"),
            Err(Rejection::InvalidField(TaskField::DimLevel))
        );
        assert_eq!(
            d.fill(TaskField::MoveSource, "2"),
            Err(Rejection::UnexpectedField(TaskField::MoveSource))
        );
        d.fill(TaskField::DimLevel, "37").unwrap();
        assert_eq!(
            d.fill(TaskField::DimLevel, "12"),
            Err(Rejection::FilledField(TaskField::DimLevel))
        );
        assert_eq!(
            d.try_complete().unwrap(),
            Command {
                action: Task::Dim { level: Level(37) },
                target: TargetSelector::Explicit("the lamp"),
            }
        );
    }
    assert!(matches!(
        Task::parse_draft("move it from 9 to 2", &limits),
        Ok(ParseOutcome::Complete(Command {
            target: TargetSelector::Previous,
            action: Task::Move {
                source: 9,
                destination: 2
            }
        }))
    ));
    assert!(matches!(
        Task::parse_draft("hello", &limits),
        Ok(ParseOutcome::Unrecognized)
    ));
    assert!(matches!(
        Task::parse_draft("pick the desk", &limits),
        Ok(ParseOutcome::Rejected(Rejection::Ambiguous))
    ));
    for line in [
        "dim it to 150%",
        "dim it to 30",
        "dim it to 30% later",
        "dim it to 30% to 40%",
        "dim it to 30% and dim it to 20%",
        "do not dim it to 30%",
        "move it from to 2",
    ] {
        assert!(
            matches!(
                Task::parse_draft(line, &limits),
                Ok(ParseOutcome::Rejected(_))
            ),
            "{line}"
        );
    }
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it", drafts)]
enum Transfer {
    #[command(
        "move {target} from {source} to {dest}",
        "move {target} to {dest} from {source}"
    )]
    Move { source: u8, dest: u8 },
}

#[test]
fn draft_never_reads_an_invalid_value_as_part_of_the_previous_word() {
    let limits = DraftLimits::default();
    for (line, field) in [
        ("dim it to bad% to 30%", TaskField::DimLevel),
        ("dim IT to bad percent to 30 percent", TaskField::DimLevel),
        ("move it from invalid from 9 to 2", TaskField::MoveSource),
        ("move it from invalid from 9", TaskField::MoveSource),
    ] {
        let parsed = Task::parse_draft(line, &limits).unwrap();
        assert!(
            matches!(&parsed, ParseOutcome::Rejected(Rejection::InvalidField(found)) if *found == field),
            "{line}: {parsed:?}"
        );
    }
    // The other order of the fields reads the second value of the same field.
    let parsed = Transfer::parse_draft("move it to bad from 9 to 2", &limits).unwrap();
    assert!(
        matches!(
            parsed,
            ParseOutcome::Rejected(Rejection::InvalidField(TransferField::MoveDest))
        ),
        "{parsed:?}"
    );
    // The previous word is only the start of a word here.
    assert!(matches!(
        Task::parse_draft("dim item next to bed to 30%", &limits),
        Ok(ParseOutcome::Complete(Command {
            action: Task::Dim { level: Level(30) },
            target: TargetSelector::Explicit("item next to bed"),
        }))
    ));
}

#[test]
fn draft_lets_a_catalog_name_start_with_the_previous_word() {
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    catalog.insert(target!(1, "it to the left")).unwrap();
    for (line, expected) in [
        (
            "dim it to the left to 30%",
            Reply::Executed((Task::Dim { level: Level(30) }, vec![1])),
        ),
        ("dim it to the left", Reply::NeedField(TaskField::DimLevel)),
        (
            "dim it to bad% to 30%",
            Reply::Rejected(Rejection::InvalidField(TaskField::DimLevel)),
        ),
    ] {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Task, TargetId>();
        let mut h = Task::handler(&catalog, |action, ids: &[TargetId]| {
            Ok::<_, ()>((action, ids.to_vec()))
        });
        let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
        assert_eq!(c.turn(query, 1.0, &mut h), Ok(expected), "{line}");
    }
}

#[test]
fn draft_completed_early_names_the_first_missing_field() {
    for (line, missing) in [
        ("dim", TaskField::Target),
        ("dim the lamp", TaskField::DimLevel),
        ("move the lamp from 9", TaskField::MoveDestination),
    ] {
        let Ok(ParseOutcome::Incomplete(draft)) = Task::parse_draft(line, &DraftLimits::default())
        else {
            panic!("expected draft: {line}")
        };
        assert_eq!(
            draft.try_complete(),
            Err(Rejection::MissingField(missing)),
            "{line}"
        );
    }
}

#[test]
fn draft_limits_count_bytes_captures_and_work() {
    let line = "dim é to 7%";
    let mut limits = DraftLimits {
        max_input_bytes: line.len(),
        max_fields: 2,
        ..DraftLimits::default()
    };
    assert!(matches!(
        Task::parse_draft(line, &limits),
        Ok(ParseOutcome::Complete(_))
    ));
    limits.max_input_bytes -= 1;
    assert!(matches!(
        Task::parse_draft(line, &limits),
        Err(DraftError::InputLimit)
    ));
    limits.max_input_bytes += 1;
    limits.max_fields = 1;
    assert!(matches!(
        Task::parse_draft(line, &limits),
        Err(DraftError::FieldLimit)
    ));
    limits.max_fields = 2;
    limits.max_steps = 0;
    assert!(matches!(
        Task::parse_draft(line, &limits),
        Err(DraftError::WorkLimit)
    ));
}

use esp_agent_turns::{
    CommandCandidate, Conversation, DraftTurnOutcome as Reply, RuntimeVocabulary,
};

#[test]
fn draft_sessions_keep_arguments_after_the_input_is_dropped() {
    let make = || {
        Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Task, TargetId>()
    };
    let (mut a, mut b) = (make(), make());
    let mut calls = Vec::new();
    let mut h = Task::handler(&LIGHTS, |action, ids| {
        calls.push((action, ids.to_vec()));
        Ok::<_, ()>(())
    });
    macro_rules! ask {
        ($session:ident, $line:expr) => {
            $session
                .turn(
                    RankQuery::new($line).with_ranking(Ranking::word_overlap()),
                    1.0,
                    &mut h,
                )
                .unwrap()
        };
    }
    {
        let line = String::from("move lamp from 9");
        assert!(matches!(ask!(a, &line), Reply::Clarify(ids) if ids == [1, 2]));
    }
    assert!(matches!(
        ask!(b, "move floor lamp"),
        Reply::NeedField(TaskField::MoveSource)
    ));
    assert!(matches!(
        ask!(a, "desk one"),
        Reply::NeedField(TaskField::MoveDestination)
    ));
    assert!(matches!(
        ask!(a, "300"),
        Reply::Rejected(Rejection::InvalidField(TaskField::MoveDestination))
    ));
    assert!(matches!(
        ask!(b, "4"),
        Reply::NeedField(TaskField::MoveDestination)
    ));
    assert!(matches!(ask!(a, "2"), Reply::Executed(())));
    assert!(matches!(ask!(b, "6"), Reply::Executed(())));
    drop(h);
    assert_eq!(
        calls,
        [
            (
                Task::Move {
                    source: 9,
                    destination: 2
                },
                vec![1]
            ),
            (
                Task::Move {
                    source: 4,
                    destination: 6
                },
                vec![2]
            )
        ]
    );
}

#[test]
fn draft_rechecks_availability_and_permissions_before_remembering() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let mut effects = Vec::new();
    let mut submit = |catalog: &'static TargetCatalog<TargetId>, line: &str, allowed: bool| {
        let mut h = Task::handler(catalog, |action, ids| {
            if !allowed {
                return Err("denied");
            }
            effects.push((action, ids.to_vec()));
            Ok(())
        });
        c.turn(
            RankQuery::new(line).with_ranking(Ranking::word_overlap()),
            1.0,
            &mut h,
        )
        .unwrap()
    };
    assert!(matches!(
        submit(&LIGHTS, "pick desk lamp", true),
        Reply::Executed(())
    ));
    assert!(matches!(
        submit(&LIGHTS, "dim floor lamp", true),
        Reply::NeedField(_)
    ));
    assert!(matches!(submit(&DESK_ONLY, "21%", true), Reply::NeedTarget));
    assert!(matches!(
        submit(&LIGHTS, "dim floor lamp", true),
        Reply::NeedField(_)
    ));
    assert!(matches!(
        submit(&LIGHTS, "22%", false),
        Reply::Failed("denied")
    ));
    assert!(matches!(submit(&LIGHTS, "23%", true), Reply::Unrecognized));
    assert!(matches!(
        submit(&LIGHTS, "dim it to 24%", true),
        Reply::Executed(())
    ));
    assert_eq!(
        effects,
        [
            (Task::Pick, vec![1]),
            (Task::Dim { level: Level(24) }, vec![1])
        ]
    );
}

#[test]
fn draft_capacity_and_session_reset_never_dispatch_a_late_reply() {
    let mut c = Conversation::builder(embedder())
        .context(1)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let mut h = Task::handler(&LIGHTS, |_, _| -> Result<(), ()> {
        panic!("unexpected effect")
    });
    let q = |s: &'static str| RankQuery::new(s).with_ranking(Ranking::word_overlap());
    assert!(matches!(
        c.turn(q("dim lamp"), 1.0, &mut h),
        Err(DraftError::StateLimit)
    ));
    for reset in [false, true] {
        assert!(matches!(
            c.turn(q("dim desk lamp"), 1.0, &mut h),
            Ok(Reply::NeedField(_))
        ));
        if reset {
            c.forget();
        } else {
            assert!(c.cancel());
        }
        assert!(matches!(
            c.turn(q("37%"), 1.0, &mut h),
            Ok(Reply::Unrecognized)
        ));
    }
}

#[test]
fn draft_asks_for_a_missing_target_and_respects_the_filter() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let mut h = Task::handler(&LIGHTS, |_, _| Ok::<_, ()>(()));
    let q = |s: &'static str| RankQuery::new(s).with_ranking(Ranking::word_overlap());
    assert!(matches!(
        c.turn(q("dim"), 1.0, &mut h),
        Ok(Reply::NeedField(TaskField::Target))
    ));
    assert!(matches!(
        c.turn(q("attic lamp"), 1.0, &mut h),
        Ok(Reply::Rejected(Rejection::InvalidField(TaskField::Target)))
    ));
    assert!(matches!(
        c.turn(q("desk lamp"), 1.0, &mut h),
        Ok(Reply::NeedField(TaskField::DimLevel))
    ));
    assert!(c.cancel());
    let filtered = q("dim desk lamp")
        .filter(|candidate: &CommandCandidate<'_>| !candidate.phrase_contains("dim"));
    assert!(matches!(
        c.turn(filtered, 1.0, &mut h),
        Ok(Reply::Unrecognized)
    ));
    assert_eq!(c.pending_field(), None);
}

#[test]
fn draft_filter_sees_the_intent_without_the_target_and_the_values() {
    type Accepts = fn(&CommandCandidate<'_>) -> bool;
    let asks = Reply::NeedField(TaskField::DimLevel);
    let asks_destination = Reply::NeedField(TaskField::MoveDestination);
    let filters: [(&str, Accepts, _); 4] = [
        ("dim desk lamp to", |c| c.intent_contains("dim"), asks),
        (
            "dim desk lamp to",
            |c| c.intent_contains("move"),
            Reply::Unrecognized,
        ),
        (
            "move desk lamp from 9",
            |c| c.intent == "move from",
            asks_destination,
        ),
        (
            "move desk lamp from 9",
            |c| ["desk", "lamp", "9"].iter().any(|w| c.intent_contains(w)),
            Reply::Unrecognized,
        ),
    ];
    for (line, accepts, expected) in filters {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Task, TargetId>();
        let mut h = Task::handler(&LIGHTS, |_, _| Ok::<_, ()>(()));
        let query = RankQuery::new(line)
            .with_ranking(Ranking::word_overlap())
            .filter(accepts);
        assert_eq!(c.turn(query, 1.0, &mut h), Ok(expected), "{line}");
    }
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
#[expect(dead_code, reason = "only the generated code is under test")]
enum NoCommand {
    Hand,
}

#[test]
fn draft_supports_an_enum_without_commands() {
    assert!(matches!(
        NoCommand::parse_draft("hand", &DraftLimits::default()),
        Ok(ParseOutcome::Unrecognized)
    ));
}

#[test]
fn draft_keeps_the_vocabulary_of_the_handler_and_drops_replaced_questions() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let mut words = RuntimeVocabulary::<Task>::new();
    words.insert_explicit("Pick", "grab {target}").unwrap();
    let mut restricted = CommandHandler::new(&LIGHTS, words, |_, _: &[TargetId]| Ok::<_, ()>(()));
    let q = |s: &'static str| RankQuery::new(s).with_ranking(Ranking::word_overlap());
    assert!(matches!(
        c.turn(q("pick desk lamp"), 1.0, &mut restricted),
        Ok(Reply::Unrecognized)
    ));
    assert!(matches!(
        c.turn(q("grab desk lamp"), 1.0, &mut restricted),
        Ok(Reply::Executed(()))
    ));

    // A line over a limit may have been a new command, so the old question is dropped.
    let mut h = Task::handler(&LIGHTS, |_, _| Ok::<_, ()>(()));
    assert!(matches!(
        c.turn(q("dim desk lamp"), 1.0, &mut h),
        Ok(Reply::NeedField(_))
    ));
    let long = "pick ".repeat(60);
    let query = RankQuery::new(long.as_str()).with_ranking(Ranking::word_overlap());
    assert!(matches!(
        c.turn(query, 1.0, &mut h),
        Err(DraftError::InputLimit)
    ));
    assert_eq!(c.pending_field(), None);
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Scene {
    #[command("fade {target} to {level}% over {secs} seconds")]
    Fade { level: Level, secs: u8 },
    #[command("glow {target} to {level} percent for {mins} minutes")]
    Glow { level: Level, mins: u8 },
    #[command("wake {target} at {hour}:{minute}")]
    Wake { hour: u8, minute: u8 },
    // The two orders of the fields, declared both ways round.
    #[command(
        "move {target} from {source} to {dest}",
        "move {target} to {dest} from {source}"
    )]
    Move { source: u8, dest: u8 },
    #[command(
        "shift {target} to {dest} from {source}",
        "shift {target} from {source} to {dest}"
    )]
    Shift { source: u8, dest: u8 },
    #[command(
        "route {target} by {via} from {source} to {dest}",
        "route {target} from {source} by {via} to {dest}",
        "route {target} from {source} to {dest} by {via}"
    )]
    Route { source: u8, dest: u8, via: u8 },
    #[command("rename {target} to {name}")]
    Rename { name: String },
    #[command("set {target} to {value}")]
    Set { value: u8 },
}

/// Reads the selector and the missing fields of an unfinished line.
fn unfinished(line: &str) -> (Option<String>, Vec<SceneField>) {
    match Scene::parse_draft(line, &DraftLimits::default()).unwrap() {
        ParseOutcome::Incomplete(mut draft) => {
            let missing = draft.missing_fields().collect::<Vec<_>>();
            for &field in &missing {
                draft.fill(field, "1").unwrap();
            }
            let TargetSelector::Explicit(target) = draft.try_complete().unwrap().target else {
                panic!("{line}: the enum has no previous word")
            };
            (Some(target.to_owned()), missing)
        }
        other => panic!("{line}: {other:?}"),
    }
}

#[test]
fn draft_reads_the_unit_of_a_value_that_is_not_the_last() {
    use SceneField::{FadeLevel, FadeSecs, GlowLevel, GlowMins, WakeHour, WakeMinute};
    for (line, missing) in [
        ("fade desk lamp to 30%", FadeSecs),
        ("fade desk lamp to 30% over", FadeSecs),
        ("glow desk lamp to 30 percent", GlowMins),
        ("glow desk lamp to 30 percent for", GlowMins),
        // Words between two captures can also just join them, so a spaced unit is optional.
        ("glow desk lamp to 30", GlowMins),
        ("wake desk lamp at 7", WakeMinute),
        ("wake desk lamp at 7:", WakeMinute),
    ] {
        assert_eq!(
            unfinished(line),
            (Some("desk lamp".to_owned()), vec![missing]),
            "{line}"
        );
    }
    for (line, field) in [
        ("fade desk lamp to 30", FadeLevel),
        ("fade desk lamp to %", FadeLevel),
        ("fade desk lamp to % over", FadeLevel),
        ("fade desk lamp to % over 5 seconds", FadeLevel),
        ("wake desk lamp at :30", WakeHour),
        ("glow desk lamp to 30%", GlowLevel),
        ("glow desk lamp to 300 percent", GlowLevel),
    ] {
        assert!(
            matches!(
                Scene::parse_draft(line, &DraftLimits::default()),
                Ok(ParseOutcome::Rejected(Rejection::InvalidField(found))) if found == field
            ),
            "{line}"
        );
    }

    for (line, refused, reply, last, expected) in [
        (
            "fade desk lamp",
            "30",
            "30%",
            "5 seconds",
            Scene::Fade {
                level: Level(30),
                secs: 5,
            },
        ),
        (
            "glow desk lamp",
            "30%",
            "30 percent",
            "5 minutes",
            Scene::Glow {
                level: Level(30),
                mins: 5,
            },
        ),
        (
            "glow desk lamp",
            "300 percent",
            "30",
            "5 minutes",
            Scene::Glow {
                level: Level(30),
                mins: 5,
            },
        ),
        (
            "wake desk lamp",
            "7 percent",
            "7",
            "30",
            Scene::Wake {
                hour: 7,
                minute: 30,
            },
        ),
    ] {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Scene, TargetId>();
        let mut h = Scene::handler(&LIGHTS, |action, _| Ok::<_, ()>(action));
        let mut ask = |line| {
            let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
            c.turn(query, 1.0, &mut h).unwrap()
        };
        assert!(matches!(ask(line), Reply::NeedField(_)), "{line}");
        assert!(
            matches!(ask(refused), Reply::Rejected(Rejection::InvalidField(_))),
            "{refused}"
        );
        assert!(matches!(ask(reply), Reply::NeedField(_)), "{reply}");
        assert_eq!(ask(last), Reply::Executed(expected), "{last}");
    }
}

#[test]
fn draft_merges_spellings_that_order_their_fields_differently() {
    use SceneField::{MoveDest, MoveSource, RouteVia, ShiftDest, ShiftSource};
    for (line, missing) in [
        ("move desk lamp", vec![MoveSource, MoveDest]),
        ("move desk lamp from", vec![MoveSource, MoveDest]),
        ("move desk lamp from 9", vec![MoveDest]),
        ("move desk lamp from 9 to", vec![MoveDest]),
        ("move desk lamp to 2", vec![MoveSource]),
        ("move desk lamp to 2 from", vec![MoveSource]),
        ("shift desk lamp to", vec![ShiftSource, ShiftDest]),
        ("shift desk lamp from 9", vec![ShiftDest]),
        ("shift desk lamp to 2", vec![ShiftSource]),
        ("route desk lamp from 9 to 2", vec![RouteVia]),
    ] {
        assert_eq!(
            unfinished(line),
            (Some("desk lamp".to_owned()), missing),
            "{line}"
        );
    }
    for line in [
        "move desk lamp from 300",
        "move desk lamp to 300 from 9",
        "shift desk lamp from 300",
        "shift desk lamp from 9 to 300",
        "route desk lamp from 9 to 300",
    ] {
        assert!(
            matches!(
                Scene::parse_draft(line, &DraftLimits::default()),
                Ok(ParseOutcome::Rejected(Rejection::InvalidField(_)))
            ),
            "{line}"
        );
    }
}

#[test]
fn draft_lets_the_catalog_choose_where_a_selector_ends() {
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    for (id, name) in [
        (1, "lamp next to the couch"),
        (2, "hall"),
        (3, "hall to garage"),
    ] {
        catalog.insert(target!(id, name)).unwrap();
    }
    let renamed = |name: &str| Scene::Rename {
        name: name.to_owned(),
    };
    for (line, expected) in [
        (
            "rename lamp next to the couch to reading light",
            Reply::Executed((renamed("reading light"), vec![1])),
        ),
        (
            "rename lamp next to the couch",
            Reply::NeedField(SceneField::RenameName),
        ),
        (
            "rename lamp next to the couch to",
            Reply::NeedField(SceneField::RenameName),
        ),
        (
            "rename hall to reading light",
            Reply::Executed((renamed("reading light"), vec![2])),
        ),
        (
            "rename hall to attic and rename hall to cellar",
            Reply::Rejected(Rejection::Conflicting),
        ),
        // The value of a text field cannot hold a second command either.
        (
            "rename hall to attic and rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic or rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic, do not rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        // Words such as "also" and "please" do not end the start of a clause.
        (
            "rename hall to attic and also rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic; please rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic;please also rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic or please rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        // A denied command after "or" is a second command too.
        (
            "rename hall to attic or don't rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic or do not rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic or never rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic or please do not rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        // So is one after "but".
        (
            "rename hall to attic but rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic but please do not rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic but set hall to 3",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to last but not least",
            Reply::Executed((renamed("last but not least"), vec![2])),
        ),
        (
            "rename hall to small but bright",
            Reply::Executed((renamed("small but bright"), vec![2])),
        ),
        // A mark opens a clause wherever the spaces around it are.
        (
            "rename hall to attic;rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic ; rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic ;rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic ,please rename hall",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "rename hall to attic ;cellar",
            Reply::Executed((renamed("attic ;cellar"), vec![2])),
        ),
        (
            "rename hall to salt and also pepper",
            Reply::Executed((renamed("salt and also pepper"), vec![2])),
        ),
        (
            "rename hall to bed and tv set",
            Reply::Executed((renamed("bed and tv set"), vec![2])),
        ),
        (
            "rename hall to salt and pepper",
            Reply::Executed((renamed("salt and pepper"), vec![2])),
        ),
        (
            "rename hall to salt or pepper",
            Reply::Executed((renamed("salt or pepper"), vec![2])),
        ),
        (
            "rename hall to now or never",
            Reply::Executed((renamed("now or never"), vec![2])),
        ),
        (
            "rename hall to do or do not",
            Reply::Executed((renamed("do or do not"), vec![2])),
        ),
        // Both "hall" and "hall to garage" are devices.
        (
            "rename hall to garage",
            Reply::Rejected(Rejection::Ambiguous),
        ),
    ] {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Scene, TargetId>();
        let mut h = Scene::handler(&catalog, |action, ids: &[TargetId]| {
            Ok::<_, ()>((action, ids.to_vec()))
        });
        let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
        let outcome = c.turn(query, 1.0, &mut h).unwrap();
        assert_eq!(outcome, expected, "{line}");
        if matches!(outcome, Reply::NeedField(_)) {
            assert_eq!(c.pending_targets(), [1], "{line}");
        }
    }
}

#[test]
fn draft_refuses_a_second_command_in_a_text_reply() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Scene, TargetId>();
    let mut h = Scene::handler(&LIGHTS, |action, _| Ok::<_, ()>(action));
    let mut ask = |line| {
        let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
        c.turn(query, 0.0, &mut h).unwrap()
    };
    assert_eq!(
        ask("rename desk lamp"),
        Reply::NeedField(SceneField::RenameName)
    );
    for line in [
        "attic and rename floor lamp",
        "attic or rename floor lamp",
        "attic and also rename floor lamp",
        "attic; please rename floor lamp",
        "attic or please rename floor lamp",
        "attic or do not \"rename\" floor lamp",
        "attic but rename floor lamp",
        "attic but please set floor lamp to 3",
        "attic;rename floor lamp",
        "attic ; rename floor lamp",
        "attic ;rename floor lamp",
    ] {
        assert_eq!(
            ask(line),
            Reply::Rejected(Rejection::InvalidField(SceneField::RenameName)),
            "{line}"
        );
    }
    assert_eq!(
        ask("salt or pepper"),
        Reply::Executed(Scene::Rename {
            name: "salt or pepper".to_owned()
        })
    );
    let renamed = |name: &str| {
        Reply::Executed(Scene::Rename {
            name: name.to_owned(),
        })
    };
    for (line, expected) in [
        ("now or never", renamed("now or never")),
        ("do or do not", renamed("do or do not")),
        ("last but not least", renamed("last but not least")),
        ("attic ;cellar", renamed("attic ;cellar")),
        // A denied command is a line of its own, so it also drops the question.
        (
            "attic or don't rename floor lamp",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "attic or do not rename floor lamp",
            Reply::Rejected(Rejection::Conflicting),
        ),
    ] {
        assert_eq!(
            ask("rename desk lamp"),
            Reply::NeedField(SceneField::RenameName)
        );
        assert_eq!(ask(line), expected, "{line}");
    }
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Terse {
    #[command("dim {target} to {level}%")]
    Dim { level: Level },
    #[command("mix {target} with {warm} {cold}")]
    Mix { warm: u8, cold: u8 },
}

#[test]
fn draft_replacement_with_an_empty_value_drops_the_old_question() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Terse, TargetId>();
    let mut h = Terse::handler(&LIGHTS, |action, _| Ok::<_, ()>(action));
    let mut ask = |line| {
        let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
        c.turn(query, 1.0, &mut h).unwrap()
    };
    for (line, field) in [
        ("dim floor lamp to %", TerseField::DimLevel),
        // The second space ends an empty value.
        ("mix floor lamp with  5", TerseField::MixWarm),
        ("dim  to 37%", TerseField::Target),
        ("dim  to", TerseField::Target),
    ] {
        assert_eq!(ask("dim desk lamp"), Reply::NeedField(TerseField::DimLevel));
        assert_eq!(
            ask(line),
            Reply::Rejected(Rejection::InvalidField(field)),
            "{line}"
        );
        assert_eq!(ask("37%"), Reply::Unrecognized, "{line}");
    }
    // Nothing follows the separator, so the value is missing and not empty.
    assert_eq!(
        ask("dim floor lamp to"),
        Reply::NeedField(TerseField::DimLevel)
    );
    // A repeated space does not refuse a command that has all its values.
    assert_eq!(
        ask("mix floor lamp with  5 6"),
        Reply::Executed(Terse::Mix { warm: 5, cold: 6 })
    );
    assert_eq!(
        ask("dim  floor lamp to 37%"),
        Reply::Executed(Terse::Dim { level: Level(37) })
    );
}

#[test]
fn draft_keeps_a_hyphen_inside_a_name() {
    assert!(matches!(
        Scene::parse_draft("set TV-set to 3", &DraftLimits::default()),
        Ok(ParseOutcome::Complete(Command {
            action: Scene::Set { value: 3 },
            target: TargetSelector::Explicit("TV-set"),
        }))
    ));
    for line in ["set TV;set it to 3", "set TV not to 3", "set TV no - to 3"] {
        assert!(
            matches!(
                Scene::parse_draft(line, &DraftLimits::default()),
                Ok(ParseOutcome::Rejected(Rejection::Conflicting))
            ),
            "{line}"
        );
    }
}

/// A firmware type whose name only resembles the generated ones.
struct GenericPending;

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Generic<'draft, T: core::str::FromStr> {
    #[command("set {target} to {value}")]
    Set {
        value: T,
    },
    Handwritten(&'draft str),
}

#[test]
fn draft_supports_a_generic_action() {
    let _ = (GenericPending, Generic::<u8>::Handwritten("built by hand"));
    let limits = DraftLimits::default();
    let outcome = Generic::<u8>::parse_draft("set desk lamp", &limits).unwrap();
    let ParseOutcome::Incomplete(draft) = outcome else {
        panic!("the value is missing")
    };
    let mut draft: GenericDraft<'_, '_, u8> = draft;
    assert_eq!(
        draft.fill(GenericField::SetValue, "300"),
        Err(Rejection::InvalidField(GenericField::SetValue))
    );
    draft.fill(GenericField::SetValue, "3").unwrap();
    assert_eq!(
        draft.try_complete().unwrap().action,
        Generic::Set { value: 3 }
    );
}

/// Its generated bindings would be patterns that match one constant.
#[test]
#[expect(non_upper_case_globals, reason = "match the generated binding names")]
fn draft_does_not_resolve_its_bindings_to_caller_constants() {
    const input: &str = "lamp";
    const limits: usize = 1;
    const action: usize = 2;
    const field: usize = 3;
    const pending: usize = 4;
    const never: usize = 5;
    const __text: &str = "six";
    const __slot: usize = 7;
    const __value_0: usize = 8;
    const __action: usize = 9;
    const __field: usize = 10;
    const __pending: usize = 11;
    const __never: usize = 12;

    #[derive(Debug, PartialEq, Eq, TurnCommands)]
    #[commands(drafts)]
    enum Plain {
        #[command("pick {target}")]
        Pick,
    }
    #[derive(Debug, PartialEq, Eq, TurnCommands)]
    #[commands(drafts)]
    enum Typed<T: core::str::FromStr> {
        // The field is named like a parameter of `parse_draft`.
        #[command("set {target} to {input}")]
        Set { input: T },
    }

    let bounds = DraftLimits::default();
    assert!(matches!(
        Plain::parse_draft("pick desk lamp", &bounds),
        Ok(ParseOutcome::Complete(Command {
            action: Plain::Pick,
            target: TargetSelector::Explicit("desk lamp"),
        }))
    ));
    let Ok(ParseOutcome::Incomplete(mut draft)) = Typed::<u8>::parse_draft("set lamp", &bounds)
    else {
        panic!("the value is missing")
    };
    draft.fill(TypedField::SetInput, "3").unwrap();
    assert_eq!(
        draft.try_complete().unwrap().action,
        Typed::Set { input: 3 }
    );
    assert_eq!((input, __text), ("lamp", "six"));
    assert_eq!(
        [
            limits, action, field, pending, never, __slot, __value_0, __action, __field, __pending,
            __never,
        ],
        [1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 12]
    );
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
#[expect(
    non_camel_case_types,
    reason = "every keyword that a variant can escape is lowercase"
)]
enum Keyword {
    #[command("pick {target}")]
    r#type,
    #[command("set {target} to {level}")]
    r#match { level: u8 },
}

#[test]
fn draft_supports_variants_named_like_keywords() {
    let limits = DraftLimits::default();
    assert!(matches!(
        Keyword::parse_draft("pick desk lamp", &limits),
        Ok(ParseOutcome::Complete(Command {
            action: Keyword::r#type,
            ..
        }))
    ));
    let Ok(ParseOutcome::Incomplete(mut draft)) = Keyword::parse_draft("set desk lamp", &limits)
    else {
        panic!("the level is missing")
    };
    draft.fill(KeywordField::matchLevel, "3").unwrap();
    assert_eq!(
        draft.try_complete().unwrap().action,
        Keyword::r#match { level: 3 }
    );
}

#[test]
fn draft_turn_spends_the_steps_of_parse_draft_on_an_understood_line() {
    let line = "set desk lamp to 3";
    let limits = |max_steps| DraftLimits {
        max_steps,
        ..DraftLimits::default()
    };
    let steps = (0..)
        .find(|&steps| Scene::parse_draft(line, &limits(steps)).is_ok())
        .unwrap();
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(limits(steps))
        .build::<Scene, TargetId>();
    let mut h = Scene::handler(&LIGHTS, |action, _| Ok::<_, ()>(action));
    let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
    assert_eq!(
        c.turn(query, 0.75, &mut h),
        Ok(Reply::Executed(Scene::Set { value: 3 }))
    );
}

/// A handler that refuses some commands, read from the patterns or from `parse`.
struct Strict {
    /// Tells whether a line with this selector is refused.
    refuses: fn(&str, Option<&str>) -> bool,
    effects: Vec<(Task, Vec<TargetId>)>,
}

impl TurnHandler<Task> for Strict {
    type Target = TargetId;
    type Success = ();
    type Error = ();

    fn check_ranking(&self, _: Ranking) -> Result<(), esp_agent_ranking::SearchError> {
        Ok(())
    }

    fn parse<'a>(
        &self,
        input: &'a str,
        embedder: &esp_agent_turns::Embedder,
        min_similarity: f32,
        query: &TurnQuery<'_>,
    ) -> Result<Option<Command<'a, Task>>, esp_agent_ranking::SearchError> {
        let words = Vocabulary::<Task>::derived();
        let command = words.parse_turn(input, embedder, min_similarity, query, &LIGHTS)?;
        Ok(command.filter(|command| {
            let target = match command.target {
                TargetSelector::Explicit(name) => name,
                TargetSelector::Previous => "it",
            };
            !(self.refuses)(input, Some(target))
        }))
    }

    fn accepts_pattern_command(&self, line: &str, target: Option<&str>) -> bool {
        !(self.refuses)(line, target)
    }

    fn resolve_targets(&self, selector: &str) -> TargetMatch<TargetId> {
        LIGHTS.resolve_targets(selector)
    }

    fn matches_target(&self, target: TargetId, reply: &str) -> bool {
        LIGHTS.matches_target(target, reply)
    }

    fn dispatch(&mut self, action: Task, targets: &[TargetId]) -> Result<(), ()> {
        self.effects.push((action, targets.to_vec()));
        Ok(())
    }
}

#[test]
fn draft_replacement_that_cannot_run_drops_the_old_question() {
    type Expected = Result<Reply<(), (), TargetId, TaskField>, DraftError>;
    let limits = DraftLimits {
        max_fields: 2,
        max_steps: 16,
        ..DraftLimits::default()
    };
    let cases: [(&str, Expected); 6] = [
        (
            "dim floor lamp to 300%",
            Ok(Reply::Rejected(Rejection::InvalidField(
                TaskField::DimLevel,
            ))),
        ),
        ("dim attic", Ok(Reply::NeedTarget)),
        ("move floor lamp", Err(DraftError::FieldLimit)),
        ("dim a to b to c to d to e to f", Err(DraftError::WorkLimit)),
        // The group has two lamps and the context keeps one.
        ("dim room", Err(DraftError::StateLimit)),
        // The handler refuses it, whether the patterns or `parse` read it.
        ("pick floor lamp", Ok(Reply::Unrecognized)),
    ];
    for (line, expected) in cases {
        let mut c = Conversation::builder(embedder())
            .context(1)
            .drafts(limits)
            .build::<Task, TargetId>();
        let mut h = Strict {
            refuses: |line, _| line.starts_with("pick"),
            effects: Vec::new(),
        };
        let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
        assert_eq!(
            c.turn(q("dim desk lamp"), 1.0, &mut h),
            Ok(Reply::NeedField(TaskField::DimLevel))
        );
        assert_eq!(c.turn(q(line), 1.0, &mut h), expected, "{line}");
        assert_eq!(c.pending_field(), None, "{line}");
        assert_eq!(
            c.turn(q("30%"), 1.0, &mut h),
            Ok(Reply::Unrecognized),
            "{line}"
        );
        assert_eq!(h.effects, [], "{line}");
    }
}

#[test]
fn draft_asks_the_handler_about_a_reply_with_the_previous_word() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let mut h = Strict {
        refuses: |_, target| target == Some("it"),
        effects: Vec::new(),
    };
    let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
    assert_eq!(
        c.turn(q("pick desk lamp"), 1.0, &mut h),
        Ok(Reply::Executed(()))
    );
    assert_eq!(
        c.turn(q("pick"), 1.0, &mut h),
        Ok(Reply::NeedField(TaskField::Target))
    );
    assert_eq!(
        c.turn(q("it."), 1.0, &mut h),
        Ok(Reply::Rejected(Rejection::InvalidField(TaskField::Target)))
    );
    assert_eq!(c.pending_field(), Some(TaskField::Target));
    assert_eq!(h.effects, [(Task::Pick, vec![1])]);
    // The same reply runs once the handler allows it.
    h.refuses = |_, _| false;
    assert_eq!(c.turn(q("it"), 1.0, &mut h), Ok(Reply::Executed(())));
    assert_eq!(h.effects, [(Task::Pick, vec![1]), (Task::Pick, vec![1])]);
}

#[test]
fn draft_without_context_refuses_a_missing_target() {
    let mut c = Conversation::builder(embedder())
        .context(0)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let mut h = Task::handler(&LIGHTS, |_, _| Ok::<_, ()>(()));
    let query = RankQuery::new("dim").with_ranking(Ranking::word_overlap());
    assert_eq!(c.turn(query, 1.0, &mut h), Err(DraftError::StateLimit));
    assert_eq!(c.pending_field(), None);
}

#[test]
fn draft_cancel_hook_receives_a_pending_complete_command() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let mut cancelled = Vec::new();
    let mut h = CommandHandler::new(&LIGHTS, Vocabulary::<Task>::derived(), |_, _: &[_]| {
        Ok::<_, ()>(())
    })
    .with_cancel(|action| cancelled.push(action));
    let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
    for line in ["dim lamp to 20%", "dim desk lamp"] {
        assert!(matches!(
            c.turn(q(line), 1.0, &mut h),
            Ok(Reply::Clarify(_) | Reply::NeedField(_))
        ));
        assert_eq!(c.turn(q("cancel"), 1.0, &mut h), Ok(Reply::Cancelled));
    }
    drop(h);
    // An unfinished command has no action to hand over.
    assert_eq!(cancelled, [Some(Task::Dim { level: Level(20) }), None]);
}

#[test]
fn draft_runs_no_command_with_an_invalid_threshold() {
    let mut h = Task::handler(&LIGHTS, |_, _| -> Result<(), ()> {
        panic!("no command may run")
    });
    for threshold in [-0.1, 1.1, f32::NAN] {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Task, TargetId>();
        let query = RankQuery::new("dim desk lamp to 20%").with_ranking(Ranking::word_overlap());
        assert_eq!(
            c.turn(query, threshold, &mut h),
            Ok(Reply::Unrecognized),
            "{threshold}"
        );
    }
}

#[test]
fn draft_filtered_replacement_drops_the_old_question() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let mut h = Task::handler(&LIGHTS, |_, _| -> Result<(), ()> {
        panic!("the old request must not run")
    });
    let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
    assert_eq!(
        c.turn(q("dim desk lamp"), 1.0, &mut h),
        Ok(Reply::NeedField(TaskField::DimLevel))
    );
    let refused = q("dim floor lamp").filter(|_: &CommandCandidate<'_>| false);
    assert_eq!(c.turn(refused, 1.0, &mut h), Ok(Reply::Unrecognized));
    assert_eq!(c.pending_field(), None);
    assert_eq!(c.turn(q("30%"), 1.0, &mut h), Ok(Reply::Unrecognized));
}

#[test]
fn draft_patterns_do_not_shadow_another_vocabulary() {
    let mut words = RuntimeVocabulary::<Task>::new();
    words
        .insert_explicit("Pick", "dim {target} to full")
        .unwrap();
    let mut h = CommandHandler::new(&LIGHTS, words, |action, ids: &[TargetId]| {
        Ok::<_, ()>((action, ids.to_vec()))
    });
    // The derived patterns would refuse the value, or exceed the field limit.
    for max_fields in [8, 1] {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits {
                max_fields,
                ..DraftLimits::default()
            })
            .build::<Task, TargetId>();
        let query = RankQuery::new("dim desk lamp to full").with_ranking(Ranking::word_overlap());
        assert_eq!(
            c.turn(query, 1.0, &mut h),
            Ok(Reply::Executed((Task::Pick, vec![1])))
        );
    }
}

#[test]
fn draft_refuses_a_value_after_a_known_name() {
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    for (id, name) in [(1, "lamp"), (2, "lamp 2"), (3, "lamp to 3")] {
        catalog.insert(target!(id, name)).unwrap();
    }
    for (line, expected) in [
        ("dim lamp 150", Reply::Rejected(Rejection::Conflicting)),
        // The handler reads a value with its unit but without its separator, or nothing does.
        ("dim lamp 150%", Reply::Unrecognized),
        (
            "dim lamp 20 to 40%",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "dim lamp 20% to 40%",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "dim lamp 2 150 to 40%",
            Reply::Rejected(Rejection::Conflicting),
        ),
        (
            "dim the hall next to it to 20% to 40%",
            Reply::Rejected(Rejection::Conflicting),
        ),
        // The catalog declares these numbers.
        ("dim lamp 2", Reply::NeedField(TaskField::DimLevel)),
        (
            "dim lamp 2 to 40%",
            Reply::Executed((Task::Dim { level: Level(40) }, vec![2])),
        ),
        (
            "dim lamp to 3 to 40%",
            Reply::Executed((Task::Dim { level: Level(40) }, vec![3])),
        ),
    ] {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Task, TargetId>();
        let mut h = Task::handler(&catalog, |action, ids: &[TargetId]| {
            Ok::<_, ()>((action, ids.to_vec()))
        });
        let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
        // A refused line also replaces the question that waits.
        assert_eq!(
            c.turn(q("dim lamp"), 1.0, &mut h),
            Ok(Reply::NeedField(TaskField::DimLevel))
        );
        let asks = matches!(expected, Reply::NeedField(_));
        assert_eq!(c.turn(q(line), 1.0, &mut h), Ok(expected), "{line}");
        assert_eq!(c.pending_field().is_some(), asks, "{line}");
    }
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Dial {
    // Two readings take "lamp 2 brightness to" as a target before the last one ends it earlier.
    #[command("set {target} timer to {minutes}")]
    Timer { minutes: u8 },
    #[command("set {target} color to {hue}")]
    Color { hue: u8 },
    #[command("set {target} brightness to {level}")]
    Bright { level: u8 },
    #[command("turn {target} to {level}")]
    Turn { level: u8 },
    #[command("turn {target} timer to {minutes}")]
    TurnTimer { minutes: u8 },
    #[command("glow {target} to {level} for {minutes}")]
    Glow { level: u8, minutes: u8 },
    #[command("glow {target} for {minutes}")]
    GlowTimer { minutes: u8 },
}

#[test]
fn draft_reads_a_numbered_name_when_commands_share_their_first_word() {
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    for (id, name) in [
        (1, "lamp 1"),
        (2, "lamp 2"),
        (3, "desk lamp"),
        (4, "lamp to 3"),
    ] {
        catalog.insert(target!(id, name)).unwrap();
    }
    catalog.insert_choice("lamp", [1, 2, 3]).unwrap();
    let outcome = |line: &str, threshold| {
        let mut c = Conversation::builder(embedder())
            .context(3)
            .drafts(DraftLimits::default())
            .build::<Dial, TargetId>();
        let mut h = Dial::handler(&catalog, |action, ids: &[TargetId]| {
            Ok::<_, ()>((action, ids.to_vec()))
        });
        let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
        let outcome = c.turn(query, threshold, &mut h).unwrap();
        (outcome, c.pending_targets().to_vec())
    };
    for threshold in [1.0, 0.75] {
        for (id, name) in [(3, "desk lamp"), (2, "lamp 2")] {
            for (command, field) in [
                ("set {} brightness to", DialField::BrightLevel),
                ("turn {} to", DialField::TurnLevel),
                ("glow {} for", DialField::GlowTimerMinutes),
            ] {
                let line = command.replace("{}", name);
                assert_eq!(
                    outcome(&line, threshold),
                    (Reply::NeedField(field), vec![id]),
                    "{line}"
                );
            }
            for (command, action) in [
                ("set {} brightness to 5", Dial::Bright { level: 5 }),
                ("turn {} timer to 5", Dial::TurnTimer { minutes: 5 }),
            ] {
                let line = command.replace("{}", name);
                assert_eq!(
                    outcome(&line, threshold),
                    (Reply::Executed((action, vec![id])), vec![]),
                    "{line}"
                );
            }
        }
        // The separator of another command is part of the name.
        assert_eq!(
            outcome("set lamp to 3 brightness to", threshold),
            (Reply::NeedField(DialField::BrightLevel), vec![4])
        );
        for line in [
            // No target is declared with this number.
            "set lamp 9 brightness to",
            "turn lamp 9 timer to 5",
            // The name holds one number, and the other is a value.
            "set lamp 2 7 brightness to",
            "turn lamp 2 7 timer to 5",
            "turn lamp 2 to 7 timer to 5",
            // A second clause after the name.
            "turn lamp 2. set lamp 1 timer to 5",
        ] {
            assert_eq!(
                outcome(line, threshold),
                (Reply::Rejected(Rejection::Conflicting), vec![]),
                "{line}"
            );
        }
    }
}

#[test]
fn draft_starts_with_an_exact_name_that_holds_a_separator_and_a_number() {
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    catalog.insert(target!(1, "lamp next to couch 2")).unwrap();
    for (line, expected) in [
        (
            "dim lamp next to couch 2",
            Reply::NeedField(TaskField::DimLevel),
        ),
        (
            "dim lamp next to couch 2 to 37%",
            Reply::Executed((Task::Dim { level: Level(37) }, vec![1])),
        ),
        (
            "dim lamp next to couch 3",
            Reply::Rejected(Rejection::InvalidField(TaskField::DimLevel)),
        ),
        // The handler reads a value with its unit but without its separator, or nothing does.
        ("dim lamp next to couch 2 37%", Reply::Unrecognized),
        (
            "dim lamp next to couch 2 150%",
            Reply::Rejected(Rejection::InvalidField(TaskField::DimLevel)),
        ),
    ] {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Task, TargetId>();
        let mut h = Task::handler(&catalog, |action, ids: &[TargetId]| {
            Ok::<_, ()>((action, ids.to_vec()))
        });
        let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
        assert_eq!(c.turn(query, 1.0, &mut h), Ok(expected), "{line}");
    }
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Noted {
    #[command("tag {target} for {mins} with {text} percent")]
    Tag { mins: u8, text: String },
}

#[test]
fn draft_never_reads_an_invalid_value_as_part_of_a_text_after_the_name() {
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    for (id, name) in [(1, "desk lamp"), (2, "lamp for guests")] {
        catalog.insert(target!(id, name)).unwrap();
    }
    for (line, expected) in [
        ("tag desk lamp for x with foo percent", NotedField::TagMins),
        ("tag lamp for guests not foo percent", NotedField::TagMins),
    ] {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Noted, TargetId>();
        let mut h = Noted::handler(&catalog, |action, _| Ok::<_, ()>(action));
        let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
        assert_eq!(
            c.turn(query, 0.2, &mut h),
            Ok(Reply::Rejected(Rejection::InvalidField(expected))),
            "{line}"
        );
    }
}

/// A catalog that counts how often a selector is resolved.
struct Counting(core::cell::Cell<usize>);

impl TargetLookup for Counting {
    type Target = TargetId;

    fn resolve_targets(&self, selector: &str) -> TargetMatch<TargetId> {
        self.0.set(self.0.get() + 1);
        LIGHTS.resolve_targets(selector)
    }

    fn contains_selector(&self, selector: &str) -> bool {
        LIGHTS.contains_selector(selector)
    }

    fn matches_target(&self, target: TargetId, reply: &str) -> bool {
        LIGHTS.matches_target(target, reply)
    }
}

#[test]
fn draft_resolves_a_target_reply_once() {
    let catalog = Counting(core::cell::Cell::new(0));
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let mut h = Task::handler(&catalog, |_, _| Ok::<_, ()>(()));
    let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
    assert_eq!(
        c.turn(q("dim"), 1.0, &mut h),
        Ok(Reply::NeedField(TaskField::Target))
    );
    assert_eq!(
        c.turn(q("desk lamp"), 1.0, &mut h),
        Ok(Reply::NeedField(TaskField::DimLevel))
    );
    assert_eq!(catalog.0.get(), 1);
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum TargetFirst {
    #[command("{target} to {level}%")]
    Dim { level: Level },
    #[command("turn on {target}")]
    On,
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum FieldFirst {
    #[command("{level}% on {target}")]
    Dim { level: Level },
    #[command("turn on {target}")]
    On,
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Spaced {
    #[command("{target} {level}%")]
    Dim { level: Level },
    #[command("{value} {target} please")]
    Set { value: u8 },
    #[command("turn on {target}")]
    On,
}

#[test]
fn draft_ignores_a_leading_capture_until_a_word_of_its_pattern_matches() {
    let limits = DraftLimits::default();
    for line in ["", "hello", "what is the weather"] {
        assert!(
            matches!(
                TargetFirst::parse_draft(line, &limits),
                Ok(ParseOutcome::Unrecognized)
            ),
            "{line}"
        );
        assert!(
            matches!(
                FieldFirst::parse_draft(line, &limits),
                Ok(ParseOutcome::Unrecognized)
            ),
            "{line}"
        );
        assert!(
            matches!(
                Spaced::parse_draft(line, &limits),
                Ok(ParseOutcome::Unrecognized)
            ),
            "{line}"
        );
    }

    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    for (id, name) in [(1, "desk lamp"), (2, "lamp next to the couch")] {
        catalog.insert(target!(id, name)).unwrap();
    }
    catalog.insert_choice("lamp", [1, 2]).unwrap();
    macro_rules! converse {
        ($action:ident, $threshold:expr, $($line:expr => $expected:expr),+ $(,)?) => {{
            let mut c = Conversation::builder(embedder())
                .context(2)
                .drafts(DraftLimits::default())
                .build::<$action, TargetId>();
            let mut h = $action::handler(&catalog, |action, ids: &[TargetId]| {
                Ok::<_, ()>((action, ids.to_vec()))
            });
            $(
                let query = RankQuery::new($line).with_ranking(Ranking::word_overlap());
                assert_eq!(c.turn(query, $threshold, &mut h), Ok($expected), "{line}", line = $line);
            )+
        }};
    }
    for threshold in [1.0, 0.75] {
        converse!(TargetFirst, threshold,
            "turn on lamp" => Reply::Clarify(vec![1, 2]),
            "desk lamp" => Reply::Executed((TargetFirst::On, vec![1])),
            // The separator of the other pattern is part of the name.
            "turn on lamp" => Reply::Clarify(vec![1, 2]),
            "lamp next to the couch" => Reply::Executed((TargetFirst::On, vec![2])),
            "desk lamp to" => Reply::NeedField(TargetFirstField::DimLevel),
            "30%" => Reply::Executed((TargetFirst::Dim { level: Level(30) }, vec![1])),
            "30%" => Reply::Unrecognized,
            "desk lamp to 300%" => Reply::Rejected(Rejection::InvalidField(
                TargetFirstField::DimLevel,
            )),
        );
        converse!(FieldFirst, threshold,
            "turn on lamp" => Reply::Clarify(vec![1, 2]),
            "desk lamp" => Reply::Executed((FieldFirst::On, vec![1])),
            "30% on" => Reply::NeedField(FieldFirstField::Target),
            "desk lamp" => Reply::Executed((FieldFirst::Dim { level: Level(30) }, vec![1])),
        );
        converse!(Spaced, threshold,
            "turn on lamp" => Reply::Clarify(vec![1, 2]),
            "desk lamp" => Reply::Executed((Spaced::On, vec![1])),
            "desk lamp 30%" => Reply::Executed((Spaced::Dim { level: Level(30) }, vec![1])),
        );
    }
}

#[test]
fn draft_answers_a_choice_with_an_alias_that_a_pattern_also_reads() {
    static LAMPS: TargetCatalog<TargetId> = targets! {
        device Desk = 1, "desk lamp" { aliases ["close to"]; }
        device Floor = 2, "floor lamp" { aliases ["next to the couch"]; }
        choose "lamp" from [Desk, Floor];
    };
    for (threshold, reply, id) in [
        // "{target} to {level}%" reads an invalid level, and then a missing one.
        (1.0, "next to the couch", 2),
        (0.75, "next to the couch", 2),
        (0.75, "nexxt to the couch", 2),
        (1.0, "close to", 1),
        (0.75, "close to", 1),
    ] {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<TargetFirst, TargetId>();
        let mut h = TargetFirst::handler(&LAMPS, |action, ids: &[TargetId]| {
            Ok::<_, ()>((action, ids.to_vec()))
        });
        let mut ask = |line| {
            let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
            c.turn(query, threshold, &mut h).unwrap()
        };
        assert_eq!(ask("turn on lamp"), Reply::Clarify(vec![1, 2]));
        assert_eq!(
            ask(reply),
            Reply::Executed((TargetFirst::On, vec![id])),
            "{reply}"
        );
        // Any other command still replaces the question.
        assert_eq!(ask("turn on lamp"), Reply::Clarify(vec![1, 2]));
        assert_eq!(
            ask("floor lamp to 300%"),
            Reply::Rejected(Rejection::InvalidField(TargetFirstField::DimLevel))
        );
        assert_eq!(ask(reply), {
            // Without a question, the alias is no target.
            if reply == "close to" {
                Reply::NeedTarget
            } else {
                Reply::Rejected(Rejection::InvalidField(TargetFirstField::DimLevel))
            }
        });
    }
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Wordy {
    #[command("set {target} speed to {value}")]
    Speed { value: u8 },
    #[command("tint {target} brightness to {level}%")]
    Tint { level: Level },
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Measured {
    #[command("heat {target} to {degrees} degrees celsius")]
    Heat { degrees: u8 },
    #[command("boil {target} to {degrees}deg celsius")]
    Boil { degrees: u8 },
    #[command("nudge {target} to {offset}")]
    Nudge { offset: i32 },
}

#[test]
fn draft_refuses_a_repeated_value_whatever_its_separator_and_unit() {
    let limits = DraftLimits::default();
    for line in [
        "set fan speed to 3 speed to 4",
        "set fan SPEED  TO 3 speed to 4",
        "set fan speed to 300 speed to 4",
        "tint fan brightness to 3 brightness to 4%",
    ] {
        assert!(
            matches!(
                Wordy::parse_draft(line, &limits),
                Ok(ParseOutcome::Rejected(Rejection::Conflicting))
            ),
            "{line}"
        );
    }
    for line in [
        "nudge fan to -3 to 4",
        "nudge fan to +3 to 4",
        "nudge fan to 3 to -4",
    ] {
        assert!(
            matches!(
                Measured::parse_draft(line, &limits),
                Ok(ParseOutcome::Rejected(Rejection::Conflicting))
            ),
            "{line}"
        );
    }
    // A value without its separator is no part of the name either.
    for line in [
        "heat fan thirty degrees celsius",
        "heat fan thirty Degrees Celsius!",
        "boil fan 30deg celsius",
    ] {
        assert!(
            matches!(
                Measured::parse_draft(line, &limits),
                Ok(ParseOutcome::Unrecognized)
            ),
            "{line}"
        );
    }

    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    catalog.insert(target!(1, "fan")).unwrap();
    for (line, expected) in [
        (
            "set fan speed to 3 speed to 4",
            Reply::Rejected(Rejection::Conflicting),
        ),
        // The words after the known name are a value.
        (
            "set fan speed to full speed to 4",
            Reply::Rejected(Rejection::InvalidField(WordyField::SpeedValue)),
        ),
        (
            "set fan speed to 4",
            Reply::Executed((Wordy::Speed { value: 4 }, vec![1])),
        ),
    ] {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(limits)
            .build::<Wordy, TargetId>();
        let mut h = Wordy::handler(&catalog, |action, ids: &[TargetId]| {
            Ok::<_, ()>((action, ids.to_vec()))
        });
        let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
        assert_eq!(c.turn(query, 1.0, &mut h), Ok(expected), "{line}");
    }
}

#[test]
fn draft_fill_refuses_a_blank_target() {
    let Ok(ParseOutcome::Incomplete(mut draft)) =
        Task::parse_draft("pick", &DraftLimits::default())
    else {
        panic!("the target is missing")
    };
    assert_eq!(
        draft.fill(TaskField::Target, " "),
        Err(Rejection::InvalidField(TaskField::Target))
    );
    assert!(draft.missing_fields().eq([TaskField::Target]));
    draft.fill(TaskField::Target, " desk lamp ").unwrap();
    assert_eq!(
        draft.fill(TaskField::Target, "floor lamp"),
        Err(Rejection::FilledField(TaskField::Target))
    );
    assert_eq!(
        draft.try_complete(),
        Ok(Command {
            action: Task::Pick,
            target: TargetSelector::Explicit("desk lamp"),
        })
    );
}

/// A catalog that still resolves a lamp which can no longer be used.
struct Unavailable;

impl TargetLookup for Unavailable {
    type Target = TargetId;

    fn resolve_targets(&self, selector: &str) -> TargetMatch<TargetId> {
        LIGHTS.resolve_targets(selector)
    }

    fn target_available(&self, _: TargetId) -> bool {
        false
    }

    fn matches_target(&self, target: TargetId, reply: &str) -> bool {
        LIGHTS.matches_target(target, reply)
    }
}

#[test]
fn draft_never_dispatches_to_an_unavailable_target() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let mut h = Task::handler(&Unavailable, |_, _| -> Result<(), ()> {
        panic!("the target is unavailable")
    });
    let query = RankQuery::new("pick desk lamp").with_ranking(Ranking::word_overlap());
    assert_eq!(c.turn(query, 1.0, &mut h), Ok(Reply::NeedTarget));
}

#[test]
fn draft_keeps_its_question_when_the_ranking_cannot_run() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let mut h = Task::handler(&LIGHTS, |action, _| Ok::<_, ()>(action));
    let q = |line, ranking| RankQuery::new(line).with_ranking(ranking);
    assert_eq!(
        c.turn(q("dim desk lamp", Ranking::word_overlap()), 1.0, &mut h),
        Ok(Reply::NeedField(TaskField::DimLevel))
    );
    assert_eq!(
        c.turn(q("37%", Ranking::lexical()), 1.0, &mut h),
        Err(DraftError::Search(
            esp_agent_ranking::SearchError::MissingLexicalIndex
        ))
    );
    assert_eq!(c.pending_field(), Some(TaskField::DimLevel));
    assert_eq!(
        c.turn(q("37%", Ranking::word_overlap()), 1.0, &mut h),
        Ok(Reply::Executed(Task::Dim { level: Level(37) }))
    );
}

#[test]
fn draft_corrects_a_command_of_a_runtime_vocabulary() {
    let mut words = RuntimeVocabulary::<Task>::new();
    words.insert_explicit("Pick", "select {target}").unwrap();
    let mut h = CommandHandler::new(&LIGHTS, words, |action, ids: &[TargetId]| {
        Ok::<_, ()>((action, ids.to_vec()))
    });
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let query = RankQuery::new("selct desk lamp").with_ranking(Ranking::word_overlap());
    assert_eq!(
        c.turn(query, 0.75, &mut h),
        Ok(Reply::Executed((Task::Pick, vec![1])))
    );
}

#[test]
fn draft_target_question_survives_a_vocabulary_switch() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Task, TargetId>();
    let mut h = CommandHandler::new(
        &LIGHTS,
        Vocabulary::<Task>::derived(),
        |action, ids: &[TargetId]| Ok::<_, ()>((action, ids.to_vec())),
    );
    let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
    assert_eq!(
        c.turn(q("dim"), 1.0, &mut h),
        Ok(Reply::NeedField(TaskField::Target))
    );
    let mut words = RuntimeVocabulary::<Task>::new();
    words.insert_explicit("Pick", "scegli {target}").unwrap();
    h.set_vocabulary(words);
    assert_eq!(
        c.turn(q("desk lamp"), 1.0, &mut h),
        Ok(Reply::NeedField(TaskField::DimLevel))
    );
    assert_eq!(
        c.turn(q("37%"), 1.0, &mut h),
        Ok(Reply::Executed((Task::Dim { level: Level(37) }, vec![1])))
    );
}

#[test]
fn draft_history_offers_only_current_targets_within_the_context() {
    /// One line of a conversation, or a session reset.
    enum Step {
        Forget,
        Say(&'static TargetCatalog<TargetId>, &'static str, Outcome),
    }
    type Outcome = Reply<(), (), TargetId, TaskField>;
    use Step::{Forget, Say};

    let sessions = [
        (
            "a reset clears the history",
            2,
            vec![
                Say(&LIGHTS, "pick desk lamp", Reply::Executed(())),
                Forget,
                Say(&LIGHTS, "pick it", Reply::NeedTarget),
            ],
            vec![(Task::Pick, vec![1])],
        ),
        (
            "a repeated question leaves out a removed target",
            2,
            vec![
                Say(&LIGHTS, "pick lamp", Reply::Clarify(vec![1, 2])),
                Say(&DESK_ONLY, "hello", Reply::Clarify(vec![1])),
                Say(&DESK_ONLY, "desk lamp", Reply::Executed(())),
            ],
            vec![(Task::Pick, vec![1])],
        ),
        (
            "a question without current targets is dropped",
            2,
            vec![
                Say(&LIGHTS, "pick lamp", Reply::Clarify(vec![1, 2])),
                Say(&HALL_ONLY, "desk lamp", Reply::NeedTarget),
                Say(&LIGHTS, "desk lamp", Reply::Unrecognized),
            ],
            vec![],
        ),
        (
            "a remembered group leaves out a removed target",
            2,
            vec![
                Say(&LIGHTS, "pick room", Reply::Executed(())),
                Say(&DESK_ONLY, "dim it", Reply::Clarify(vec![1])),
            ],
            vec![(Task::Pick, vec![1, 2])],
        ),
        (
            "a group larger than the context is not remembered",
            1,
            vec![
                Say(&LIGHTS, "pick room", Reply::Executed(())),
                Say(&LIGHTS, "dim it", Reply::NeedTarget),
            ],
            vec![(Task::Pick, vec![1, 2])],
        ),
        (
            "a complete command with too many choices needs a target",
            1,
            vec![Say(&LIGHTS, "pick lamp", Reply::NeedTarget)],
            vec![],
        ),
    ];
    for (name, context, steps, expected) in sessions {
        let mut c = Conversation::builder(embedder())
            .context(context)
            .drafts(DraftLimits::default())
            .build::<Task, TargetId>();
        let mut effects = Vec::new();
        for step in steps {
            let (catalog, line, outcome) = match step {
                Forget => {
                    c.forget();
                    continue;
                }
                Say(catalog, line, outcome) => (catalog, line, outcome),
            };
            let mut h = Task::handler(catalog, |action, ids| {
                effects.push((action, ids.to_vec()));
                Ok::<_, ()>(())
            });
            let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
            assert_eq!(c.turn(query, 1.0, &mut h), Ok(outcome), "{name}: {line}");
        }
        assert_eq!(effects, expected, "{name}");
    }
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Label {
    #[command("hello {target}")]
    On,
    #[command("rename {target} to {name}")]
    Rename { name: String },
    #[command(
        "tag {target} with {text} for {mins}",
        "tag {target} with {text} percent for {mins}"
    )]
    Tag { text: String, mins: u8 },
}

#[test]
fn draft_reads_an_answer_before_a_paraphrase() {
    // Without a question, the line below is a paraphrase of "hello".
    let paraphrase = "fox the desk lamp";
    let sessions = [
        (
            vec![(paraphrase, Reply::Executed(Label::On))],
            vec![vec![1]],
        ),
        (
            vec![
                ("hello lamp", Reply::Clarify(vec![1, 2])),
                (paraphrase, Reply::Clarify(vec![1, 2])),
            ],
            vec![],
        ),
        (
            vec![
                (
                    "rename floor lamp",
                    Reply::NeedField(LabelField::RenameName),
                ),
                (
                    paraphrase,
                    Reply::Executed(Label::Rename {
                        name: paraphrase.to_owned(),
                    }),
                ),
            ],
            vec![vec![2]],
        ),
        (
            vec![
                ("tag desk lamp", Reply::NeedField(LabelField::TagText)),
                ("30 percent", Reply::NeedField(LabelField::TagMins)),
                (
                    "5",
                    Reply::Executed(Label::Tag {
                        text: "30".to_owned(),
                        mins: 5,
                    }),
                ),
            ],
            vec![vec![1]],
        ),
    ];
    for (turns, expected) in sessions {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Label, TargetId>();
        let mut effects = Vec::new();
        for (line, outcome) in turns {
            let mut h = Label::handler(&LIGHTS, |action, ids: &[TargetId]| {
                effects.push(ids.to_vec());
                Ok::<_, ()>(action)
            });
            let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
            assert_eq!(c.turn(query, 0.2, &mut h), Ok(outcome), "{line}");
        }
        assert_eq!(effects, expected);
    }
}

#[test]
fn draft_text_question_yields_only_to_an_exact_command_of_another_vocabulary() {
    let words = || {
        let mut words = RuntimeVocabulary::<Label>::new();
        for phrase in ["switch on {target}", "hello {target}"] {
            words.insert_explicit("On", phrase).unwrap();
        }
        words
    };
    let paraphrase = "fox the floor lamp";
    let rename = |name: &str| {
        (
            Label::Rename {
                name: name.to_owned(),
            },
            vec![1],
        )
    };
    let cases = [
        ("switch on floor lamp", 1.0, (Label::On, vec![2])),
        ("switch on floor lamp", 0.2, (Label::On, vec![2])),
        (paraphrase, 1.0, rename(paraphrase)),
        (paraphrase, 0.2, rename(paraphrase)),
        ("attic corner", 0.2, rename("attic corner")),
    ];
    let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
    for (line, threshold, expected) in cases {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Label, TargetId>();
        let mut effects = Vec::new();
        let mut h = CommandHandler::new(
            &LIGHTS,
            Vocabulary::<Label>::derived(),
            |action, ids: &[TargetId]| {
                effects.push((action, ids.to_vec()));
                Ok::<_, ()>(())
            },
        );
        assert_eq!(
            c.turn(q("rename desk lamp"), threshold, &mut h),
            Ok(Reply::NeedField(LabelField::RenameName))
        );
        h.set_vocabulary(words());
        assert_eq!(
            c.turn(q(line), threshold, &mut h),
            Ok(Reply::Executed(())),
            "{line} at {threshold}"
        );
        assert_eq!(c.pending_field(), None, "{line} at {threshold}");
        drop(h);
        assert_eq!(effects, [expected], "{line} at {threshold}");
    }

    // Without a question, the paraphrase is a command of the new vocabulary.
    let mut h = CommandHandler::new(&LIGHTS, words(), |action, ids: &[TargetId]| {
        Ok::<_, ()>((action, ids.to_vec()))
    });
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Label, TargetId>();
    assert_eq!(
        c.turn(q(paraphrase), 0.2, &mut h),
        Ok(Reply::Executed((Label::On, vec![2])))
    );
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Denied {
    #[command("turn on {target}", "now turn on {target}")]
    On,
    #[command("turn {target} to {level} percent")]
    Dim { level: Level },
    #[command("move {target} from {source} to {destination}")]
    Move { source: u8, destination: u8 },
    #[command("rename {target} for {name}")]
    Rename { name: String },
}

static SIMILAR_NAMES: TargetCatalog<TargetId> = targets! {
    device Desk = 1, "desk lamp" {}
    device Hot = 2, "hot lamp" {}
    device Sand = 3, "sand lamp" {}
};

#[test]
fn draft_correction_never_removes_a_denial_or_a_second_clause() {
    let invalid = Rejection::InvalidField(DeniedField::DimLevel);
    for (line, rejection) in [
        ("not turn on desk lamp", Rejection::Conflicting),
        ("turn on not lamp", Rejection::Conflicting),
        ("turn not lamp to 30 prcent", invalid),
        (
            "rename desk lamp for attic and rename hot lamp",
            Rejection::Conflicting,
        ),
    ] {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Denied, TargetId>();
        let mut h = Denied::handler(&SIMILAR_NAMES, |action, _| -> Result<(), ()> {
            panic!("{line} ran {action:?}")
        });
        let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
        assert_eq!(
            c.turn(q("turn desk lamp to"), 0.75, &mut h),
            Ok(Reply::NeedField(DeniedField::DimLevel))
        );
        assert_eq!(
            c.turn(q(line), 0.75, &mut h),
            Ok(Reply::Rejected(rejection)),
            "{line}"
        );
        assert_eq!(c.pending_field(), None, "{line}");
        assert_eq!(
            c.turn(q("30 percent"), 0.75, &mut h),
            Ok(Reply::Unrecognized),
            "{line}"
        );
    }
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(cancel("never mind"), drafts)]
enum Switch {
    #[command("turn on {target}")]
    On,
}

#[test]
fn draft_correction_never_removes_a_denial_from_a_target_answer() {
    static TUBS: TargetCatalog<TargetId> = targets! {
        device Tub = 1, "hot tub" {}
        device Hot = 2, "hot lamp" {}
        device Never = 3, "never tub" {}
        choose "tub" from [Tub, Hot];
    };
    let invalid = || Reply::Rejected(Rejection::InvalidField(SwitchField::Target));
    let choices = || Reply::Clarify(vec![1, 2]);
    for (command, question, answer, expected) in [
        (
            "turn on",
            Reply::NeedField(SwitchField::Target),
            "not tub",
            invalid(),
        ),
        (
            "turn on",
            Reply::NeedField(SwitchField::Target),
            "not lamp",
            invalid(),
        ),
        ("turn on tub", choices(), "not tub", choices()),
        ("turn on tub", choices(), "not lamp", choices()),
        // Other mistakes are still corrected, also in a name that holds a negation.
        (
            "turn on",
            Reply::NeedField(SwitchField::Target),
            "hott tub",
            Reply::Executed((Switch::On, vec![1])),
        ),
        (
            "turn on tub",
            choices(),
            "hott tub",
            Reply::Executed((Switch::On, vec![1])),
        ),
        (
            "turn on",
            Reply::NeedField(SwitchField::Target),
            "never tub",
            Reply::Executed((Switch::On, vec![3])),
        ),
        (
            "turn on",
            Reply::NeedField(SwitchField::Target),
            "never tubb",
            Reply::Executed((Switch::On, vec![3])),
        ),
        ("turn on tub", choices(), "never mindd", Reply::Cancelled),
    ] {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits::default())
            .build::<Switch, TargetId>();
        let mut h = Switch::handler(&TUBS, |action, ids: &[TargetId]| {
            Ok::<_, ()>((action, ids.to_vec()))
        });
        let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
        assert_eq!(c.turn(q(command), 0.75, &mut h), Ok(question), "{command}");
        assert_eq!(
            c.turn(q(answer), 0.75, &mut h),
            Ok(expected),
            "{command}, {answer}"
        );
    }
}

#[test]
fn draft_text_answer_can_hold_a_verb_and_a_negation() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Denied, TargetId>();
    let mut h = Denied::handler(&SIMILAR_NAMES, |action, _| Ok::<_, ()>(action));
    let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
    assert_eq!(
        c.turn(q("rename desk lamp"), 0.75, &mut h),
        Ok(Reply::NeedField(DeniedField::RenameName))
    );
    let name = "my turn not yours";
    assert_eq!(
        c.turn(q(name), 0.75, &mut h),
        Ok(Reply::Executed(Denied::Rename {
            name: name.to_owned()
        }))
    );
}

#[test]
fn draft_reads_a_corrected_line_with_a_budget_of_its_own() {
    // The fewest steps that a line needs, and what it does with them.
    let needs = |line: &str, min_similarity| {
        (0..)
            .find_map(|max_steps| {
                let mut c = Conversation::builder(embedder())
                    .context(2)
                    .drafts(DraftLimits {
                        max_steps,
                        ..DraftLimits::default()
                    })
                    .build::<Greeting, TargetId>();
                let mut h = Greeting::handler(&LIGHTS, |action, _| Ok::<_, ()>(action));
                let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
                match c.turn(query, min_similarity, &mut h) {
                    Err(DraftError::WorkLimit) => None,
                    outcome => Some((max_steps, outcome.unwrap())),
                }
            })
            .unwrap()
    };
    let runs = || Reply::Executed(Greeting::Dim { level: 37 });
    // A minimum of 1.0 turns the correction off.
    let (written, outcome) = needs("helo desk lamp to 37%", 1.0);
    assert_eq!(outcome, Reply::Unrecognized);
    let (fixed, outcome) = needs("hello desk lamp to 37%", 1.0);
    assert_eq!(outcome, runs());
    let (corrected, outcome) = needs("helo desk lamp to 37%", 0.75);
    assert_eq!(outcome, runs());
    // The search reads the line as written and its correction, which is then read again.
    assert_eq!(corrected, written + fixed);
}

#[test]
fn draft_corrects_a_separator_whose_mistake_looks_like_a_repeated_value() {
    let line = "move desk lamp form 9 to 2";
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Denied, TargetId>();
    let mut h = Denied::handler(&SIMILAR_NAMES, |action, ids: &[TargetId]| {
        Ok::<_, ()>((action, ids.to_vec()))
    });
    let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
    assert_eq!(
        c.turn(query, 0.75, &mut h),
        Ok(Reply::Executed((
            Denied::Move {
                source: 9,
                destination: 2
            },
            vec![1]
        )))
    );
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Greeting {
    #[command("hello {target} to {level}%")]
    Dim { level: u8 },
}

#[test]
fn draft_field_limit_applies_to_a_paraphrase() {
    for line in ["hello desk lamp to 37%", "please hello desk lamp to 37%"] {
        for (max_fields, expected, calls) in [
            (1, Err(DraftError::FieldLimit), 0),
            (2, Ok(Reply::Executed(Greeting::Dim { level: 37 })), 1),
        ] {
            let mut c = Conversation::builder(embedder())
                .context(2)
                .drafts(DraftLimits {
                    max_fields,
                    ..DraftLimits::default()
                })
                .build::<Greeting, TargetId>();
            let mut dispatched = 0;
            let mut h = Greeting::handler(&LIGHTS, |action, _| {
                dispatched += 1;
                Ok::<_, ()>(action)
            });
            let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
            assert_eq!(c.turn(query, 0.2, &mut h), expected, "{line}");
            drop(h);
            assert_eq!(dispatched, calls, "{line}");
        }
    }
}

#[test]
fn draft_target_question_refuses_a_paraphrase_of_another_command() {
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Greeting, TargetId>();
    let mut h = Greeting::handler(&LIGHTS, |action, _| Ok::<_, ()>(action));
    let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
    let paraphrase = "please hello desk lamp to 37%";
    assert_eq!(
        c.turn(q("hello"), 0.2, &mut h),
        Ok(Reply::NeedField(GreetingField::Target))
    );
    assert_eq!(
        c.turn(q(paraphrase), 0.2, &mut h),
        Ok(Reply::Rejected(Rejection::InvalidField(
            GreetingField::Target
        )))
    );
    assert_eq!(c.pending_field(), Some(GreetingField::Target));
    // The same line runs once no question is open.
    assert!(c.cancel());
    assert_eq!(
        c.turn(q(paraphrase), 0.2, &mut h),
        Ok(Reply::Executed(Greeting::Dim { level: 37 }))
    );
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum ShortFirst {
    #[command(
        "rename {target} to {name}",
        "rename {target} to {name} please",
        "call {target} by {name}"
    )]
    Rename { name: String },
    #[command(
        "tag {target} with {text} for {mins}",
        "tag {target} with {text} percent for {mins}"
    )]
    Tag { text: String, mins: u8 },
    #[command("hello {target} please")]
    On,
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum LongFirst {
    #[command(
        "rename {target} to {name} please",
        "rename {target} to {name}",
        "call {target} by {name}"
    )]
    Rename { name: String },
    #[command(
        "tag {target} with {text} percent for {mins}",
        "tag {target} with {text} for {mins}"
    )]
    Tag { text: String, mins: u8 },
    #[command("hello {target} please")]
    On,
}

#[test]
fn draft_refuses_a_reply_that_two_spellings_read_differently_in_any_order() {
    macro_rules! converse {
        ($action:ident, $field:ident) => {
            for threshold in [1.0, 0.2] {
                let mut c = Conversation::builder(embedder())
                    .context(2)
                    .drafts(DraftLimits::default())
                    .build::<$action, TargetId>();
                let mut h = $action::handler(&LIGHTS, |action, ids: &[TargetId]| {
                    Ok::<_, ()>((action, ids.to_vec()))
                });
                let mut ask = |line| {
                    let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
                    c.turn(query, threshold, &mut h).unwrap()
                };
                let renamed = |name: &str| {
                    let name = name.to_owned();
                    Reply::Executed(($action::Rename { name }, vec![1]))
                };
                // Without a question, this reply is a paraphrase of "hello {target} please".
                let paraphrase = "fox floor lamp please";
                if threshold < 1.0 {
                    assert_eq!(ask(paraphrase), Reply::Executed(($action::On, vec![2])));
                }
                assert_eq!(
                    ask("rename desk lamp"),
                    Reply::NeedField($field::RenameName)
                );
                for line in ["attic please", paraphrase] {
                    assert_eq!(
                        ask(line),
                        Reply::Rejected(Rejection::InvalidField($field::RenameName)),
                        "{line} at {threshold}"
                    );
                }
                // Two spellings read the corrected reply alike.
                assert_eq!(ask("attic"), renamed("attic"));
                assert_eq!(ask("attic"), Reply::Unrecognized);
                // A unit is still preferred to a value on its own.
                assert_eq!(ask("tag desk lamp"), Reply::NeedField($field::TagText));
                assert_eq!(ask("30 percent"), Reply::NeedField($field::TagMins));
                let text = "30".to_owned();
                assert_eq!(
                    ask("5"),
                    Reply::Executed(($action::Tag { text, mins: 5 }, vec![1]))
                );
            }
        };
    }
    converse!(ShortFirst, ShortFirstField);
    converse!(LongFirst, LongFirstField);
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum TargetLast {
    #[command("turn on {target}")]
    On,
    #[command("{target} to {level}%")]
    Dim { level: Level },
}

#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Wordless {
    #[command("{level} {target}")]
    Dim { level: Level },
    #[command("turn on {target}")]
    On,
}

#[test]
fn draft_field_limit_skips_a_leading_capture_until_a_word_of_its_pattern_matches() {
    let limits = DraftLimits {
        max_fields: 1,
        ..DraftLimits::default()
    };
    macro_rules! check {
        ($action:ident, $($over:expr),+) => {{
            for line in ["hello", "what is the weather"] {
                assert!(
                    matches!(
                        $action::parse_draft(line, &limits),
                        Ok(ParseOutcome::Unrecognized)
                    ),
                    "{line}"
                );
            }
            assert!(matches!(
                $action::parse_draft("turn on desk lamp", &limits),
                Ok(ParseOutcome::Complete(Command {
                    action: $action::On,
                    target: TargetSelector::Explicit("desk lamp"),
                }))
            ));
            let mut c = Conversation::builder(embedder())
                .context(2)
                .drafts(limits)
                .build::<$action, TargetId>();
            let mut h = $action::handler(&LIGHTS, |action, ids: &[TargetId]| {
                Ok::<_, ()>((action, ids.to_vec()))
            });
            let mut ask = |line| {
                let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
                c.turn(query, 1.0, &mut h)
            };
            $(
                assert!(
                    matches!(
                        $action::parse_draft($over, &limits),
                        Err(DraftError::FieldLimit)
                    ),
                    "{line}",
                    line = $over
                );
                assert_eq!(ask("turn on lamp"), Ok(Reply::Clarify(vec![1, 2])));
                // An unrelated line keeps the question, and one over the limit drops it.
                assert_eq!(ask("hello"), Ok(Reply::Clarify(vec![1, 2])));
                assert_eq!(ask($over), Err(DraftError::FieldLimit), "{line}", line = $over);
                assert_eq!(ask("desk lamp"), Ok(Reply::Unrecognized));
            )+
            assert_eq!(
                ask("turn on desk lamp"),
                Ok(Reply::Executed(($action::On, vec![1])))
            );
        }};
    }
    check!(
        TargetFirst,
        "desk lamp to 30%",
        "desk lamp to 300%",
        "desk lamp to full",
        "desk lamp to"
    );
    check!(
        TargetLast,
        "desk lamp to 30%",
        "desk lamp to 300%",
        "desk lamp to full",
        "desk lamp to"
    );
    check!(
        FieldFirst,
        "30% on desk lamp",
        "300% on desk lamp",
        "30% on"
    );
    check!(Spaced, "desk lamp 30%", "30 desk lamp please");
    check!(Wordless, "30 desk lamp");
}

#[test]
fn draft_field_limit_applies_to_a_command_that_is_also_a_name() {
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    for (id, name) in [
        (1, "desk lamp"),
        (2, "desk lamp to 30%"),
        (3, "lamp next to the couch"),
    ] {
        catalog.insert(target!(id, name)).unwrap();
    }
    catalog.insert_choice("lamp", [1, 2, 3]).unwrap();
    let line = "desk lamp to 30%";
    let dim = || Reply::Executed((TargetFirst::Dim { level: Level(30) }, vec![1]));
    for min_similarity in [1.0, 0.2] {
        // With and without a question that the name could answer.
        for question in [None, Some("turn on"), Some("turn on lamp")] {
            for (max_fields, expected, calls) in
                [(1, Err(DraftError::FieldLimit), 0), (2, Ok(dim()), 1)]
            {
                let limits = DraftLimits {
                    max_fields,
                    ..DraftLimits::default()
                };
                assert_eq!(
                    TargetFirst::parse_draft(line, &limits).err(),
                    expected.as_ref().err().copied()
                );
                let mut c = Conversation::builder(embedder())
                    .context(3)
                    .drafts(limits)
                    .build::<TargetFirst, TargetId>();
                let mut dispatched = 0;
                let mut h = TargetFirst::handler(&catalog, |action, ids: &[TargetId]| {
                    dispatched += 1;
                    Ok::<_, ()>((action, ids.to_vec()))
                });
                let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
                if let Some(question) = question {
                    c.turn(q(question), min_similarity, &mut h).unwrap();
                }
                assert_eq!(
                    c.turn(q(line), min_similarity, &mut h),
                    expected,
                    "{question:?}, {max_fields}"
                );
                assert_eq!(c.pending_field(), None);
                drop(h);
                assert_eq!(dispatched, calls, "{question:?}, {max_fields}");
            }
            // A name that spells no command still answers a question within any limit.
            let mut c = Conversation::builder(embedder())
                .context(3)
                .drafts(DraftLimits {
                    max_fields: 1,
                    ..DraftLimits::default()
                })
                .build::<TargetFirst, TargetId>();
            let mut h = TargetFirst::handler(&catalog, |action, ids: &[TargetId]| {
                Ok::<_, ()>((action, ids.to_vec()))
            });
            let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
            let mut expected = Reply::Unrecognized;
            if let Some(question) = question {
                c.turn(q(question), min_similarity, &mut h).unwrap();
                expected = Reply::Executed((TargetFirst::On, vec![3]));
            }
            assert_eq!(
                c.turn(q("lamp next to the couch"), min_similarity, &mut h),
                Ok(expected),
                "{question:?}"
            );
        }
    }
}

/// A text field next to commands whose first word is a value or a target.
#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Labels {
    #[command("rename {target} to {name}")]
    Rename { name: String },
    #[command("{level}% on {target}", "{target} at {level} percent")]
    Dim { level: u8 },
    #[command("${price} for {target}")]
    Price { price: u8 },
    #[command("ch{number} on {target}")]
    Channel { number: u8 },
    #[command("#mark {count} on {target}")]
    Mark { count: u8 },
}

/// The same with a pattern that has no word of its own.
#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum WordlessLabels {
    #[command("rename {target} to {name}")]
    Rename { name: String },
    #[command("{level} {target}")]
    Dim { level: u8 },
}

#[test]
fn draft_refuses_a_text_value_with_a_second_command_that_opens_with_a_capture() {
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    for (id, name) in [(1, "hall"), (2, "desk lamp")] {
        catalog.insert(target!(id, name)).unwrap();
    }
    let limits = DraftLimits::default();
    macro_rules! check {
        ($action:ident, refused: [$($refused:expr),+ $(,)?], names: [$($name:expr),+ $(,)?]) => {{
            for (name, refused) in [$(($refused, true)),+, $(($name, false)),+] {
                let line = format!("rename hall to {name}");
                let renamed = || $action::Rename { name: name.to_owned() };
                let parsed = $action::parse_draft(&line, &limits).unwrap();
                if refused {
                    assert!(
                        matches!(parsed, ParseOutcome::Rejected(Rejection::Conflicting)),
                        "{line}: {parsed:?}"
                    );
                } else {
                    assert!(
                        matches!(&parsed, ParseOutcome::Complete(command)
                            if command.action == renamed()),
                        "{line}: {parsed:?}"
                    );
                }
                for min_similarity in [1.0, 0.2] {
                    // The name in the command, and then as the answer to a question.
                    for question in [None, Some("rename hall")] {
                        let mut c = Conversation::builder(embedder())
                            .context(2)
                            .drafts(limits)
                            .build::<$action, TargetId>();
                        let mut calls = Vec::new();
                        let mut h = $action::handler(&catalog, |action, ids: &[TargetId]| {
                            calls.push((action, ids.to_vec()));
                            Ok::<_, ()>(())
                        });
                        let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
                        if let Some(question) = question {
                            assert!(matches!(
                                c.turn(q(question), min_similarity, &mut h),
                                Ok(Reply::NeedField(_))
                            ));
                        }
                        let input = if question.is_some() { name } else { &line };
                        let outcome = c.turn(q(input), min_similarity, &mut h).unwrap();
                        drop(h);
                        if refused {
                            assert!(
                                matches!(outcome, Reply::Rejected(_) | Reply::NeedTarget),
                                "{input} at {min_similarity}: {outcome:?}"
                            );
                            assert_eq!(calls, [], "{input} at {min_similarity}");
                        } else {
                            assert_eq!(outcome, Reply::Executed(()), "{input}");
                            assert_eq!(calls, [(renamed(), vec![1])], "{input}");
                        }
                    }
                }
            }
        }};
    }
    check!(Labels,
        refused: [
            "attic; 30% on desk lamp",
            "attic;30% on desk lamp",
            "attic, please 30% on desk lamp",
            "attic and 30% on desk lamp",
            "attic or 30% on desk lamp",
            "attic but also 30% on desk lamp",
            "attic; desk lamp at 30 percent",
            "attic; desk lamp at 30 percent; cellar",
            "attic; desk lamp at 30 percent and cellar",
            "attic; $30 for desk lamp",
            // A number that the field refuses is still a command, and an invalid one.
            "attic; 300% on desk lamp",
            // The first capture is attached to a word, or the first word has a sign.
            "attic; ch3 on desk lamp",
            "attic;CH3 on desk lamp",
            "attic and ch3 on desk lamp",
            "attic or please ch3 on desk lamp",
            "attic; ch3 on desk lamp; cellar",
            "attic; ch300 on desk lamp",
            "attic; #mark 3 on desk lamp",
        ],
        names: [
            "attic; cellar",
            "attic and cellar",
            "attic; based on cellar",
            "attic; 30 cellars",
            "attic; chest",
            "attic and chest on wheels",
            "attic; marks on cellar",
        ]
    );
    check!(WordlessLabels,
        refused: ["attic; 30 desk lamp", "attic and 30 desk lamp"],
        // Without a word of the pattern, only a valid value makes a command.
        names: ["attic; cellar", "attic; old cellar", "attic; 1984 cellar", "attic v1.5 b"]
    );
}

#[test]
fn draft_counts_the_search_for_a_second_command_in_a_text_value() {
    let steps = |line: &str| {
        (0..).find(|&max_steps| {
            let limits = DraftLimits {
                max_steps,
                ..DraftLimits::default()
            };
            match Labels::parse_draft(line, &limits) {
                Err(DraftError::WorkLimit) => false,
                Ok(ParseOutcome::Complete(_)) => true,
                other => panic!("{line} with {max_steps} steps: {other:?}"),
            }
        })
    };
    // Both names have the same words, so only the clauses cost more steps.
    assert!(steps("rename hall to a, b, c, d") > steps("rename hall to a b c d"));

    // An answer never runs because the steps ran out before its second command was found.
    let mut limited = 0;
    for max_steps in 0..200 {
        let mut c = Conversation::builder(embedder())
            .context(2)
            .drafts(DraftLimits {
                max_steps,
                ..DraftLimits::default()
            })
            .build::<WordlessLabels, TargetId>();
        let mut h = WordlessLabels::handler(&LIGHTS, |action, _| Ok::<_, ()>(action));
        let mut ask = |line| {
            let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
            c.turn(query, 1.0, &mut h)
        };
        if ask("rename desk lamp") != Ok(Reply::NeedField(WordlessLabelsField::RenameName)) {
            continue;
        }
        match ask("attic; 30 floor lamp") {
            Err(DraftError::WorkLimit) => limited += 1,
            outcome => assert_eq!(
                outcome,
                Ok(Reply::Rejected(Rejection::InvalidField(
                    WordlessLabelsField::RenameName
                ))),
                "{max_steps} steps"
            ),
        }
    }
    assert!((1..200).contains(&limited), "{limited}");
}

/// A command with only a target next to commands whose first word is a value or a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Switches {
    #[command("turn on {target}")]
    On,
    #[command("{level}% on {target}", "{target} at {level} percent")]
    Dim { level: u8 },
    #[command("${price} for {target}")]
    Price { price: u8 },
    #[command("ch{number} on {target}")]
    Channel { number: u8 },
}

/// The same with a pattern that has no word of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum WordlessSwitches {
    #[command("turn on {target}")]
    On,
    #[command("{level} {target}")]
    Dim { level: u8 },
}

#[test]
fn draft_refuses_a_target_with_a_second_command_that_opens_with_a_capture() {
    let mut catalog = EntityCatalog::<TargetId, ()>::new();
    for (id, name) in [
        (1, "desk"),
        (2, "floor"),
        (3, "wait and 30% on wall"),
        (4, "wait; 30 wall"),
        (5, "desk and floor"),
        (6, "lamp; 2nd floor"),
    ] {
        catalog.insert(target!(id, name)).unwrap();
    }
    let limits = DraftLimits::default();
    macro_rules! check {
        ($action:ident, refused: [$($refused:expr),+ $(,)?], named: [$($named:expr),+ $(,)?]) => {{
            for (name, id) in [$(($refused, None)),+, $(($named.1, Some($named.0))),+] {
                let line = format!("turn on {name}");
                if id.is_none() {
                    let parsed = $action::parse_draft(&line, &limits).unwrap();
                    assert!(
                        matches!(parsed, ParseOutcome::Rejected(Rejection::Conflicting)),
                        "{line}: {parsed:?}"
                    );
                }
                for min_similarity in [1.0, 0.2] {
                    // The name in the command, and then as the answer to a question.
                    for question in [None, Some("turn on")] {
                        let mut c = Conversation::builder(embedder())
                            .context(2)
                            .drafts(limits)
                            .build::<$action, TargetId>();
                        let mut calls = Vec::new();
                        let mut h = $action::handler(&catalog, |action, ids: &[TargetId]| {
                            calls.push((action, ids.to_vec()));
                            Ok::<_, ()>(())
                        });
                        let q = |line| RankQuery::new(line).with_ranking(Ranking::word_overlap());
                        if let Some(question) = question {
                            assert!(matches!(
                                c.turn(q(question), min_similarity, &mut h),
                                Ok(Reply::NeedField(_))
                            ));
                        }
                        let input = if question.is_some() { name } else { &line };
                        let outcome = c.turn(q(input), min_similarity, &mut h).unwrap();
                        drop(h);
                        if let Some(id) = id {
                            assert_eq!(outcome, Reply::Executed(()), "{input}");
                            assert_eq!(calls, [($action::On, vec![id])], "{input}");
                        } else {
                            assert!(
                                matches!(outcome, Reply::Rejected(_)),
                                "{input} at {min_similarity}: {outcome:?}"
                            );
                            assert_eq!(calls, [], "{input} at {min_similarity}");
                        }
                    }
                }
            }
        }};
    }
    check!(Switches,
        refused: [
            "desk and 30% on floor",
            "desk; 30% on floor",
            "desk;30% on floor",
            "desk, please 30% on floor",
            "desk or 30% on floor",
            "desk but also 30% on floor",
            "desk and $30 for floor",
            "desk; $30 for floor",
            "desk; $30 for floor; wall",
            // A number that the field refuses is still a command, and an invalid one.
            "desk and 300% on floor",
            "desk and ch3 on floor",
            "desk; ch3 on floor",
        ],
        named: [(1, "desk"), (5, "desk and floor"), (6, "lamp; 2nd floor")]
    );
    check!(WordlessSwitches,
        refused: ["desk and 30 floor", "desk; 30 floor"],
        named: [(3, "wait and 30% on wall"), (4, "wait; 30 wall"), (5, "desk and floor")]
    );

    // A word that only starts like a command is part of the target.
    assert!(matches!(
        Switches::parse_draft("turn on desk and chest on floor", &limits),
        Ok(ParseOutcome::Complete(Command {
            action: Switches::On,
            target: TargetSelector::Explicit("desk and chest on floor"),
        }))
    ));

    // The exact name holds a whole second command.
    let mut c = Conversation::builder(embedder())
        .context(2)
        .drafts(limits)
        .build::<Switches, TargetId>();
    let mut h = Switches::handler(&catalog, |action, ids: &[TargetId]| {
        Ok::<_, ()>((action, ids.to_vec()))
    });
    let query =
        RankQuery::new("turn on wait and 30% on wall").with_ranking(Ranking::word_overlap());
    assert_eq!(
        c.turn(query, 1.0, &mut h),
        Ok(Reply::Executed((Switches::On, vec![3])))
    );
}

#[test]
fn draft_refuses_an_unfinished_command_whose_target_holds_a_second_command() {
    let limits = DraftLimits::default();
    for line in ["dim desk and $30 for floor", "dim desk; $30 for floor"] {
        let parsed = Prices::parse_draft(line, &limits).unwrap();
        assert!(
            matches!(parsed, ParseOutcome::Rejected(Rejection::Conflicting)),
            "{line}: {parsed:?}"
        );
    }
    assert!(matches!(
        Prices::parse_draft("dim desk and floor", &limits),
        Ok(ParseOutcome::Incomplete(_))
    ));
}

/// A command that can miss its value next to one whose first word is a value.
#[derive(Debug, PartialEq, Eq, TurnCommands)]
#[commands(drafts)]
enum Prices {
    #[command("dim {target} to {level}%")]
    Dim { level: u8 },
    #[command("${price} for {target}")]
    Price { price: u8 },
}

#[test]
fn draft_counts_the_search_for_a_second_command_in_a_target() {
    // A line or an answer never runs because the steps ran out before its second command was
    // found.
    for (question, line) in [
        (None, "turn on desk lamp; 30 floor lamp"),
        (Some("turn on"), "desk lamp; 30 floor lamp"),
    ] {
        let mut limited = 0;
        for max_steps in 0..200 {
            let mut c = Conversation::builder(embedder())
                .context(2)
                .drafts(DraftLimits {
                    max_steps,
                    ..DraftLimits::default()
                })
                .build::<WordlessSwitches, TargetId>();
            let mut h = WordlessSwitches::handler(&LIGHTS, |action, _| Ok::<_, ()>(action));
            let mut ask = |line| {
                let query = RankQuery::new(line).with_ranking(Ranking::word_overlap());
                c.turn(query, 1.0, &mut h)
            };
            if question.is_some_and(|question| !matches!(ask(question), Ok(Reply::NeedField(_)))) {
                continue;
            }
            match ask(line) {
                Err(DraftError::WorkLimit) => limited += 1,
                outcome => assert!(
                    matches!(outcome, Ok(Reply::Rejected(_))),
                    "{line} with {max_steps} steps: {outcome:?}"
                ),
            }
        }
        assert!((1..200).contains(&limited), "{line}: {limited}");
    }
}
