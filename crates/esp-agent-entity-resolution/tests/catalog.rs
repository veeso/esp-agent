//! Checks the entity catalog without a model.

use esp_agent_entity_resolution::{CatalogError, Entity, EntityCatalog, TargetMatch};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lamp {
    Couch,
    Ceiling,
    Kitchen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Room {
    Living,
    Kitchen,
}

fn lamps() -> EntityCatalog<Lamp, Room> {
    let mut catalog = EntityCatalog::new();
    catalog
        .insert(
            Entity::new(Lamp::Couch, "floor lamp")
                .with_alias("standing lamp")
                .with_description("A floor lamp next to the couch")
                .with_scope(Room::Living),
        )
        .unwrap();
    catalog
        .insert(
            Entity::new(Lamp::Ceiling, "ceiling lamp")
                .with_alias("main light")
                .with_scope(Room::Living),
        )
        .unwrap();
    catalog
        .insert(
            Entity::new(Lamp::Kitchen, "kitchen lamp")
                .with_alias("main light")
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    catalog
}

#[test]
fn entity_builders_fill_every_field() {
    let entity = Entity::new(Lamp::Couch, "floor lamp")
        .with_alias("standing lamp")
        .with_alias("reading light")
        .with_description("next to the couch")
        .with_scope(Room::Living);
    assert_eq!(entity.id, Lamp::Couch);
    assert_eq!(entity.name, "floor lamp");
    assert_eq!(entity.aliases, ["standing lamp", "reading light"]);
    assert_eq!(entity.description.as_deref(), Some("next to the couch"));
    assert_eq!(entity.scope, Some(Room::Living));
    assert_eq!(entity.with_aliases(["only"]).aliases, ["only"]);
}

#[test]
fn aliases_only_answer_a_clarification_in_the_catalog() {
    let catalog = lamps();
    assert_eq!(
        catalog.resolve_targets("the floor lamp"),
        TargetMatch::Resolved(vec![Lamp::Couch])
    );
    assert_eq!(
        catalog.resolve_targets("standing lamp"),
        TargetMatch::Missing
    );
    assert!(catalog.matches_target(Lamp::Couch, "standing lamp"));
    assert!(catalog.matches_target(Lamp::Ceiling, "main light"));
    assert!(catalog.matches_target(Lamp::Kitchen, "main light"));
}

#[test]
fn replace_keeps_memberships_and_refuses_conflicts() {
    let mut catalog = lamps();
    catalog
        .insert_group(["living room"], [Lamp::Couch, Lamp::Ceiling])
        .unwrap();
    let old = catalog
        .replace(Entity::new(Lamp::Couch, "couch lamp").with_scope(Room::Living))
        .unwrap();
    assert_eq!(old.name, "floor lamp");
    assert_eq!(catalog.resolve_targets("floor lamp"), TargetMatch::Missing);
    assert_eq!(
        catalog.resolve_targets("couch lamp"),
        TargetMatch::Resolved(vec![Lamp::Couch])
    );
    assert_eq!(
        catalog.resolve_targets("living room"),
        TargetMatch::Resolved(vec![Lamp::Couch, Lamp::Ceiling])
    );
    // Its own old name is no conflict, another entity's name is.
    catalog
        .replace(Entity::new(Lamp::Couch, "couch lamp").with_alias("sofa"))
        .unwrap();
    assert_eq!(
        catalog.replace(Entity::new(Lamp::Couch, "kitchen lamp")),
        Err(CatalogError::ConflictingSelector("kitchen lamp".into()))
    );
    assert_eq!(catalog.name(Lamp::Couch), Some("couch lamp"));
    let mut empty = EntityCatalog::<Lamp, Room>::new();
    assert_eq!(
        empty.replace(Entity::new(Lamp::Couch, "x")),
        Err(CatalogError::UnknownId(Lamp::Couch))
    );
}

#[test]
fn catalog_errors_name_generic_ids() {
    let mut catalog = lamps();
    let error = catalog
        .insert(Entity::new(Lamp::Couch, "other"))
        .unwrap_err();
    assert_eq!(error, CatalogError::DuplicateId(Lamp::Couch));
    assert_eq!(error.to_string(), "the ID Couch is already in the catalog");
    let mut empty = EntityCatalog::<Lamp, Room>::new();
    assert_eq!(
        empty.insert(Entity::new(Lamp::Couch, "x").with_alias(" ?! ")),
        Err(CatalogError::EmptyAlias)
    );
    assert!(empty.is_empty());
}

/// Two lamps with a shared alias, a choice, and a group, as a discovery scan builds them.
fn lights() -> EntityCatalog<u32, ()> {
    let mut catalog = EntityCatalog::new();
    catalog
        .insert(Entity::new(1, "desk lamp").with_aliases(["near", "desk one"]))
        .unwrap();
    catalog
        .insert(Entity::new(2, "floor lamp").with_aliases(["near"]))
        .unwrap();
    catalog.insert_choice(String::from("lamp"), [1, 2]).unwrap();
    catalog
        .insert_group(["room", "room lights"], [1, 2])
        .unwrap();
    catalog
}

#[test]
fn catalog_rejects_conflicts_and_keeps_its_entries() {
    use CatalogError::{
        ConflictingSelector, DuplicateId, DuplicateMember, EmptyAlias, EmptySelector, NoMembers,
        NoPhrases, UnknownMember,
    };
    let mut lights = lights();
    let probes = [
        "",
        "desk lamp",
        "floor lamp",
        "lamp",
        "room",
        "room lights",
        "garage",
        "hall",
        "hall lights",
        "porch",
    ];
    let snapshot = |lights: &EntityCatalog<u32, ()>| {
        (
            probes.map(|probe| lights.resolve_targets(probe)),
            [1, 2, 9].map(|id| lights.name(id).map(String::from)),
            lights.matches_target(1, "desk one"),
        )
    };
    let before = snapshot(&lights);
    let conflict =
        |phrase: &str| -> Result<(), CatalogError<u32>> { Err(ConflictingSelector(phrase.into())) };
    type Insert = fn(&mut EntityCatalog<u32, ()>) -> Result<(), CatalogError<u32>>;
    let cases: [(Insert, _); _] = [
        (
            |lights| lights.insert(Entity::new(1, "garage")),
            Err(DuplicateId(1)),
        ),
        (
            |lights| lights.insert(Entity::new(9, "The Desk Lamp.")),
            conflict("desk lamp"),
        ),
        (
            |lights| lights.insert(Entity::new(9, "Desk Lamp ! ?")),
            conflict("desk lamp"),
        ),
        (
            |lights| lights.insert(Entity::new(9, "ROOM lights")),
            conflict("room lights"),
        ),
        (
            |lights| lights.insert(Entity::new(9, "The Lamp")),
            conflict("lamp"),
        ),
        (
            |lights| lights.insert(Entity::new(9, " ?! ")),
            Err(EmptySelector),
        ),
        (
            |lights| lights.insert(Entity::new(9, "garage").with_aliases(["!"])),
            Err(EmptyAlias),
        ),
        (
            |lights| lights.insert_choice("THE LAMP", [1]),
            conflict("lamp"),
        ),
        (
            |lights| lights.insert_choice("The Room Lights!", [1]),
            conflict("room lights"),
        ),
        (
            |lights| lights.insert_choice("THE FLOOR LAMP", [1]),
            conflict("floor lamp"),
        ),
        (|lights| lights.insert_choice("", [1]), Err(EmptySelector)),
        (|lights| lights.insert_choice("porch", []), Err(NoMembers)),
        (
            |lights| lights.insert_choice("porch", [2, 2]),
            Err(DuplicateMember(2)),
        ),
        (
            |lights| lights.insert_choice("porch", [1, 9]),
            Err(UnknownMember(9)),
        ),
        (
            |lights| lights.insert_group(["hall", "the HALL"], [1]),
            conflict("hall"),
        ),
        (
            |lights| lights.insert_group(["hall", "floor lamp"], [1]),
            conflict("floor lamp"),
        ),
        (
            |lights| lights.insert_group(["hall", "lamp"], [1]),
            conflict("lamp"),
        ),
        (
            |lights| lights.insert_group(["hall", "The Room Lights!"], [2]),
            conflict("room lights"),
        ),
        (
            |lights| lights.insert_group(["hall", "hall lights"], [1, 9]),
            Err(UnknownMember(9)),
        ),
        (|lights| lights.insert_group([""], [1]), Err(EmptySelector)),
        (
            |lights| lights.insert_group(Vec::<&str>::new(), [1]),
            Err(NoPhrases),
        ),
        (|lights| lights.insert_group(["hall"], []), Err(NoMembers)),
        (
            |lights| lights.insert_group(["hall"], [2, 2]),
            Err(DuplicateMember(2)),
        ),
    ];
    for (index, (insert, expected)) in cases.into_iter().enumerate() {
        assert_eq!(insert(&mut lights), expected, "case {index}");
        assert_eq!(snapshot(&lights), before, "case {index}");
    }
    assert!(lights.remove(2).is_some());
    assert_eq!(lights.resolve_targets("floor lamp"), TargetMatch::Missing);
}

#[test]
fn catalog_stops_at_a_conflicting_group_phrase() {
    let mut lights = lights();
    let phrases = ["hall", "the FLOOR LAMP"]
        .into_iter()
        .chain(core::iter::once_with(|| {
            panic!("polled past conflicting phrase")
        }));
    let members = core::iter::once_with(|| panic!("polled members after rejecting a phrase"));
    assert_eq!(
        lights.insert_group(phrases, members),
        Err(CatalogError::ConflictingSelector("floor lamp".into()))
    );
    assert_eq!(lights.resolve_targets("hall"), TargetMatch::Missing);
    assert_eq!(
        lights.resolve_targets("floor lamp"),
        TargetMatch::Resolved(vec![2])
    );
}

#[test]
fn catalog_stops_at_an_unknown_member() {
    let mut lights = lights();
    let members = || {
        [1, 9].into_iter().chain(core::iter::once_with(|| {
            panic!("polled past unknown member")
        }))
    };
    assert_eq!(
        lights.insert_choice("porch", members()),
        Err(CatalogError::UnknownMember(9))
    );
    assert_eq!(
        lights.insert_group(["hall"], members()),
        Err(CatalogError::UnknownMember(9))
    );
    assert_eq!(lights.resolve_targets("porch"), TargetMatch::Missing);
    assert_eq!(lights.resolve_targets("hall"), TargetMatch::Missing);
    assert_eq!(
        lights.resolve_targets("lamp"),
        TargetMatch::Ambiguous(vec![1, 2])
    );
    assert_eq!(
        lights.resolve_targets("room"),
        TargetMatch::Resolved(vec![1, 2])
    );
}

#[test]
fn repeated_group_phrase_diagnostic_does_not_claim_it_is_already_cataloged() {
    let mut lights = lights();
    let error = lights.insert_group(["hall", "the HALL"], [1]).unwrap_err();
    assert!(!lights.contains_selector("hall"));
    let diagnostic = error.to_string();
    assert!(diagnostic.contains("repeated"), "{diagnostic}");
}
