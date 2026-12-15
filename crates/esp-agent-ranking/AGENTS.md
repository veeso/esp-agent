# AGENTS.md: esp-agent-ranking

Guidance for coding agents working in `crates/esp-agent-ranking`.

## Scope

The ranking layer: the query and the ranking that retrieval, classification, and
turns share.

- `src/ranking.rs`: `Ranking`, `SearchStrategy`, `FusionConfig`, and `SearchError`.
- `src/query.rs`: `Query`, `QueryParts`, `Predicate`, and `Unset`.
- `src/index.rs`: `Index`, `Hit`, and `Component`, the vector index with payloads.
- `src/lexical.rs`: `LexicalIndex`, `LexicalConfig`, and `LexicalScratch`, the BM25 postings.
- `src/hybrid.rs`: `HybridIndex`, a vector index with BM25 postings of its texts.
- `src/fusion.rs`: the fusion of scores, and the `#[doc(hidden)]` `_private` items
  (`search_into`, `rank_rows`, `Ranked`, `Ties`) that the consumers share.

## Not here

- Tokenizing, model loading, and embedding: `esp-agent-model`.
- Owning texts and returning `TextHit`s: `esp-agent-retrieval`.
- Labels, examples, and acceptance policies: `esp-agent-classifier`.
- Conversations, vocabularies, and command candidates: `esp-agent-turns`.
- Chunking, spelling, and pairwise similarity: they compare texts and do not rank candidates.

## Dependencies

- Allowed: `esp-agent-model` and `no_std` helpers such as `libm`.
- Never: `esp-agent-retrieval`, `esp-agent-classifier`, `esp-agent-turns`, `esp-agent`,
  `esp-hal`, or any chip crate. A consumer depends on this crate, never the reverse.

## `no_std`

`#![no_std]` with `alloc`. The crate must build for the host and for every
supported chip.

## API rules

- Every public item has canonical rustdoc.
- Validate the ranking before any scoring, embedding, or state change, even for
  empty input and a limit of zero. A configuration error is a distinct `SearchError`.
- Never fall back silently from a ranking the consumer cannot run.

## Checks

```sh
just test
just clippy "-- -D warnings"
just doc
```

Everything else: see the root `AGENTS.md`.
