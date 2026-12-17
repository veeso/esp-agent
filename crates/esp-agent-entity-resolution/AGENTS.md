# AGENTS.md: esp-agent-entity-resolution

Guidance for coding agents working in `crates/esp-agent-entity-resolution`.

## Scope

The entity layer: the catalogs of the entities that firmware knows, and the resolution of
informal references to their identifiers.

- `src/lookup.rs`: `TargetMatch`, the `TargetLookup` trait, and the phrase normalization that
  every lookup shares.
- `src/catalog.rs`: `TargetCatalog<T>`, the read-only catalog that `targets!` compiles into
  flash, and the `Raw*` types of its expansion.
- `src/entity.rs`: `Entity<T, S>`, `EntityCatalog<T, S>`, and `CatalogError<T>`.
- `src/policy.rs`: `ResolvePolicy`, `ResolveScope`, `Resolution`, and `UnresolvedReason`.
- `src/resolver.rs`: `EntityResolver`, which owns an `EntityCatalog`, caches the embedded
  prototypes of every entity, ranks entities for a `Query` by their best prototype, and
  implements `TargetLookup`, with `ResolverLimits`, `ResolverError`, and `ResolveError`.
- `src/lib.rs`: the crate guide, the exports, and `_private`, which the expansion of
  `targets!` and the turn crates use.

## Not here

- Tokenizing, model loading, and embedding: `esp-agent-model`.
- Vector and BM25 indexes, rankings, and fusion: `esp-agent-ranking`.
- Stored-text search: `esp-agent-retrieval`.
- Classification of text by labels: `esp-agent-classifier`.
- Conversation turns, vocabularies, command parsing, and the `targets!` macro:
  `esp-agent-turns`.
- Re-exports, the `Agent` factory, and the crate-level guide of the whole stack: `esp-agent`.

## Dependencies

- Allowed: `esp-agent-model` and `esp-agent-ranking`.
- Never: `esp-agent-retrieval`, `esp-agent-classifier`, `esp-agent-turns`, `esp-agent`,
  `esp-hal`, or any chip crate.

## `no_std`

`#![no_std]` with `alloc`. The crate must build for the host and for every
supported chip.

## API rules

- Every public item has canonical rustdoc.
- The identifier type `T` and the scope type `S` belong to the firmware. Require only
  `T: Copy + Eq` and `S: Copy + Eq`, and never assume an integer ID.
- The firmware keeps the authority over identity and capabilities: a lookup returns the IDs
  that the catalog holds, never a new one.
- Refused changes leave the catalog unchanged. The resolver changes its catalog only through
  its own methods, which validate, check the limits, and embed before they change anything, so
  the cached prototypes never go stale.
- `resolve` refuses any ranking but the semantic one before it reads the query. The order of
  lookups is name, group, choice, alias, then meaning. Groups and choices keep their declared
  member order; other lists are in catalog order. The filter of the query never applies to the
  members of a group, and the hint never decides.
- A text with no word that the model knows has no prototype and must never panic. The entity
  stays reachable by its exact name and aliases.
- Keep `normalize` in step with `normalize` in `esp-agent-turns-macros`, which applies it at
  build time.
- Keep `_private` `#[doc(hidden)]` and in step with the paths that `esp-agent-turns-macros`
  emits.

## Tests

- Integration tests live in `tests/` and embed the fixtures of
  `esp-agent-model` by relative path.

## Checks

```sh
just test
just clippy "-- -D warnings"
just doc
```

Everything else: see the root `AGENTS.md`.
