# AGENTS.md: esp-agent-retrieval

Guidance for coding agents working in `crates/esp-agent-retrieval`.

## Scope

The retrieval layer: storing texts by meaning and searching them.

- `src/corpus.rs`: `Corpus` and `TextHit`, the store that pairs an `Embedder` with an
  `Index`, keeps the original texts, and searches them with the shared `Query` of
  `esp-agent-ranking`.
- `src/packed.rs`: `PackedCorpus`, the read-only corpus over a corpus artifact, with
  `PackedPassage`, `PackedDocument`, and `PackedCorpusError`. `PackedCorpus::from_bytes`
  validates the artifact once and refers to its vectors, text, and lexical index in place.

## Not here

- Tokenizing, model loading, and embedding: `esp-agent-model`.
- Rankings, queries, and the vector and BM25 indexes: `esp-agent-ranking`.
- Conversation turns, catalogs, vocabularies, and spelling: `esp-agent-turns`.
- Re-exports and the crate-level guide of the whole stack: `esp-agent`.

## Dependencies

- Allowed: `esp-agent-model`, `esp-agent-ranking` (the vector and BM25 indexes it re-exports
  live there), and `no_std` helpers.
- Never: `esp-agent-turns`, `esp-agent`, `esp-hal`, or any chip crate.

## `no_std`

`#![no_std]` with `alloc`. The crate must build for the host and for every
supported chip.

## API rules

- Every public item has canonical rustdoc.
- Embed through the public `esp-agent-model` API, such as
  `Embedder::embed_scratch`; never reach into `Scratch` fields.
- `Corpus::search_into` validates the ranking before it embeds or scores anything, so a
  configuration error never depends on the input.
- Keep `Corpus::search_into` with warm buffers allocation-free for every ranking.
- The artifact layout is defined by `esp-agent-corpus-packer`, which writes it: change
  `PackedCorpus::from_bytes` and that writer together. The loader checks in the documented
  order, reads every number with `from_le_bytes` and every range with checked arithmetic and
  bounds-checked slices, works at any alignment, ignores the bytes after the declared length,
  and never panics, whatever the bytes hold.
- The crate never depends on `esp-agent-chunker`, `esp-agent-pack`, or the corpus packer
  crates: the host packing code is not compiled into firmware. The packer crate tests the
  loader, in `crates/esp-agent-corpus-packer/tests/`.

## Tests

- Unit tests live next to their module.
- The tests of `PackedCorpus` live in `crates/esp-agent-corpus-packer/tests/`, because they
  pack artifacts.
- Integration tests live in `tests/` and embed the fixtures of
  `esp-agent-model` by relative path. `tests/allocations.rs` pins the
  allocation contracts, and `tests/model_image.rs` checks a packed image.

## Checks

```sh
just test
just clippy "-- -D warnings"
just doc
```

Everything else: see the root `AGENTS.md`.
