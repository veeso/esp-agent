//! Holds the catalogs of the entities a firmware knows and resolves informal references to their
//! identifiers. Re-exports [`esp-agent-entity-resolution`](esp_agent_entity_resolution).
//!
//! This module needs the `entity-resolution` feature, which `turns` enables.
//!
//! # Resolving entities
//!
//! An [`Entity`] is something the firmware knows by an identifier of its
//! own type `T`, such as an enum: a lamp, a subsystem, a manual section, or an error code. It has
//! a name, aliases, an optional description, and an optional scope `S`, such as a room. An
//! [`EntityCatalog`] holds them, with groups that select several
//! entities at once and choices that ask which one the user means.
//! [`EntityResolver::new`] takes a reference to an [`Embedder`](crate::model::Embedder), the
//! catalog, and a [`ResolvePolicy`], and creates an [`EntityResolver`] that owns the catalog and
//! turns an informal reference into identifiers the firmware already trusts:
//!
//! ```rust,ignore
//! use esp_agent::entity_resolution::{
//!     Entity, EntityCatalog, EntityResolver, Resolution, ResolvePolicy, ResolveScope,
//! };
//! use esp_agent::ranking::Query;
//! use esp_agent::{Embedder, Model, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//! static EMBEDDER: Embedder = Embedder::new(USEM);
//!
//! #[derive(Debug, Clone, Copy, PartialEq, Eq)]
//! enum Lamp { Couch, Ceiling, Kitchen }
//!
//! #[derive(Debug, Clone, Copy, PartialEq, Eq)]
//! enum Room { Living, Kitchen }
//!
//! let mut catalog = EntityCatalog::new();
//! catalog.insert(
//!     Entity::new(Lamp::Couch, "floor lamp")
//!         .with_alias("standing lamp")
//!         .with_description("A floor lamp next to the couch")
//!         .with_scope(Room::Living),
//! )?;
//! catalog.insert(
//!     Entity::new(Lamp::Ceiling, "ceiling lamp")
//!         .with_alias("main light")
//!         .with_scope(Room::Living),
//! )?;
//! catalog.insert(
//!     Entity::new(Lamp::Kitchen, "kitchen lamp")
//!         .with_alias("main light")
//!         .with_scope(Room::Kitchen),
//! )?;
//!
//! let mut resolver = EntityResolver::new(&EMBEDDER, catalog, ResolvePolicy::DEFAULT)?;
//! let living = ResolveScope::Within(Room::Living);
//! assert_eq!(
//!     resolver.resolve(Query::new("the standing lamp"), living)?,
//!     Resolution::Resolved(vec![Lamp::Couch])
//! );
//! ```
//!
//! [`EntityResolver::with_limits`] sets your own limits.
//!
//! A reference resolves in this order: the exact name, a group phrase, a choice phrase, an alias,
//! then the meaning of the names, aliases, and descriptions. A [`ResolveScope`]
//! keeps only the entities of one scope, and an entity without a scope matches only
//! `ResolveScope::Global`. A group phrase selects all its members in any scope. A reference that
//! fits several entities is `Resolution::Ambiguous` instead of a guess, and the scope can remove the
//! ambiguity:
//!
//! ```rust,ignore
//! // "main light" names the ceiling lamp and the kitchen lamp, so the user must choose.
//! assert_eq!(
//!     resolver.resolve(Query::new("main light"), ResolveScope::Global)?,
//!     Resolution::Ambiguous(vec![Lamp::Ceiling, Lamp::Kitchen])
//! );
//! // In the kitchen, it names one lamp.
//! assert_eq!(
//!     resolver.resolve(Query::new("main light"), ResolveScope::Within(Room::Kitchen))?,
//!     Resolution::Resolved(vec![Lamp::Kitchen])
//! );
//! ```
//!
//! The resolver embeds the name, each alias, and the description of every entity once. Change the
//! catalog through the resolver, with `insert`, `update`, `remove`, and `clear`, and it re-embeds
//! only the entities that changed, so it never returns an identifier it no longer holds:
//!
//! ```rust,ignore
//! resolver.remove(Lamp::Couch);
//! resolver.update(
//!     Entity::new(Lamp::Kitchen, "kitchen lamp")
//!         .with_alias("main light")
//!         .with_alias("pantry light")
//!         .with_scope(Room::Kitchen),
//! )?;
//! ```
//!
//! A [`ResolvePolicy`] sets the minimum similarity and the margin
//! within which entities stay ambiguous, and [`ResolverLimits`]
//! bound the entities and the cached prototypes. The defaults are starting points to measure again
//! for each model. The resolver is a `TargetLookup`, so `TurnCommands::handler` accepts it and
//! descriptions resolve by meaning inside a conversation. Set the scope that conversation lookups use
//! with `set_scope`. Pending choices and remembered targets must still be in scope when used;
//! an explicit group still selects all its members. The firmware keeps the authority over identity
//! and capabilities: it validates and authorizes every action on the identifiers that come back.
//!
//!
//! [`TargetCatalog`] is the read-only catalog that `targets!` builds at compile time. It answers
//! the same exact lookups through [`TargetLookup`].

#[doc(inline)]
pub use esp_agent_entity_resolution::{
    CatalogError, Entity, EntityCatalog, EntityResolver, Resolution, ResolveError, ResolvePolicy,
    ResolveScope, ResolverError, ResolverLimits, TargetCatalog, TargetLookup, TargetMatch,
    UnresolvedReason,
};
