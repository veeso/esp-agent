//! Checks that the cached prototypes follow every change of the catalog.

#[path = "../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;
#[path = "support/fixture.rs"]
mod fixture;

use ResolveScope::{Global, Within};
use allocation_counter::{allocations_during, largest_allocation_during};
use esp_agent_entity_resolution::{
    CatalogError, Entity, EntityCatalog, EntityResolver, Resolution, ResolvePolicy, ResolveScope,
    ResolverError, ResolverLimits, UnresolvedReason,
};
use esp_agent_model::Embedder;
use fixture::Lamp::{Ceiling, Couch, Kitchen, Porch};
use fixture::{Lamp, Room, TINY_2D, catalog, resolve, resolver};

#[test]
fn successful_mutations_do_not_reembed_unchanged_entities() {
    // The tokenizer keeps a whole word in its scratch buffer. This long word makes
    // re-embedding the retained entry visible without counting normal cache growth.
    let long_word = "z".repeat(4096);
    let retained = Entity::new(Couch, "floor lamp").with_description(format!("{long_word} hello"));
    let mut resolver = EntityResolver::<Lamp, Room>::new(
        &Embedder::new(TINY_2D),
        EntityCatalog::new(),
        ResolvePolicy::DEFAULT,
    )
    .unwrap();
    let reembedding = largest_allocation_during(|| resolver.insert(retained).unwrap());
    assert!(reembedding >= long_word.len());
    assert_eq!(
        resolve(&resolver, "hello", Global),
        Resolution::Resolved(vec![Couch])
    );

    let porch = Entity::new(Porch, "porch lamp").with_description("fox");
    let replacement = Entity::new(Porch, "porch lamp").with_description("world");
    let insert = largest_allocation_during(|| resolver.insert(porch).unwrap());
    let update = largest_allocation_during(|| {
        assert_eq!(resolver.update(replacement).unwrap().id, Porch);
    });
    let remove = largest_allocation_during(|| {
        assert_eq!(resolver.remove(Porch).unwrap().id, Porch);
    });
    assert!(
        [insert, update, remove]
            .into_iter()
            .all(|bytes| bytes < long_word.len()),
        "mutation re-embedded a retained entry: insert {insert}, update {update}, remove {remove} bytes"
    );
}

#[test]
fn a_unique_exact_alias_allocates_only_its_result() {
    let resolver = resolver();
    let expected = Resolution::Resolved(vec![Couch]);
    let allocations = allocations_during(|| {
        assert_eq!(resolve(&resolver, "standing lamp", Global), expected);
    });
    assert_eq!(allocations, 1);
}

#[test]
fn removed_entities_are_never_returned() {
    let mut resolver = resolver();
    assert_eq!(resolver.remove(Couch).map(|entity| entity.id), Some(Couch));
    assert_eq!(
        resolve(&resolver, "hello", Global),
        Resolution::Resolved(vec![Kitchen])
    );
    assert_eq!(
        resolve(&resolver, "standing lamp", Global),
        Resolution::Unknown(UnresolvedReason::NoKnownTokens)
    );
    assert_eq!(
        resolve(&resolver, "all lamps", Global),
        Resolution::Resolved(vec![Kitchen, Ceiling])
    );
    assert_eq!(
        resolve(&resolver, "world", Global),
        Resolution::Resolved(vec![Ceiling])
    );
    assert!(resolver.remove(Couch).is_none());
}

#[test]
fn updated_entities_match_only_their_new_texts() {
    let mut resolver = resolver();
    let old = resolver
        .update(
            Entity::new(Couch, "floor lamp")
                .with_description("world")
                .with_scope(Room::Living),
        )
        .unwrap();
    assert_eq!(old.aliases, ["standing lamp"]);
    assert_eq!(
        resolve(&resolver, "hello", Global),
        Resolution::Resolved(vec![Kitchen])
    );
    assert_eq!(
        resolve(&resolver, "world", Within(Room::Living)),
        Resolution::Ambiguous(vec![Couch, Ceiling])
    );
    assert_eq!(
        resolve(&resolver, "standing lamp", Within(Room::Living)),
        Resolution::Unknown(UnresolvedReason::NoKnownTokens)
    );
    // A new scope moves the entity with its cached meaning.
    resolver
        .update(
            Entity::new(Couch, "floor lamp")
                .with_description("world")
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    assert_eq!(
        resolve(&resolver, "world", Within(Room::Kitchen)),
        Resolution::Resolved(vec![Couch])
    );
}

#[test]
fn a_changed_alias_replaces_its_semantic_prototype() {
    let mut catalog = EntityCatalog::new();
    catalog
        .insert(Entity::new(Couch, "floor lamp").with_alias("hello"))
        .unwrap();
    let policy = ResolvePolicy::DEFAULT.min_similarity(0.9);
    let mut resolver = EntityResolver::new(&Embedder::new(TINY_2D), catalog, policy).unwrap();
    // Neither query is an exact alias, and only the aliases have known tokens.
    assert_eq!(
        resolve(&resolver, "hello hello", Global),
        Resolution::Resolved(vec![Couch])
    );
    resolver
        .update(Entity::new(Couch, "floor lamp").with_alias("world"))
        .unwrap();
    assert_eq!(
        resolve(&resolver, "hello hello", Global),
        Resolution::Unknown(UnresolvedReason::BelowMinSimilarity)
    );
    assert_eq!(
        resolve(&resolver, "world world", Global),
        Resolution::Resolved(vec![Couch])
    );
}

#[test]
fn a_changed_canonical_name_replaces_its_semantic_prototype() {
    let mut catalog = EntityCatalog::new();
    catalog
        .insert(Entity::new(Couch, "hello").with_scope(Room::Living))
        .unwrap();
    let policy = ResolvePolicy::DEFAULT.min_similarity(0.9);
    let mut resolver = EntityResolver::new(&Embedder::new(TINY_2D), catalog, policy).unwrap();
    let living = Within(Room::Living);
    // Neither query is exact, and the entity has no aliases or description.
    assert_eq!(
        resolve(&resolver, "hello hello", living),
        Resolution::Resolved(vec![Couch])
    );
    resolver
        .update(Entity::new(Couch, "world").with_scope(Room::Living))
        .unwrap();
    assert_eq!(
        resolve(&resolver, "hello hello", living),
        Resolution::Unknown(UnresolvedReason::BelowMinSimilarity)
    );
    assert_eq!(
        resolve(&resolver, "world world", living),
        Resolution::Resolved(vec![Couch])
    );
}

#[test]
fn inserted_entities_and_groups_resolve_at_once() {
    let mut resolver = resolver();
    resolver
        .insert(
            Entity::new(Porch, "porch lamp")
                .with_description("fox")
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    assert_eq!(
        resolve(&resolver, "fox", Within(Room::Kitchen)),
        Resolution::Resolved(vec![Porch])
    );
    resolver
        .insert_group(["kitchen lights"], [Kitchen, Porch])
        .unwrap();
    assert_eq!(
        resolve(&resolver, "kitchen lights", Global),
        Resolution::Resolved(vec![Kitchen, Porch])
    );
    resolver.clear();
    assert_eq!(
        resolve(&resolver, "hello", Global),
        Resolution::Unknown(UnresolvedReason::NoCandidates)
    );
    assert!(resolver.catalog().is_empty());

    resolver
        .set_policy(ResolvePolicy::DEFAULT.min_similarity(0.9))
        .unwrap();
    resolver
        .insert(Entity::new(Ceiling, "new lamp").with_description("world world"))
        .unwrap();
    assert_eq!(
        resolve(&resolver, "world world", Global),
        Resolution::Resolved(vec![Ceiling])
    );
    for old_reference in ["hello", "fox"] {
        assert_eq!(
            resolve(&resolver, old_reference, Global),
            Resolution::Unknown(UnresolvedReason::BelowMinSimilarity),
            "{old_reference}"
        );
    }
}

#[test]
fn refused_insert_leaves_the_resolver_unchanged() {
    let embedder = Embedder::new(TINY_2D);
    let limits = ResolverLimits {
        max_entities: 3,
        max_prototypes: 3,
    };
    let mut resolver =
        EntityResolver::with_limits(&embedder, catalog(), ResolvePolicy::DEFAULT, limits).unwrap();
    let porch = || Entity::new(Porch, "porch lamp").with_description("fox");
    assert!(matches!(
        resolver.insert(porch()),
        Err(ResolverError::TooManyEntities)
    ));
    assert!(matches!(
        resolver.insert(Entity::new(Couch, "other")),
        Err(ResolverError::Catalog(CatalogError::DuplicateId(Couch)))
    ));
    assert_eq!(resolver.catalog().len(), 3);
    assert_eq!(
        resolve(&resolver, "hello", Global),
        Resolution::Ambiguous(vec![Couch, Kitchen])
    );
    resolver.remove(Ceiling);
    assert!(matches!(
        resolver.insert(porch().with_alias("hello")),
        Err(ResolverError::TooManyPrototypes)
    ));
    assert!(resolver.catalog().get(Porch).is_none());
    assert_eq!(
        resolve(&resolver, "fox", Global),
        Resolution::Ambiguous(vec![Couch, Kitchen])
    );
}

#[test]
fn refused_update_keeps_the_old_entry() {
    let mut resolver = resolver();
    assert!(matches!(
        resolver.update(Entity::new(Couch, "kitchen lamp").with_description("world")),
        Err(ResolverError::Catalog(CatalogError::ConflictingSelector(_)))
    ));
    assert!(matches!(
        resolver.update(Entity::new(Porch, "porch lamp")),
        Err(ResolverError::Catalog(CatalogError::UnknownId(Porch)))
    ));
    assert_eq!(
        resolve(&resolver, "hello", Within(Room::Living)),
        Resolution::Resolved(vec![Couch])
    );
    assert_eq!(
        resolve(&resolver, "standing lamp", Within(Room::Living)),
        Resolution::Resolved(vec![Couch])
    );
}

#[test]
fn prototype_rejections_do_not_allocate_or_embed_the_remaining_rows() {
    let embedder = Embedder::new(TINY_2D);
    let limits = ResolverLimits {
        max_entities: 2,
        max_prototypes: 1,
    };
    let oversized = |id, count| {
        Entity::new(id, "porch lamp").with_aliases(core::iter::repeat_n("world", count))
    };
    let options = [2, 2048].map(|count| {
        let mut catalog = EntityCatalog::<Lamp, Room>::new();
        catalog.insert(oversized(Porch, count)).unwrap();
        let construction = allocations_during(|| {
            assert!(matches!(
                EntityResolver::with_limits(&embedder, catalog, ResolvePolicy::DEFAULT, limits),
                Err(ResolverError::TooManyPrototypes)
            ));
        });

        let mut catalog = EntityCatalog::new();
        catalog
            .insert(Entity::new(Couch, "floor lamp").with_description("hello"))
            .unwrap();
        let mut resolver =
            EntityResolver::with_limits(&embedder, catalog, ResolvePolicy::DEFAULT, limits)
                .unwrap();
        let insert = oversized(Porch, count);
        let insertion = largest_allocation_during(|| {
            assert!(matches!(
                resolver.insert(insert),
                Err(ResolverError::TooManyPrototypes)
            ));
        });
        let update = oversized(Couch, count);
        let replacement = largest_allocation_during(|| {
            assert!(matches!(
                resolver.update(update),
                Err(ResolverError::TooManyPrototypes)
            ));
        });
        assert_eq!(resolver.catalog().len(), 1);
        assert_eq!(
            resolve(&resolver, "hello", Global),
            Resolution::Resolved(vec![Couch])
        );
        assert_eq!(
            resolve(&resolver, "world", Global),
            Resolution::Unknown(UnresolvedReason::BelowMinSimilarity)
        );
        (construction, insertion, replacement)
    });
    assert_eq!(
        options[0], options[1],
        "prototype work must stop once the budget is exceeded"
    );
}

#[test]
fn a_stricter_policy_applies_to_the_next_lookup() {
    let mut resolver = resolver();
    resolver
        .set_policy(ResolvePolicy::DEFAULT.min_similarity(0.9))
        .unwrap();
    assert_eq!(
        resolve(&resolver, "fox", Within(Room::Living)),
        Resolution::Unknown(UnresolvedReason::BelowMinSimilarity)
    );
    assert!(matches!(
        resolver.set_policy(ResolvePolicy::DEFAULT.min_margin(-0.1)),
        Err(ResolverError::InvalidMinMargin)
    ));
    assert_eq!(
        resolver.policy(),
        ResolvePolicy::DEFAULT.min_similarity(0.9)
    );
}
