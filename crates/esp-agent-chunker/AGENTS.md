# AGENTS.md: esp-agent-chunker

Guidance for coding agents working in `crates/esp-agent-chunker`.

## Scope

The chunking layer: splitting a text into passages that fit a token budget and trace
back to their source.

- `src/chunker.rs`: `Chunker`, which validates a `ChunkConfig`, checks sections, and
  decorates the cut ranges with overlap.
- `src/config.rs`: `ChunkConfig` and `ChunkError`.
- `src/passage.rs`: `Passage`, `Metadata`, and `Section`.
- `src/ranges.rs`: `Budget`, which counts tokens of source slices, cuts oversized pieces
  at words and characters, and finds the overlap start.
- `src/recursive.rs`: cuts at separators in priority order and never embeds.
- `src/semantic.rs`: cuts where the topic changes, with one running vector sum.

## Not here

- Tokenizing, model loading, and embedding: `esp-agent-model`.
- Vector indexes, BM25 postings, rankings, and stored-text search: `esp-agent-ranking` and `esp-agent-retrieval`.
- Parsing PDFs, OCR, or file formats, and stable IDs across edits.
- Re-exports, the `Agent` factory, and the crate-level guide of the whole stack: `esp-agent`.

## Dependencies

- Allowed: `esp-agent-model`.
- Never: `esp-agent-retrieval`, `esp-agent-turns`, `esp-agent-classifier`, `esp-agent`,
  `esp-hal`, or any chip crate.

## `no_std`

`#![no_std]` with `alloc`. The crate must build for the host and for every supported chip.

## API rules

- Every public item has canonical rustdoc.
- A passage is always `&source[range]`. Never copy source bytes, and never use offsets of
  normalized text as source offsets.
- Count the original slice with the tokenizer of the embedder, unknown tokens included.
  The counting tokenizer holds one token above `max_tokens` so an exact fit differs from
  an overflow. Never add counts of slices: recount the joined slice.
- Overlap is applied after boundaries are chosen and never moves a core's end or crosses
  a section.
- Semantic mode keeps only scratch, one vector sum, and the active range.

## Tests

- Integration tests live in `tests/` and embed the fixtures of `esp-agent-model` by
  relative path.

## Checks

```sh
just test
just clippy "-- -D warnings"
just doc
```
