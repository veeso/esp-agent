//! A catalog shared by the resolution and cache tests.

use esp_agent_entity_resolution::{
    Entity, EntityCatalog, EntityResolver, Resolution, ResolvePolicy, ResolveScope,
};
use esp_agent_model::{Embedder, Model, model};
use esp_agent_ranking::Query;

pub(crate) static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lamp {
    Couch,
    Ceiling,
    Kitchen,
    Porch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Room {
    Living,
    Kitchen,
}

use Lamp::{Ceiling, Couch, Kitchen};

pub(crate) fn catalog() -> EntityCatalog<Lamp, Room> {
    let mut catalog = EntityCatalog::new();
    catalog
        .insert(
            Entity::new(Couch, "floor lamp")
                .with_alias("standing lamp")
                .with_description("hello")
                .with_scope(Room::Living),
        )
        .unwrap();
    catalog
        .insert(
            Entity::new(Ceiling, "ceiling lamp")
                .with_alias("main light")
                .with_description("world")
                .with_scope(Room::Living),
        )
        .unwrap();
    catalog
        .insert(
            Entity::new(Kitchen, "kitchen lamp")
                .with_alias("main light")
                .with_description("hello")
                .with_scope(Room::Kitchen),
        )
        .unwrap();
    catalog
        .insert_group(["all lamps"], [Kitchen, Ceiling, Couch])
        .unwrap();
    catalog.insert_choice("lamp", [Ceiling, Couch]).unwrap();
    catalog
}

pub(crate) fn resolver() -> EntityResolver<Lamp, Room> {
    EntityResolver::new(&Embedder::new(TINY_2D), catalog(), ResolvePolicy::DEFAULT).unwrap()
}

pub(crate) fn resolve(
    resolver: &EntityResolver<Lamp, Room>,
    text: &str,
    scope: ResolveScope<Room>,
) -> Resolution<Lamp> {
    resolver.resolve(Query::new(text), scope).unwrap()
}
