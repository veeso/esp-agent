//! Resolves informal references to the lamps of a home, within a room. The Resolving Entities
//! guide includes it.

#[path = "../../../examples/entity-resolution/src/catalog.rs"]
mod catalog;

use catalog::{Lamp, Room, home, scoped_reference};
use esp_agent::entity_resolution::{
    Entity, EntityResolver, Resolution, ResolvePolicy, ResolveScope,
};
use esp_agent::model::{Embedder, Model, model};
use esp_agent::ranking::Query;

static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");

fn resolver() -> EntityResolver<Lamp, Room> {
    EntityResolver::new(&Embedder::new(USEM), home(), ResolvePolicy::DEFAULT).unwrap()
}

#[test]
fn a_scoped_reference_resolves_to_its_id() {
    let resolver = resolver();
    let living = ResolveScope::Within(Room::Living);
    // An alias names the lamp.
    assert_eq!(
        resolver
            .resolve(Query::new("the standing lamp"), living)
            .unwrap(),
        Resolution::Resolved(vec![Lamp::Couch])
    );
    // So does its description.
    assert_eq!(
        resolver
            .resolve(Query::new("the lamp by the couch"), living)
            .unwrap(),
        Resolution::Resolved(vec![Lamp::Couch])
    );
}

#[test]
fn a_shared_alias_needs_clarification_until_the_scope_decides() {
    let resolver = resolver();
    // ANCHOR: ambiguity
    assert_eq!(
        resolver
            .resolve(Query::new("main light"), ResolveScope::Global)
            .unwrap(),
        Resolution::Ambiguous(vec![Lamp::Ceiling, Lamp::Kitchen])
    );
    assert_eq!(
        resolver
            .resolve(
                Query::new("main light"),
                ResolveScope::Within(Room::Kitchen)
            )
            .unwrap(),
        Resolution::Resolved(vec![Lamp::Kitchen])
    );
    // ANCHOR_END: ambiguity
}

#[test]
fn removed_and_changed_entities_leave_no_stale_match() {
    let mut resolver = resolver();
    let living = ResolveScope::Within(Room::Living);
    // ANCHOR: refresh
    resolver.remove(Lamp::Couch);
    let result = resolver
        .resolve(Query::new("the lamp by the couch"), living)
        .unwrap();
    if let Resolution::Resolved(ids) | Resolution::Ambiguous(ids) = result {
        assert!(!ids.contains(&Lamp::Couch));
    }

    resolver
        .update(
            Entity::new(Lamp::Kitchen, "kitchen lamp")
                .with_alias("main light")
                .with_alias("pantry light")
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    assert_eq!(
        resolver
            .resolve(
                Query::new("pantry light"),
                ResolveScope::Within(Room::Kitchen)
            )
            .unwrap(),
        Resolution::Resolved(vec![Lamp::Kitchen])
    );
    // ANCHOR_END: refresh
}

#[test]
fn removing_the_ceiling_lamp_resolves_the_global_alias_to_the_kitchen() {
    let mut resolver = resolver();
    resolver.remove(Lamp::Ceiling);
    assert_eq!(
        resolver
            .resolve(Query::new("main light"), ResolveScope::Global)
            .unwrap(),
        Resolution::Resolved(vec![Lamp::Kitchen])
    );
}

#[test]
fn serial_queries_can_narrow_the_scope_for_one_lookup() {
    let resolver = resolver();
    for (line, expected) in [
        (
            "main light",
            Resolution::Ambiguous(vec![Lamp::Ceiling, Lamp::Kitchen]),
        ),
        (
            "kitchen: main light",
            Resolution::Resolved(vec![Lamp::Kitchen]),
        ),
        (
            "living room: main light",
            Resolution::Resolved(vec![Lamp::Ceiling]),
        ),
        (
            "main light",
            Resolution::Ambiguous(vec![Lamp::Ceiling, Lamp::Kitchen]),
        ),
    ] {
        let (reference, scope) = scoped_reference(line);
        assert_eq!(
            resolver.resolve(Query::new(reference), scope).unwrap(),
            expected
        );
    }
}

#[cfg(feature = "turns")]
#[test]
fn an_excluded_exact_selector_does_not_dispatch_to_a_similar_lamp() {
    use esp_agent::entity_resolution::{EntityCatalog, UnresolvedReason};
    use esp_agent::turns::{Conversation, TurnCommands, TurnOutcome};

    #[derive(Clone, Copy, PartialEq, Eq, TurnCommands)]
    enum Action {
        #[command("turn on {target}")]
        On,
    }

    let embedder = Embedder::new(USEM);
    let mut catalog = EntityCatalog::new();
    catalog
        .insert(
            Entity::new(Lamp::Kitchen, "kitchen lamp")
                .with_aliases(["kitchen light", "both lamps", "desk, lamp"])
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    catalog
        .insert(
            Entity::new(Lamp::Couch, "living room lamp")
                .with_alias("desk lamp")
                .with_description("lamp by the couch")
                .with_scope(Room::Living),
        )
        .unwrap();
    catalog
        .insert_group(["both lamps"], [Lamp::Couch, Lamp::Kitchen])
        .unwrap();
    let mut resolver = EntityResolver::new(&embedder, catalog, ResolvePolicy::DEFAULT).unwrap();
    resolver.set_scope(ResolveScope::Within(Room::Living));
    let mut conversation = Conversation::new(embedder);
    let mut handler = Action::handler(&resolver, |_, ids: &[Lamp]| {
        Ok::<_, core::convert::Infallible>(ids.to_vec())
    });
    for (line, expected) in [
        ("turn on kitchen lamp", TurnOutcome::NeedTarget),
        ("turn on kitchen light", TurnOutcome::NeedTarget),
        (
            "turn on the lamp by the couch",
            TurnOutcome::Executed(vec![Lamp::Couch]),
        ),
        (
            "turn on both lamps",
            TurnOutcome::Executed(vec![Lamp::Couch, Lamp::Kitchen]),
        ),
    ] {
        assert_eq!(
            conversation
                .turn(Query::new(line), 1.0, &mut handler)
                .unwrap(),
            expected,
            "{line}"
        );
    }
    for threshold in [1.0, 0.2] {
        for (line, expected) in [
            ("turn on desk, lamp", TurnOutcome::NeedTarget),
            (
                "please turn on desk, lamp",
                if threshold == 1.0 {
                    TurnOutcome::Unrecognized
                } else {
                    TurnOutcome::NeedTarget
                },
            ),
            (
                "turn on desk lamp",
                TurnOutcome::Executed(vec![Lamp::Couch]),
            ),
            (
                "turn on both lamps",
                TurnOutcome::Executed(vec![Lamp::Couch, Lamp::Kitchen]),
            ),
        ] {
            assert_eq!(
                conversation
                    .turn(Query::new(line), threshold, &mut handler)
                    .unwrap(),
                expected,
                "{line} at {threshold}"
            );
        }
    }
    let mixed = conversation
        .turn(Query::new("trun on desk, lamp"), 0.2, &mut handler)
        .unwrap();
    assert!(
        matches!(mixed, TurnOutcome::NeedTarget | TurnOutcome::Unrecognized),
        "{mixed:?}"
    );
    for text in ["kitchen lamp", "kitchen light", "desk, lamp"] {
        assert_eq!(
            resolver
                .resolve(
                    Query::new(text).filter(|id: &Lamp| *id != Lamp::Kitchen),
                    ResolveScope::Global,
                )
                .unwrap(),
            Resolution::Unknown(UnresolvedReason::NoCandidates),
            "{text}"
        );
    }
}

#[cfg(feature = "turns")]
#[test]
fn ranked_turn_binds_the_longer_exact_alias() {
    use std::convert::Infallible;

    use esp_agent::entity_resolution::EntityCatalog;
    use esp_agent::turns::{Conversation, TurnCommands, TurnOutcome};

    #[derive(Clone, Copy, PartialEq, Eq, TurnCommands)]
    enum Action {
        #[command("turn on {target}")]
        On,
    }

    let embedder = Embedder::new(USEM);
    let mut catalog = EntityCatalog::<Lamp, Room>::new();
    catalog
        .insert(Entity::new(Lamp::Couch, "light").with_scope(Room::Living))
        .unwrap();
    catalog
        .insert(
            Entity::new(Lamp::Ceiling, "ceiling light")
                .with_alias("main light")
                .with_description("lamp near the couch"),
        )
        .unwrap();
    let mut resolver = EntityResolver::new(&embedder, catalog, ResolvePolicy::DEFAULT).unwrap();
    let mut handler = Action::handler(&resolver, |_, ids: &[Lamp]| {
        Ok::<_, Infallible>(ids.to_vec())
    });
    let mut conversation = Conversation::new(embedder);
    for line in ["turn on main light", "please turn on main light"] {
        assert_eq!(
            conversation
                .turn(Query::new(line), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::Executed(vec![Lamp::Ceiling]),
            "{line}"
        );
    }
    assert_eq!(
        conversation
            .turn(Query::new("turn on lamp near the couch"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Executed(vec![Lamp::Ceiling])
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("please turn on lamp near the couch"),
                0.2,
                &mut handler
            )
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    drop(handler);
    resolver.set_scope(ResolveScope::Within(Room::Living));
    let mut handler = Action::handler(&resolver, |_, ids: &[Lamp]| {
        Ok::<_, Infallible>(ids.to_vec())
    });
    for line in ["turn on main light", "please turn on main light"] {
        assert_eq!(
            conversation
                .turn(Query::new(line), 0.2, &mut handler)
                .unwrap(),
            TurnOutcome::NeedTarget,
            "{line}"
        );
    }
    assert_eq!(
        conversation
            .turn(Query::new("please turn on light"), 0.2, &mut handler)
            .unwrap(),
        TurnOutcome::Executed(vec![Lamp::Couch])
    );
}
