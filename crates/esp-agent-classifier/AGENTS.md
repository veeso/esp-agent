# AGENTS.md: esp-agent-classifier

Guidance for coding agents working in `crates/esp-agent-classifier`.

## Scope

The classification layer: ranking firmware-defined labels by meaning and deciding on the
ranking with a policy.

- `src/classifier.rs`: `SemanticClassifier`, `RankedLabel`,
  `ClassifierLimits`, and `ClassifierError`. The classifier embeds the examples
  of each label once, keeps the vectors in an `Index` of `esp-agent-ranking` (and,
  with `with_lexical_index`, BM25 postings of the texts), ranks labels for a `Query`
  with `classify`, and decides on the ranking with `decide`.
- `src/policy.rs`: `MatchPolicy`, `PolicyError`, `Evidence`, `UnknownReason`, and
  `MatchDecision`.

## Not here

- Tokenizing, model loading, and embedding: `esp-agent-model`.
- Vector and BM25 indexes, rankings, and fusion: `esp-agent-ranking`.
- Stored-text search: `esp-agent-retrieval`.
- Conversation turns, catalogs, vocabularies, and spelling: `esp-agent-turns`.
- Re-exports, the `Agent` factory, and the crate-level guide of the whole stack: `esp-agent`.

## Dependencies

- Allowed: `esp-agent-model` and `esp-agent-ranking`.
- Never: `esp-agent-retrieval`, `esp-agent-turns`, `esp-agent`, `esp-hal`, or
  any chip crate.

## `no_std`

`#![no_std]` with `alloc`. The crate must build for the host and for every
supported chip.

## API rules

- Every public item has canonical rustdoc.
- A classifier owns a copy of its `Embedder`, so it has no lifetime parameter and outlives
  the embedder it was built from. Its constructors take `&Embedder` and copy it.
- Embed only through the public `Embedder` API and compare with
  `cosine_similarity`; rank through `rank_rows` of `esp-agent-ranking`, never build a
  second search engine.
- A label ranks by its best example, appears once in the results, and ties keep
  the order in which labels were first added.
- Results are labels, scores, and evidence, never callbacks. A score is a
  similarity, and a decision is a label, not a command or a safety decision.
- Refused additions leave the classifier unchanged.
- `classify` validates the ranking before it looks at `top_k`, the labels, or the text.
- `decide` validates the policy, then refuses any ranking but the semantic one, before it
  reads the query. It ranks like `classify`, and the hint never decides.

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
