# AGENTS.md: esp-agent-model

Guidance for coding agents working in `crates/esp-agent-model`.

## Scope

The model layer: opening a static embedding model and querying it.

- `src/model.rs`: `Model`, `ModelError`, and the loader of packed model images.
- `src/tokenizer.rs`: the BERT WordPiece tokenizer and `normalize`.
- `src/embedder.rs`: `Embedder`, `EmbedderConfig`, and `cosine_similarity`.
- `src/scratch.rs`: `Scratch`, the buffers of the allocation-free paths.
- `src/lib.rs`: the `model!` macro and its `_private` support items.

## Not here

- Vector indexes, BM25 postings, rankings, and stored-text search: `esp-agent-ranking` and `esp-agent-retrieval`.
- Conversation turns, catalogs, vocabularies, and spelling: `esp-agent-turns`.
- Model compilation that runs at build time: `esp-agent-pack` (shared with the
  `esp-agent-pack` command) and `esp-agent-model-macros` (the proc macro).
- Re-exports, the `Agent` factory, and the crate-level guide of the whole stack: `esp-agent`.

## Dependencies

- Allowed: `esp-agent-model-macros` and `no_std` helpers such as `libm` and the
  Unicode tables.
- Never: `esp-agent-retrieval`, `esp-agent-turns`, `esp-agent`, `esp-hal`, or
  any chip crate. This is the bottom layer.

## `no_std`

`#![no_std]` with `alloc`. The crate must build for the host and for every
supported chip.

## API rules

- Every public item has canonical rustdoc. Items that upper crates need but
  firmware should not see go in `#[doc(hidden)] pub mod _private`; prefer a
  documented public item when it is useful on its own.
- The image format written by `esp-agent-pack` and read by `Model::from_bytes`
  must stay in step: change both together.
- Keep `Scratch` reuse allocation-free once the buffers are warm.
- Upper layers delegate convenience methods that compare two texts to
  `Embedder::similarity`. They may score precomputed vectors with `cosine_similarity`.

## Tests

- Unit tests live next to their module; `src/test_util.rs` builds tiny
  vocabularies and tables for them.
- Integration tests live in `tests/`. `tests/fixtures/` holds the `tiny-2d`
  and `tiny-3d` model folders. Other crates embed them by relative path, such
  as `model!("../esp-agent-model/tests/fixtures/tiny-2d")`, so keep the folder
  names stable.
- `tests/allocations.rs` pins the allocation contracts of the reusable-buffer
  paths.

## Checks

```sh
just test
just clippy "-- -D warnings"
just doc
```

Everything else: see the root `AGENTS.md`.
