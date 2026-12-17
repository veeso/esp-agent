//! Checks scoped entity resolution through a real model folder.

#[path = "support/fixture.rs"]
mod fixture;

use ResolveScope::{Global, Within};
use esp_agent_entity_resolution::{
    Entity, EntityCatalog, EntityResolver, Resolution, ResolveError, ResolvePolicy, ResolveScope,
    ResolverError, ResolverLimits, UnresolvedReason,
};
use esp_agent_model::Embedder;
use esp_agent_ranking::{Query, Ranking};
use fixture::Lamp::{Ceiling, Couch, Kitchen, Porch};
use fixture::{Lamp, Room, TINY_2D, catalog, resolve, resolver};

#[test]
fn a_unique_alias_in_scope_resolves_to_its_id() {
    let resolver = resolver();
    assert_eq!(
        resolve(&resolver, "the standing lamp", Within(Room::Living)),
        Resolution::Resolved(vec![Couch])
    );
    // An exact alias outside the scope does not fall back to the model.
    assert_eq!(
        resolve(&resolver, "standing lamp", Within(Room::Kitchen)),
        Resolution::Unknown(UnresolvedReason::NoCandidates)
    );
}

#[test]
fn equal_descriptions_need_clarification_until_scope_decides() {
    let resolver = resolver();
    let hint_calls = core::cell::Cell::new(0);
    let query = || {
        Query::<Lamp>::new("hello").hint(|id: &Lamp| {
            hint_calls.set(hint_calls.get() + 1);
            *id == Kitchen
        })
    };
    assert_eq!(
        resolver.resolve(query(), Global).unwrap(),
        Resolution::Ambiguous(vec![Couch, Kitchen])
    );
    assert_eq!(
        resolver.resolve(query(), Within(Room::Living)).unwrap(),
        Resolution::Resolved(vec![Couch])
    );
    assert_eq!(
        hint_calls.get(),
        0,
        "entity resolution must not consult a hint"
    );
    // `fox` is as close to `hello` as to `world`.
    assert_eq!(
        resolve(&resolver, "fox", Within(Room::Living)),
        Resolution::Ambiguous(vec![Couch, Ceiling])
    );
    assert_eq!(
        resolve(&resolver, "world", Within(Room::Kitchen)),
        Resolution::Unknown(UnresolvedReason::BelowMinSimilarity)
    );
}

#[test]
fn a_group_alias_resolves_to_the_whole_group_in_any_scope() {
    let resolver = resolver();
    for scope in [Global, Within(Room::Kitchen)] {
        assert_eq!(
            resolve(&resolver, "all lamps", scope),
            Resolution::Resolved(vec![Kitchen, Ceiling, Couch])
        );
    }
    let only_kitchen = resolver
        .resolve(
            Query::new("all lamps").filter(|id: &Lamp| *id == Kitchen),
            Global,
        )
        .unwrap();
    assert_eq!(
        only_kitchen,
        Resolution::Resolved(vec![Kitchen, Ceiling, Couch])
    );
}

#[test]
fn a_choice_keeps_only_its_members_in_scope() {
    let mut resolver = resolver();
    // Kitchen has the description `hello` but does not belong to this choice.
    resolver.insert_choice("hello", [Ceiling, Couch]).unwrap();
    assert_eq!(
        resolve(&resolver, "hello", Global),
        Resolution::Ambiguous(vec![Ceiling, Couch])
    );
    assert_eq!(
        resolve(&resolver, "hello", Within(Room::Kitchen)),
        Resolution::Unknown(UnresolvedReason::NoCandidates)
    );
    assert_eq!(
        resolver
            .resolve(Query::new("hello").filter(|id: &Lamp| *id == Couch), Global)
            .unwrap(),
        Resolution::Ambiguous(vec![Couch])
    );
    assert_eq!(
        resolver
            .resolve(
                Query::new("hello").filter(|id: &Lamp| *id == Kitchen),
                Global
            )
            .unwrap(),
        Resolution::Unknown(UnresolvedReason::NoCandidates)
    );
    resolver
        .update(
            Entity::new(Kitchen, "kitchen lamp")
                .with_alias("hello")
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    assert_eq!(
        resolve(&resolver, "hello", Within(Room::Kitchen)),
        Resolution::Resolved(vec![Kitchen])
    );
}

#[test]
fn semantic_lookup_ignores_articles_before_truncating() {
    let mut embedder = Embedder::new(TINY_2D);
    embedder.config_mut().max_length = 1;
    for description in ["hello", "the hello"] {
        let mut catalog = EntityCatalog::<Lamp, Room>::new();
        catalog
            .insert(Entity::new(Couch, "floor lamp").with_description(description))
            .unwrap();
        let resolver = EntityResolver::new(&embedder, catalog, ResolvePolicy::DEFAULT).unwrap();
        for query in ["hello", " The hello! "] {
            assert_eq!(
                resolve(&resolver, query, Global),
                Resolution::Resolved(vec![Couch]),
                "description={description:?}, query={query:?}"
            );
        }
    }
}

#[test]
fn semantic_contenders_need_a_gap_strictly_below_the_margin_unless_tied() {
    let embedder = Embedder::new(TINY_2D);
    let mut catalog = EntityCatalog::<Lamp, Room>::new();
    catalog
        .insert(Entity::new(Couch, "floor lamp").with_description("hello"))
        .unwrap();
    catalog
        .insert(Entity::new(Ceiling, "ceiling lamp").with_description("world"))
        .unwrap();
    let mut resolver = EntityResolver::new(&embedder, catalog, ResolvePolicy::DEFAULT).unwrap();
    // The axis-aligned prototypes tie for `fox`. Adding `hello` favors Couch,
    // while Ceiling still scores above the default similarity floor.
    let query = "hello fox";
    let runner_up = embedder.similarity(query, "world");
    let gap = embedder.similarity(query, "hello") - runner_up;
    for margin in [gap.next_down(), gap] {
        resolver
            .set_policy(ResolvePolicy::DEFAULT.min_margin(margin))
            .unwrap();
        assert_eq!(
            resolve(&resolver, query, Global),
            Resolution::Resolved(vec![Couch])
        );
    }
    let policy = ResolvePolicy::DEFAULT.min_margin(gap.next_up());
    resolver.set_policy(policy).unwrap();
    assert_eq!(
        resolve(&resolver, query, Global),
        Resolution::Ambiguous(vec![Couch, Ceiling])
    );
    // Inside the same margin, Ceiling is a contender only if it meets the floor.
    resolver
        .set_policy(policy.min_similarity(runner_up))
        .unwrap();
    assert_eq!(
        resolve(&resolver, query, Global),
        Resolution::Ambiguous(vec![Couch, Ceiling])
    );
    resolver
        .set_policy(policy.min_similarity(runner_up.next_up()))
        .unwrap();
    assert_eq!(
        resolve(&resolver, query, Global),
        Resolution::Resolved(vec![Couch])
    );
    resolver
        .set_policy(ResolvePolicy::DEFAULT.min_margin(0.0))
        .unwrap();
    assert_eq!(
        resolve(&resolver, "fox", Global),
        Resolution::Ambiguous(vec![Couch, Ceiling])
    );
}

#[test]
fn names_groups_and_choices_win_over_aliases_in_either_insertion_order() {
    for alias_first in [true, false] {
        let mut catalog = EntityCatalog::<Lamp, Room>::new();
        let alias =
            || Entity::new(Porch, "porch lamp").with_aliases(["kitchen lamp", "all lamps", "lamp"]);
        if alias_first {
            catalog.insert(alias()).unwrap();
        }
        catalog
            .insert(Entity::new(Kitchen, "kitchen lamp"))
            .unwrap();
        catalog.insert(Entity::new(Couch, "floor lamp")).unwrap();
        catalog
            .insert_group(["all lamps"], [Kitchen, Couch])
            .unwrap();
        catalog.insert_choice("lamp", [Couch, Kitchen]).unwrap();
        if !alias_first {
            catalog.insert(alias()).unwrap();
        }
        let resolver =
            EntityResolver::new(&Embedder::new(TINY_2D), catalog, ResolvePolicy::DEFAULT).unwrap();
        for (text, expected) in [
            ("The Kitchen Lamp.", Resolution::Resolved(vec![Kitchen])),
            ("all lamps", Resolution::Resolved(vec![Kitchen, Couch])),
            ("lamp", Resolution::Ambiguous(vec![Couch, Kitchen])),
        ] {
            assert_eq!(
                resolve(&resolver, text, Global),
                expected,
                "{text}, alias first: {alias_first}"
            );
        }
        assert_eq!(
            resolver
                .resolve(
                    Query::new("kitchen lamp").filter(|id: &Lamp| *id != Kitchen),
                    Global
                )
                .unwrap(),
            Resolution::Resolved(vec![Porch]),
            "alias first: {alias_first}"
        );
    }
}

#[test]
fn scope_and_filter_restrict_the_candidates() {
    let resolver = resolver();
    assert_eq!(
        resolve(&resolver, "kitchen lamp", Within(Room::Living)),
        Resolution::Unknown(UnresolvedReason::NoCandidates)
    );
    let not_kitchen = resolver
        .resolve(
            Query::new("hello").filter(|id: &Lamp| *id != Kitchen),
            Global,
        )
        .unwrap();
    assert_eq!(not_kitchen, Resolution::Resolved(vec![Couch]));
    let nothing = resolver
        .resolve(Query::new("hello").filter(|_: &Lamp| false), Global)
        .unwrap();
    assert_eq!(nothing, Resolution::Unknown(UnresolvedReason::NoCandidates));
}

#[test]
fn unscoped_entities_match_only_globally() {
    let mut catalog = catalog();
    catalog
        .insert(Entity::new(Porch, "porch lamp").with_description("fox"))
        .unwrap();
    let resolver =
        EntityResolver::new(&Embedder::new(TINY_2D), catalog, ResolvePolicy::DEFAULT).unwrap();
    assert_eq!(
        resolve(&resolver, "porch lamp", Global),
        Resolution::Resolved(vec![Porch])
    );
    assert_eq!(
        resolve(&resolver, "porch lamp", Within(Room::Living)),
        Resolution::Unknown(UnresolvedReason::NoCandidates)
    );
}

#[test]
fn prototypes_without_known_words_are_skipped() {
    let mut catalog = EntityCatalog::<Lamp, Room>::new();
    catalog
        .insert(Entity::new(Porch, "porch lamp").with_alias("outside"))
        .unwrap();
    let limits = ResolverLimits {
        max_entities: 1,
        max_prototypes: 0,
    };
    let resolver = EntityResolver::with_limits(
        &Embedder::new(TINY_2D),
        catalog,
        ResolvePolicy::DEFAULT,
        limits,
    )
    .unwrap();
    assert_eq!(
        resolve(&resolver, "outside", Global),
        Resolution::Resolved(vec![Porch])
    );
    assert_eq!(
        resolve(&resolver, "hello", Global),
        Resolution::Unknown(UnresolvedReason::BelowMinSimilarity)
    );
}

#[test]
fn zero_embeddings_are_not_evidence_at_a_zero_similarity_floor() {
    use esp_agent_model::_private::{Encoding, RawModel, compile_model, model};

    // The fixture's `hotdog` row is zero. Permit the tokenizer to reach it.
    let embedder = Embedder::new(model(RawModel {
        max_chars_per_word: 6,
        ..compile_model!("../esp-agent-model/tests/fixtures/tiny-2d")
    }));
    let mut catalog = EntityCatalog::<Lamp, Room>::new();
    catalog
        .insert(Entity::new(Couch, "floor lamp").with_description("hotdog"))
        .unwrap();
    let mut resolver = EntityResolver::new(
        &embedder,
        catalog,
        ResolvePolicy::DEFAULT.min_similarity(0.0),
    )
    .unwrap();
    assert_eq!(
        resolve(&resolver, "floor lamp", Global),
        Resolution::Resolved(vec![Couch])
    );
    assert_eq!(
        resolve(&resolver, "hello", Global),
        Resolution::Unknown(UnresolvedReason::BelowMinSimilarity),
        "zero prototype"
    );
    resolver
        .update(Entity::new(Couch, "floor lamp").with_description("hello"))
        .unwrap();
    assert_eq!(
        resolve(&resolver, "hotdog", Global),
        Resolution::Unknown(UnresolvedReason::BelowMinSimilarity),
        "zero query"
    );
    assert_eq!(
        resolve(&resolver, "world", Global),
        Resolution::Resolved(vec![Couch])
    );
}

#[test]
fn resolve_rejects_input_and_rankings_it_cannot_judge() {
    let resolver = resolver();
    assert_eq!(
        resolve(&resolver, "  ", Global),
        Resolution::Unknown(UnresolvedReason::EmptyInput)
    );
    assert_eq!(
        resolver.resolve(Query::new("hello").with_ranking(Ranking::lexical()), Global),
        Err(ResolveError::IncompatibleRanking)
    );
    let empty = EntityResolver::<Lamp, Room>::new(
        &Embedder::new(TINY_2D),
        EntityCatalog::new(),
        ResolvePolicy::DEFAULT,
    )
    .unwrap();
    assert_eq!(
        resolve(&empty, "hello", Global),
        Resolution::Unknown(UnresolvedReason::NoCandidates)
    );
}

#[test]
fn a_zero_token_budget_does_not_make_a_reference_empty() {
    let mut embedder = Embedder::new(TINY_2D);
    embedder.config_mut().max_length = 0;
    let resolver = EntityResolver::new(&embedder, catalog(), ResolvePolicy::DEFAULT).unwrap();
    assert_eq!(
        resolve(&resolver, "standing lamp", Global),
        Resolution::Resolved(vec![Couch])
    );
    assert_eq!(
        resolve(&resolver, "   ", Global),
        Resolution::Unknown(UnresolvedReason::EmptyInput)
    );
    assert_eq!(
        resolve(&resolver, "hello", Global),
        Resolution::Unknown(UnresolvedReason::ZeroTokenBudget)
    );
}

#[test]
fn construction_checks_the_policy_and_the_limits() {
    let embedder = Embedder::new(TINY_2D);
    let bad = ResolvePolicy::DEFAULT.min_margin(f32::NAN);
    assert!(matches!(
        EntityResolver::new(&embedder, catalog(), bad),
        Err(ResolverError::InvalidMinMargin)
    ));
    let bad = ResolvePolicy::DEFAULT.min_similarity(1.5);
    assert!(matches!(
        EntityResolver::new(&embedder, catalog(), bad),
        Err(ResolverError::InvalidMinSimilarity)
    ));
    let few = ResolverLimits {
        max_entities: 2,
        max_prototypes: 128,
    };
    assert!(matches!(
        EntityResolver::with_limits(&embedder, catalog(), ResolvePolicy::DEFAULT, few),
        Err(ResolverError::TooManyEntities)
    ));
    let few = ResolverLimits {
        max_entities: 32,
        max_prototypes: 2,
    };
    assert!(matches!(
        EntityResolver::with_limits(&embedder, catalog(), ResolvePolicy::DEFAULT, few),
        Err(ResolverError::TooManyPrototypes)
    ));
}
