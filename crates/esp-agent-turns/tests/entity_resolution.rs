//! Runs conversation turns against an entity resolver.

use core::cell::Cell;
use core::convert::Infallible;

use esp_agent_entity_resolution::{
    Entity, EntityCatalog, EntityResolver, ResolvePolicy, ResolveScope, TargetLookup, TargetMatch,
};
use esp_agent_model::{Model, model};
use esp_agent_ranking::Query;
use esp_agent_turns::{
    CommandHandler, Conversation, Embedder, RuntimeVocabulary, TurnCommands, TurnOutcome,
    Vocabulary,
};

static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lamp {
    Couch,
    Kitchen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Room {
    Living,
    Kitchen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it")]
enum Action {
    #[command("turn on {target}")]
    TurnOn,
    #[command("turn off {target}")]
    TurnOff,
}

fn resolver() -> EntityResolver<Lamp, Room> {
    let mut catalog = EntityCatalog::new();
    catalog
        .insert(
            Entity::new(Lamp::Couch, "floor lamp")
                .with_alias("main light")
                .with_description("hello")
                .with_scope(Room::Living),
        )
        .unwrap();
    catalog
        .insert(
            Entity::new(Lamp::Kitchen, "kitchen lamp")
                .with_alias("main light")
                .with_description("hello")
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    EntityResolver::new(&Embedder::new(TINY_2D), catalog, ResolvePolicy::DEFAULT).unwrap()
}

fn record(action: Action, ids: &[Lamp]) -> Result<(Action, Vec<Lamp>), Infallible> {
    Ok((action, ids.to_vec()))
}

#[test]
fn turns_keep_the_declared_group_and_choice_order() {
    let mut resolver = resolver();
    resolver
        .insert_group(["both lamps"], [Lamp::Kitchen, Lamp::Couch])
        .unwrap();
    resolver
        .insert_choice("lamp", [Lamp::Kitchen, Lamp::Couch])
        .unwrap();
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    let mut handler = Action::handler(&resolver, record);
    assert_eq!(
        conversation
            .turn(Query::new("turn on both lamps"), 1.0, &mut handler)
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Kitchen, Lamp::Couch]))
    );
    assert_eq!(
        conversation
            .turn(Query::new("turn off lamp"), 1.0, &mut handler)
            .unwrap(),
        TurnOutcome::Clarify(vec![Lamp::Kitchen, Lamp::Couch])
    );
}

#[test]
fn spelling_correction_does_not_rewrite_an_exact_alias() {
    let mut resolver = resolver();
    resolver
        .update(Entity::new(Lamp::Couch, "floor lamp").with_aliases([
            "bed, light",
            "bed  light",
            "bed\t\u{2003}light",
        ]))
        .unwrap();
    resolver
        .update(Entity::new(Lamp::Kitchen, "bed light"))
        .unwrap();
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    let mut handler = Action::handler(&resolver, record);
    for (line, threshold, action) in [
        ("turn on bed, light", 1.0, Action::TurnOn),
        ("turn on bed  light", 1.0, Action::TurnOn),
        ("trun on bed  light", 0.2, Action::TurnOn),
        ("trun on bed\t\u{2003}light", 0.2, Action::TurnOn),
        ("trun on bed, light", 0.2, Action::TurnOn),
        ("trun  on bed  light", 0.2, Action::TurnOn),
        ("trun\ton bed\t\u{2003}light", 0.2, Action::TurnOn),
        ("trun  off it", 0.2, Action::TurnOff),
    ] {
        assert_eq!(
            conversation
                .turn(Query::new(line), threshold, &mut handler)
                .unwrap(),
            TurnOutcome::Executed((action, vec![Lamp::Couch])),
            "{line}"
        );
    }
    // The tiny model knows "hello". This paraphrase exercises partial spelling correction.
    let mut vocabulary = RuntimeVocabulary::<Action>::new();
    vocabulary
        .insert_explicit("TurnOn", "hello {target}")
        .unwrap();
    let mut handler = CommandHandler::new(&resolver, vocabulary, record);
    let paraphrase = Query::new("please hello bed, light");
    assert_eq!(
        conversation.turn(paraphrase, 0.2, &mut handler).unwrap(),
        TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Couch]))
    );
}

#[test]
fn spelling_corrects_a_command_with_an_excluded_alias_inside_its_target() {
    let mut resolver = resolver();
    resolver
        .update(Entity::new(Lamp::Couch, "living room lamp").with_scope(Room::Living))
        .unwrap();
    resolver
        .update(
            Entity::new(Lamp::Kitchen, "kitchen lamp")
                .with_alias("lamp")
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    resolver.set_scope(ResolveScope::Within(Room::Living));
    let mut conversation = Conversation::new(Embedder::new(TINY_2D));
    let mut handler = Action::handler(&resolver, record);
    for line in ["turn on living room lamp", "trun on living room lamp"] {
        assert_eq!(
            conversation
                .turn(Query::new(line), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Couch])),
            "{line}"
        );
    }
}

#[test]
fn spelling_does_not_truncate_a_declared_selector_to_a_different_target() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
    enum Select {
        #[command("turn on main {target}")]
        On,
    }

    let mut resolver = resolver();
    resolver
        .update(
            Entity::new(Lamp::Couch, "lamp")
                .with_alias("main; lamp")
                .with_scope(Room::Living),
        )
        .unwrap();
    resolver
        .update(
            Entity::new(Lamp::Kitchen, "kitchen lamp")
                .with_alias("main, lamp")
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    assert_eq!(
        resolver.resolve_targets("main, lamp"),
        TargetMatch::Resolved(vec![Lamp::Kitchen])
    );
    for scope in [ResolveScope::Within(Room::Living), ResolveScope::Global] {
        resolver.set_scope(scope);
        let mut conversation = Conversation::new(Embedder::new(TINY_2D));
        let mut handler = Select::handler(&resolver, |_, ids: &[Lamp]| {
            Ok::<_, Infallible>(ids.to_vec())
        });
        for line in ["turn on main lamp", "turn on main; lamp"] {
            assert_eq!(
                conversation
                    .turn(Query::new(line), 0.2, &mut handler)
                    .unwrap(),
                TurnOutcome::Executed(vec![Lamp::Couch]),
                "{line} in {scope:?}"
            );
        }
        assert_eq!(
            conversation
                .turn(Query::new("turn on main, lamp"), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::Unrecognized,
            "{scope:?}"
        );
    }
}

#[test]
fn a_choice_with_one_member_in_scope_still_asks_before_dispatch() {
    let mut resolver = resolver();
    resolver
        .insert_choice("lamp", [Lamp::Kitchen, Lamp::Couch])
        .unwrap();
    resolver.set_scope(ResolveScope::Within(Room::Living));
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    let calls = Cell::new(0);
    let mut handler = Action::handler(&resolver, |action, ids: &[Lamp]| {
        calls.set(calls.get() + 1);
        record(action, ids)
    });
    assert_eq!(
        conversation
            .turn(Query::new("turn on lamp"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Clarify(vec![Lamp::Couch])
    );
    assert_eq!(calls.get(), 0);
    assert_eq!(
        conversation
            .turn(Query::new("floor lamp"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Couch]))
    );
    assert_eq!(calls.get(), 1);
}

#[test]
fn a_choice_with_no_members_in_scope_never_dispatches_to_a_similar_target() {
    let mut resolver = resolver();
    resolver.insert_choice("hello", [Lamp::Kitchen]).unwrap();
    resolver.set_scope(ResolveScope::Within(Room::Living));
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D)).build();
    let mut handler = Action::handler(&resolver, record);
    for threshold in [1.0, 0.2] {
        assert_eq!(
            conversation
                .turn(Query::new("turn on hello"), threshold, &mut handler)
                .unwrap(),
            TurnOutcome::NeedTarget
        );
    }
}

#[test]
fn a_description_resolves_by_meaning_within_the_scope() {
    let mut resolver = resolver();
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    {
        let mut handler = Action::handler(&resolver, record);
        assert_eq!(
            conversation
                .turn(Query::new("turn on hello"), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::Clarify(vec![Lamp::Couch, Lamp::Kitchen])
        );
        assert_eq!(
            conversation
                .turn(Query::new("kitchen lamp"), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Kitchen]))
        );
    }
    resolver.set_scope(ResolveScope::Within(Room::Living));
    let mut handler = Action::handler(&resolver, record);
    assert_eq!(
        conversation
            .turn(Query::new("turn on hello"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Couch]))
    );
    assert_eq!(
        conversation
            .turn(Query::new("turn off it"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOff, vec![Lamp::Couch]))
    );
}

#[test]
fn spelling_distinguishes_a_remembered_reference_from_an_excluded_alias() {
    let mut resolver = resolver();
    resolver
        .update(
            Entity::new(Lamp::Kitchen, "kitchen lamp")
                .with_aliases(["off", "it,"])
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    resolver.set_scope(ResolveScope::Within(Room::Living));
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    let mut handler = Action::handler(&resolver, record);
    for (line, action) in [
        ("turn on floor lamp", Action::TurnOn),
        ("trun off it", Action::TurnOff),
        ("trun  off it", Action::TurnOff),
        ("trun\toff it", Action::TurnOff),
    ] {
        assert_eq!(
            conversation
                .turn(Query::new(line), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::Executed((action, vec![Lamp::Couch])),
            "{line}"
        );
    }
    for (line, expected) in [
        ("turn off it,", TurnOutcome::NeedTarget),
        ("trun off it,", TurnOutcome::Unrecognized),
        ("trun  off it,", TurnOutcome::Unrecognized),
    ] {
        assert_eq!(
            conversation
                .turn(Query::new(line), 0.2, &mut handler)
                .unwrap(),
            expected,
            "{line}"
        );
    }
}

#[test]
fn spelling_does_not_truncate_a_declared_selector_to_a_remembered_reference() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
    #[commands(previous = "light")]
    enum Switch {
        #[command("turn on {target}")]
        On,
        #[command("turn off main {target}")]
        Off,
    }

    let mut resolver = resolver();
    resolver
        .update(Entity::new(Lamp::Couch, "floor lamp").with_scope(Room::Living))
        .unwrap();
    resolver
        .update(
            Entity::new(Lamp::Kitchen, "kitchen lamp")
                .with_alias("main  light")
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    resolver.set_scope(ResolveScope::Within(Room::Living));

    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    let calls = Cell::new(0);
    let mut handler = Switch::handler(&resolver, |action, ids: &[Lamp]| {
        calls.set(calls.get() + 1);
        Ok::<_, Infallible>((action, ids.to_vec()))
    });

    for (line, action) in [
        ("turn on floor lamp", Switch::On),
        ("trun off main light", Switch::Off),
    ] {
        assert_eq!(
            conversation
                .turn(Query::new(line), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::Executed((action, vec![Lamp::Couch])),
            "{line}"
        );
    }
    assert_eq!(calls.get(), 2);

    for (line, threshold, expected) in [
        ("turn on main  light", 1.0, TurnOutcome::NeedTarget),
        ("trun off main  light", 1.0, TurnOutcome::Unrecognized),
        ("trun off main  light", 0.2, TurnOutcome::Unrecognized),
    ] {
        let outcome = conversation
            .turn(Query::new(line), threshold, &mut handler)
            .unwrap();
        assert_eq!(
            (outcome, calls.get()),
            (expected, 2),
            "{line} at {threshold}"
        );
    }
}

#[test]
fn spelling_keeps_a_declared_reply_from_becoming_a_targetless_command() {
    let mut resolver = resolver();
    resolver
        .update(
            Entity::new(Lamp::Kitchen, "kitchen lamp")
                .with_aliases(["off,", "off"])
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    resolver
        .insert_choice("main light", [Lamp::Couch, Lamp::Kitchen])
        .unwrap();
    let mut vocabulary = RuntimeVocabulary::<Action>::new();
    vocabulary
        .insert_explicit("TurnOn", "turn on {target}")
        .unwrap();
    vocabulary.insert_previous("TurnOff", "off").unwrap();
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    let calls = Cell::new(0);
    let dispatch = |action, ids: &[Lamp]| {
        calls.set(calls.get() + 1);
        record(action, ids)
    };
    {
        let mut handler = CommandHandler::new(&resolver, vocabulary.clone(), dispatch);
        assert_eq!(
            conversation
                .turn(Query::new("turn on floor lamp"), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Couch]))
        );
        assert_eq!(
            conversation
                .turn(Query::new("turn on main light"), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::Clarify(vec![Lamp::Couch, Lamp::Kitchen])
        );
    }
    resolver.set_scope(ResolveScope::Within(Room::Living));
    let mut handler = CommandHandler::new(&resolver, vocabulary, dispatch);
    let outcome = conversation
        .turn(Query::new("off,"), 0.2, &mut handler)
        .unwrap();
    assert_eq!(
        (outcome, calls.get()),
        (TurnOutcome::Clarify(vec![Lamp::Couch]), 1)
    );

    for (line, action) in [
        ("floor lamp", Action::TurnOn),
        ("offf", Action::TurnOff),
        ("off", Action::TurnOff),
    ] {
        assert_eq!(
            conversation
                .turn(Query::new(line), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::Executed((action, vec![Lamp::Couch])),
            "{line}"
        );
    }
}

#[test]
fn a_pending_choice_checks_the_current_scope() {
    let mut resolver = resolver();
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    assert_eq!(
        conversation
            .turn(
                Query::new("turn on main light"),
                0.2,
                &mut Action::handler(&resolver, record)
            )
            .unwrap(),
        TurnOutcome::Clarify(vec![Lamp::Couch, Lamp::Kitchen])
    );
    resolver.set_scope(ResolveScope::Within(Room::Kitchen));
    let mut handler = Action::handler(&resolver, record);
    assert_eq!(
        conversation
            .turn(Query::new("floor lamp"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Clarify(vec![Lamp::Kitchen])
    );
    assert_eq!(
        conversation
            .turn(Query::new("kitchen lamp"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Kitchen]))
    );
}

#[test]
fn pending_canonical_names_take_priority_over_other_pending_aliases() {
    let mut resolver = resolver();
    resolver
        .update(Entity::new(Lamp::Couch, "floor lamp").with_aliases(["main light", "kitchen lamp"]))
        .unwrap();
    resolver
        .update(
            Entity::new(Lamp::Kitchen, "kitchen lamp").with_aliases(["main light", "floor lamp"]),
        )
        .unwrap();
    resolver
        .insert_choice("standing lamp", [Lamp::Couch])
        .unwrap();
    let mut handler = CommandHandler::new(&resolver, Vocabulary::<Action>::derived(), record);
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    for (reply, id) in [("floor lamp", Lamp::Couch), ("kitchen lamp", Lamp::Kitchen)] {
        assert_eq!(
            conversation
                .turn(Query::new("turn on main light"), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::Clarify(vec![Lamp::Couch, Lamp::Kitchen])
        );
        assert_eq!(
            conversation
                .turn(Query::new(reply), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::Executed((Action::TurnOn, vec![id])),
            "{reply}"
        );
    }
    assert_eq!(
        conversation
            .turn(Query::new("turn on standing lamp"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Clarify(vec![Lamp::Couch])
    );
    assert_eq!(
        conversation
            .turn(Query::new("kitchen lamp"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Couch]))
    );
}

#[test]
fn remembered_targets_must_be_in_scope_but_explicit_groups_stay_whole() {
    let mut resolver = resolver();
    resolver
        .insert_group(["both lamps"], [Lamp::Kitchen, Lamp::Couch])
        .unwrap();
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    assert_eq!(
        conversation
            .turn(
                Query::new("turn on floor lamp"),
                0.2,
                &mut Action::handler(&resolver, record)
            )
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Couch]))
    );
    resolver.set_scope(ResolveScope::Within(Room::Kitchen));
    let mut handler = Action::handler(&resolver, record);
    assert_eq!(
        conversation
            .turn(Query::new("turn off it"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::NeedTarget
    );
    assert_eq!(
        conversation
            .turn(Query::new("turn on both lamps"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Kitchen, Lamp::Couch]))
    );
    assert_eq!(
        conversation
            .turn(Query::new("turn off it"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Clarify(vec![Lamp::Kitchen])
    );
    assert_eq!(
        conversation
            .turn(Query::new("kitchen lamp"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOff, vec![Lamp::Kitchen]))
    );
    drop(handler);
    resolver.set_scope(ResolveScope::Global);
    assert_eq!(
        conversation
            .turn(
                Query::new("turn on it"),
                0.2,
                &mut Action::handler(&resolver, record)
            )
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Kitchen]))
    );
}

#[test]
fn previous_reference_to_a_removed_entity_needs_a_target() {
    let mut resolver = resolver();
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    {
        let mut handler = Action::handler(&resolver, record);
        for (line, action) in [
            ("turn on floor lamp", Action::TurnOn),
            ("turn off it", Action::TurnOff),
        ] {
            assert_eq!(
                conversation
                    .turn(Query::new(line), 0.2, &mut handler)
                    .unwrap(),
                TurnOutcome::Executed((action, vec![Lamp::Couch])),
                "{line}"
            );
        }
    }
    assert_eq!(resolver.remove(Lamp::Couch).unwrap().id, Lamp::Couch);
    let mut handler = Action::handler(&resolver, |_, _: &[Lamp]| -> Result<(), Infallible> {
        panic!("a removed target must not dispatch");
    });
    assert_eq!(
        conversation
            .turn(Query::new("turn off it"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::NeedTarget
    );
}

#[test]
fn unknown_words_never_become_a_target() {
    let resolver = resolver();
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    let mut handler = Action::handler(&resolver, record);
    assert_eq!(
        conversation
            .turn(Query::new("turn on xyzzy"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::NeedTarget
    );
    assert_eq!(
        conversation
            .turn(Query::new("turn on world"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::NeedTarget
    );
}

#[test]
fn a_misspelled_name_is_corrected_before_the_meaning_decides() {
    // `fox` is as close to `world fox` as to `hello fox`, so the meaning alone is ambiguous.
    let mut catalog = EntityCatalog::<Lamp, Room>::new();
    catalog
        .insert(Entity::new(Lamp::Couch, "world fox"))
        .unwrap();
    catalog
        .insert(Entity::new(Lamp::Kitchen, "hello fox"))
        .unwrap();
    let resolver =
        EntityResolver::new(&Embedder::new(TINY_2D), catalog, ResolvePolicy::DEFAULT).unwrap();
    let mut conversation = Conversation::builder(Embedder::new(TINY_2D))
        .context(2)
        .build();
    let mut handler = Action::handler(&resolver, record);
    assert_eq!(
        conversation
            .turn(Query::new("turn on wrld fox"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Executed((Action::TurnOn, vec![Lamp::Couch]))
    );
}
