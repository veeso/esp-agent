# AGENTS.md: esp-agent-corpus-packer

Guidance for coding agents working in `crates/esp-agent-corpus-packer`.

## Scope

The `std` host library that packs documents into a read-only corpus artifact.

- `src/config.rs`: `CorpusPackerConfig` with its defaults, and `SourceDocument`.
- `src/pack.rs`: `pack_corpus`, which packs and loads the model, splits each document with
  the chunker, builds the vector index and optional lexical index, and hands them to the
  writer, and `CorpusPackError`.
- `src/artifact.rs`: the header constants (`MAGIC`, `VERSION`, `HEADER_LEN`), the artifact
  writer, and the `#[doc(hidden)]` `reseal`, which recomputes the checksum for tests.

## Not here

- Loading, validating, and searching an artifact: `PackedCorpus` in `esp-agent-retrieval`.
- The model compiler and the model image: `esp-agent-pack`.
- Compile-time packing with `pack_corpus!`: `esp-agent-corpus-packer-macros`.

## Dependencies

- Allowed: `esp-agent-chunker`, `esp-agent-model` (with `f16` and `int8`, so every encoding
  loads on the host), `esp-agent-pack`, `esp-agent-ranking`, and `esp-agent-retrieval`.
- Never: `esp-agent`, `esp-agent-corpus-packer-macros`, or any chip crate. Firmware never
  depends on this crate.

## `no_std`

This crate uses `std`: it runs on the build machine. The chip Clippy recipes exclude it;
`just clippy_pack` lints it on the host.

## API rules

- The artifact format must stay in step with `PackedCorpus::from_bytes` in
  `esp-agent-retrieval`: change both together, and bump `VERSION` when a field changes.
- Every count, length, and offset above `u32::MAX` is `CorpusPackError::TooLarge`.
- `reseal` is for tests and stays `#[doc(hidden)]`.

## Tests

Integration tests live in `tests/` and pack the two synthetic manuals of `tests/fixtures/`
with the `tiny-3d` model of `esp-agent-model`.

## Checks

```sh
just test_crate esp-agent-corpus-packer
just clippy_pack "-- -D warnings"
```

Everything else: see the root `AGENTS.md`.
