# AGENTS.md: esp-agent-ranking

Guidance for coding agents working in `crates/esp-agent-ranking`.

## Scope

The ranking layer: the query and the ranking that retrieval, classification, and
turns share.

- `src/ranking.rs`: `Ranking`, `SearchStrategy`, `FusionConfig`, and `SearchError`.
- `src/query.rs`: `Query`, `QueryParts`, `Predicate`, and `Unset`.
- `src/index.rs`: `Index`, `Hit`, and `Component`, the vector index with payloads, and the
  `#[doc(hidden)]` `Rows`, the borrowed view of vectors that scores rows stored as `f32` or as
  little-endian bytes at any alignment. `Index` searches through it.
- `src/lexical.rs`: `LexicalIndex`, `LexicalConfig`, and `LexicalScratch`, the BM25 postings,
  and the `#[doc(hidden)]` `LexicalSource` trait with `LexicalIndex::encode_packed`. The BM25
  arithmetic is one generic function that the heap and the packed postings share.
- `src/packed_lexical.rs`: the `#[doc(hidden)]` `PackedLexicalIndex`, which validates a packed
  BM25 section once with `parse` and scores it in place from little-endian bytes at any
  alignment, bit for bit like `LexicalIndex`, and `InvalidLexicalSection`.
- `src/hybrid.rs`: `HybridIndex`, a vector index with BM25 postings of its texts.
- `src/fusion.rs`: the fusion of scores, and the `#[doc(hidden)]` `_private` items
  (`Rows`, `LexicalSource`, `PackedLexicalIndex`, `search_into`, `rank_rows`, `Ranked`, `Ties`)
  that the consumers share.

## Not here

- Tokenizing, model loading, and embedding: `esp-agent-model`.
- Owning texts and returning `TextHit`s, and loading corpus artifacts: `esp-agent-retrieval`.
- Writing corpus artifacts: `esp-agent-corpus-packer`, which calls `LexicalIndex::encode_packed` for
  the lexical section.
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
