# esp-agent-entity-resolution

Entity resolution for bare-metal ESP32 chips. `esp-agent-entity-resolution`
holds the catalogs of the entities that a firmware knows, such as lamps,
sensors, subsystems, or manual sections. Each entity has an identifier that the
firmware chooses, a name, aliases, an optional description, and an optional
scope. The catalogs answer exact lookups and the groups and choices that
conversations rely on.

It is a layer of [`esp-agent`](https://crates.io/crates/esp-agent), which
re-exports everything here with its `entity-resolution` feature, and it builds
on `esp-agent-model` and `esp-agent-ranking`. Depend on it directly when
firmware needs catalogs but no conversation. Read the
[documentation website](https://esp-agent.veeso.dev) for guides.

## Usage

Add the following dependencies to the firmware manifest. No library feature
flags are required.

```toml
[dependencies]
esp-agent-entity-resolution = "0.10"
esp-agent-model = "0.10"
esp-agent-ranking = "0.10"
```

The identifier type and the scope type are yours, for example enums:

```rust
use esp_agent_entity_resolution::{Entity, EntityCatalog, TargetMatch};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lamp {
    Couch,
    Ceiling,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Room {
    Living,
}

let mut catalog = EntityCatalog::<Lamp, Room>::new();
catalog.insert(
    Entity::new(Lamp::Couch, "floor lamp")
        .with_alias("standing lamp")
        .with_description("A floor lamp next to the couch")
        .with_scope(Room::Living),
)?;
catalog.insert(Entity::new(Lamp::Ceiling, "ceiling lamp").with_scope(Room::Living))?;
catalog.insert_group(["living room"], [Lamp::Couch, Lamp::Ceiling])?;

assert_eq!(
    catalog.resolve_targets("the floor lamp"),
    TargetMatch::Resolved(vec![Lamp::Couch])
);
```

A group phrase selects all its members, and a choice phrase asks which one
the user means. Aliases and descriptions identify an entity by a different
phrase. `EntityResolver` owns a catalog, caches the meaning of every entity, resolves a
reference within a scope, and reports ambiguity instead of guessing. It refreshes its cache
whenever the catalog changes through it.

## License

Licensed under the [Apache License 2.0](LICENSE).
