# AGENTS.md: esp-agent-evidence

Guidance for coding agents working in `crates/esp-agent-evidence`.

## Scope

The evidence layer: verbatim, attributed evidence from the hits of a search.

- `src/sentences.rs`: the crate-private sentence segmenter with UTF-8 byte ranges.
- `src/settings.rs`: `EvidenceLimits`, `ExtractorLimits`, `EvidencePolicy`, `ContextCues`, and
  `EvidenceError`.
- `src/evidence.rs`: `Evidence`, `EvidenceSpan`, `SpanContext`, and `Omitted`.
- `src/context.rs`: the crate-private rules that keep the prerequisites, negations, and
  references of a selected sentence.
- `src/extractor.rs`: `EvidenceExtractor`, which scores, selects, expands, merges, and budgets.
- `src/lib.rs`: the crate guide and the exports.

## Not here

- Tokenizing, model loading, and embedding: `esp-agent-model`.
- Vector and BM25 indexes, rankings, filters, hints, and fusion: `esp-agent-ranking`.
- Stored-text search: `esp-agent-retrieval`.
- Splitting documents into passages: `esp-agent-chunker`.
- Rendering or generating answers: firmware.
- Re-exports, the `Agent` factory, and the crate-level guide of the whole stack: `esp-agent`.

## Dependencies

- Allowed: `esp-agent-model`, `esp-agent-ranking`, and `esp-agent-retrieval`.
- Never: `esp-agent-turns`, `esp-agent-classifier`, `esp-agent-entity-resolution`,
  `esp-agent`, `esp-agent-chunker`, `esp-hal`, or any chip crate.

## `no_std`

`#![no_std]` with `alloc`. The crate must build for the host and for every supported chip.

## API rules

- Every public item has canonical rustdoc.
- A span is always `&hit.text[range]` for one hit. Never join slices of two hits or of two
  non-contiguous ranges, never cut a span to fit a budget, and never return text that the
  hit does not hold.
- Validate the policy and the limits before reading the candidates, so a configuration error
  never depends on the input.
- The extractor takes the hits of a search; filters, hints, and rankings stay in search.
- Candidate, sentence, and context work is bounded by `ExtractorLimits`, whatever the
  `EvidenceLimits` of the output are.
- Selection and ordering are deterministic: sort with `f32::total_cmp`, then hit position,
  then range start.
- A sentence with a detectable dependency on context outside its passage is dropped and
  counted as unreliable. Callers must keep governing conditions inside each source unit.

## Tests

- Integration tests live in `tests/` and embed the fixtures of `esp-agent-model` by relative
  path.

## Checks

```sh
just test
just clippy "-- -D warnings"
just doc
```

Everything else: see the root `AGENTS.md`.
