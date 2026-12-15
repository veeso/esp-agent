# AGENTS.md: esp-agent-retrieval

Guidance for coding agents working in `crates/esp-agent-retrieval`.

## Scope

The retrieval layer: storing texts by meaning and searching them.

- `src/index.rs`: `Index` and `Hit`, the brute-force vector index searched by
  cosine similarity.
- `src/knowledge.rs`: `Knowledge`, the store that pairs an `Embedder` with an
  `Index` and keeps the original texts.
- `src/lexical.rs`: `LexicalIndex`, its tokenizer and BM25 scoring, `LexicalConfig`,
  and `LexicalScratch`.
- `src/hybrid.rs`: the lexical and hybrid search, which builds the candidate pools
  and fuses them.
- `src/retriever.rs`: the internal search behind `Knowledge` and `TextHit`.
- `src/agent.rs`: `Agent` and `AgentError`, which search a borrowed
  store after checking that it was embedded with the same model.

## Not here

- Tokenizing, model loading, and embedding: `esp-agent-model`.
- Conversation turns, catalogs, vocabularies, and spelling: `esp-agent-turns`.
- Re-exports and the crate-level guide of the whole stack: `esp-agent`.

## Dependencies

- Allowed: `esp-agent-model` and `no_std` helpers such as `libm`.
- Never: `esp-agent-turns`, `esp-agent`, `esp-hal`, or any chip crate.

## `no_std`

`#![no_std]` with `alloc`. The crate must build for the host and for every
supported chip.

## API rules

- Every public item has canonical rustdoc.
- Embed through the public `esp-agent-model` API, such as
  `Embedder::embed_scratch`; never reach into `Scratch` fields.
- `Agent` holds a model and a reference only, so it stays `Copy` for every
  payload type.
- Keep `Agent::search` with a warm `scratch` and `context_hits`, and
  `Index::search_into`, allocation-free. A lexical or hybrid search is allocation-free
  too with a warm `lexical_scratch`.

## Tests

- Unit tests live next to their module.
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
