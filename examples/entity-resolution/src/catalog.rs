//! The lamp catalog and room syntax shared by the serial demo and its host tests.

use esp_agent::entity_resolution::ResolveScope;
// ANCHOR: scoped_catalog
use esp_agent::entity_resolution::{Entity, EntityCatalog};

/// The identifiers assigned to the lamps by firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lamp {
    Couch,
    Ceiling,
    Kitchen,
}

/// The rooms that scope a reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Room {
    Living,
    Kitchen,
}

/// Registers the lamps, their names and aliases, and their rooms.
pub(crate) fn home() -> EntityCatalog<Lamp, Room> {
    let mut catalog = EntityCatalog::new();
    catalog
        .insert(
            Entity::new(Lamp::Couch, "floor lamp")
                .with_alias("standing lamp")
                .with_alias("reading light")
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
// ANCHOR_END: scoped_catalog

/// The room labels used for display and query prefixes.
pub(crate) const ROOMS: [(Room, &str); 2] =
    [(Room::Living, "living room"), (Room::Kitchen, "kitchen")];

/// Splits an optional room prefix from a reference. Unprefixed queries search all rooms.
pub(crate) fn scoped_reference(line: &str) -> (&str, ResolveScope<Room>) {
    let line = line.trim();
    if let Some((prefix, reference)) = line.split_once(':') {
        for (room, label) in ROOMS {
            if prefix.trim().eq_ignore_ascii_case(label) {
                return (reference.trim(), ResolveScope::Within(room));
            }
        }
    }
    (line, ResolveScope::Global)
}
