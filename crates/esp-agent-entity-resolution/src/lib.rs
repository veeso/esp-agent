//! Entity resolution for `esp-agent` on bare-metal ESP32 chips.
//!
//! The crate holds the catalogs of the entities that a firmware knows, such as lamps, sensors,
//! subsystems, or manual sections, and the lookups that turn the words of a user into their
//! identifiers. It is a layer of [`esp-agent`](https://docs.rs/esp-agent), which re-exports it
//! with its `entity-resolution` feature, and it builds on
//! [`esp-agent-model`](https://docs.rs/esp-agent-model) and
//! [`esp-agent-ranking`](https://docs.rs/esp-agent-ranking) only.
//!
//! The identifier type `T` and the scope type `S` are yours: use an enum, an integer, or any
//! `Copy + Eq` type. The firmware keeps the authority over identity and capabilities, and the
//! catalog only maps phrases to the identifiers it holds.
//!
//! # Declaring entities
//!
//! An [`Entity`] has an identifier, a name, aliases, an optional description, and an optional
//! scope. An [`EntityCatalog`] holds them, plus *groups* that select several entities at
//! once and *choices* that ask which one the user means:
//!
//! ```rust,ignore
//! use esp_agent_entity_resolution::{Entity, EntityCatalog};
//!
//! #[derive(Debug, Clone, Copy, PartialEq, Eq)]
//! enum Lamp { Couch, Ceiling }
//!
//! #[derive(Debug, Clone, Copy, PartialEq, Eq)]
//! enum Room { Living }
//!
//! let mut catalog = EntityCatalog::<Lamp, Room>::new();
//! catalog.insert(
//!     Entity::new(Lamp::Couch, "floor lamp")
//!         .with_alias("standing lamp")
//!         .with_description("A floor lamp next to the couch")
//!         .with_scope(Room::Living),
//! )?;
//! catalog.insert(Entity::new(Lamp::Ceiling, "ceiling lamp").with_scope(Room::Living))?;
//! catalog.insert_group(["living room"], [Lamp::Couch, Lamp::Ceiling])?;
//! catalog.insert_choice("lamp", [Lamp::Couch, Lamp::Ceiling])?;
//! ```
//!
//! A catalog answers exact lookups through [`TargetLookup`]: a name selects one entity, a group
//! phrase selects all its members, and a choice phrase is ambiguous between its members.
//! Lookups ignore ASCII case, outer whitespace, trailing sentence punctuation, and one leading
//! "the". Aliases only answer a clarification. Every insertion is checked, and a refused one
//! leaves the catalog unchanged: duplicate IDs, empty or conflicting phrases, and unknown or
//! repeated members are a [`CatalogError`].
//!
//! [`TargetCatalog`] is the read-only counterpart that `targets!` of `esp-agent-turns`
//! compiles into flash. It answers the same exact lookups for a firmware whose devices are
//! known at build time.
//!
//! # Resolving references
//!
//! An [`EntityResolver`] owns a catalog and turns an informal reference such as "the lamp by
//! the couch" or "main light" into the identifiers of the entities it means. It tries the exact
//! name, a group phrase, a choice phrase, and the aliases first, then ranks the entities by the
//! meaning of their names, aliases, and descriptions. A [`ResolveScope`] limits the search to
//! the entities of one scope, such as a room:
//!
//! ```rust,ignore
//! use esp_agent_entity_resolution::{EntityResolver, Resolution, ResolvePolicy, ResolveScope};
//! use esp_agent_ranking::Query;
//!
//! let resolver = EntityResolver::new(&embedder, catalog, ResolvePolicy::DEFAULT)?;
//! match resolver.resolve(Query::new("main light"), ResolveScope::Within(Room::Living))? {
//!     Resolution::Resolved(ids) => act_on(&ids),
//!     Resolution::Ambiguous(ids) => ask_which(&ids),
//!     Resolution::Unknown(reason) => say_unknown(reason),
//! }
//! ```
//!
//! A reference that fits several entities is [`Resolution::Ambiguous`] instead of a guess, and
//! the scope can remove the ambiguity. An entity without a scope matches only
//! [`ResolveScope::Global`]. A group phrase selects all its members in any scope. The
//! [`ResolvePolicy`] sets the minimum similarity and the margin within which entities stay
//! ambiguous. Its defaults are starting points to measure again for each model.
//!
//! The resolver embeds the name, each alias, and the description of every entity once, so a
//! lookup embeds only the query. A text with no word that the model knows has no prototype, and
//! its entity stays reachable by its exact name and aliases. [`ResolverLimits`] bound the
//! entities and the prototypes.
#![no_std]
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

extern crate alloc;

mod catalog;
mod entity;
mod lookup;
mod policy;
mod resolver;

#[doc(inline)]
pub use catalog::TargetCatalog;
#[doc(inline)]
pub use entity::{CatalogError, Entity, EntityCatalog};
#[doc(inline)]
pub use lookup::{TargetLookup, TargetMatch};
#[doc(inline)]
pub use policy::{Resolution, ResolvePolicy, ResolveScope, UnresolvedReason};
#[doc(inline)]
pub use resolver::{EntityResolver, ResolveError, ResolverError, ResolverLimits};

/// Items that the expansion of `targets!` and the turn crates use. They are not public API.
#[doc(hidden)]
pub mod _private {
    pub use crate::catalog::{RawCatalog, RawDevice, RawSelector};
    pub use crate::lookup::trim_target_suffix;

    /// Builds a [`TargetCatalog`](crate::TargetCatalog) from the declarations `targets!`
    /// compiled.
    #[must_use]
    pub const fn catalog<T>(raw: RawCatalog<T>) -> crate::TargetCatalog<T>
    where
        T: Copy + Eq,
    {
        crate::TargetCatalog::from_raw(raw)
    }
}
