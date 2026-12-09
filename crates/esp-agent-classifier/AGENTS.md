# AGENTS.md: esp-agent-classifier

Guidance for coding agents working in `crates/esp-agent-classifier`.

## Scope

The classification layer: ranking firmware-defined labels by meaning.

- `src/classifier.rs`: `SemanticClassifier`, `ClassifiedResult`,
  `ClassifierLimits`, and `ClassifierError`. The classifier embeds the examples
  of each label once, keeps the vectors, and ranks labels for a query.

## Not here

- Tokenizing, model loading, and embedding: `esp-agent-model`.
- Vector indexes, knowledge stores, and stored-text search:
  `esp-agent-retrieval`.
- Conversation turns, catalogs, vocabularies, and spelling: `esp-agent-turns`.
- Re-exports and the crate-level guide of the whole stack: `esp-agent`.

## Dependencies

- Allowed: `esp-agent-model`.
- Never: `esp-agent-retrieval`, `esp-agent-turns`, `esp-agent`, `esp-hal`, or
  any chip crate.

## `no_std`

`#![no_std]` with `alloc`. The crate must build for the host and for every
supported chip.

## API rules

- Every public item has canonical rustdoc.
- Embed only through the public `Embedder` API and compare with
  `cosine_similarity`; never build a second search engine.
- A label ranks by its best example, appears once in the results, and ties keep
  the order in which labels were first added.
- Results are labels and scores, never callbacks. A score is a similarity, not a
  safety decision.
- Refused additions leave the classifier unchanged.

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
