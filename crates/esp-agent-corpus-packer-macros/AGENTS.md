# AGENTS.md: esp-agent-corpus-packer-macros

Guidance for coding agents working in `crates/esp-agent-corpus-packer-macros`.

## Scope

The proc macro `pack_corpus!`, which packs documents into a corpus artifact while
the firmware compiles and expands to the expression that loads it with
`PackedCorpus::from_bytes`.

- `src/lib.rs`: the `pack_corpus` entry point, which reads `CARGO_MANIFEST_DIR`.
- `src/input.rs`: the argument grammar: an embedder expression, then `model`,
  `sources`, `encoding`, `embedder`, `chunker`, and `lexical`.
- `src/expand.rs`: reads the sources, packs them with `esp-agent-corpus-packer`, tracks
  every input file with `include_bytes!`, and `library_path()`.

## Not here

- Chunking, embedding, indexing, and the artifact format: `esp-agent-corpus-packer`.
- Loading and searching the artifact: `PackedCorpus` in `esp-agent-retrieval`.
- The facade feature that exposes the macro: `esp-agent`.
- Model embedding: `esp-agent-model-macros`.

## Dependencies

- Allowed: `esp-agent-chunker`, `esp-agent-corpus-packer`, `esp-agent-model`,
  `esp-agent-pack`, `esp-agent-ranking`, `proc-macro-crate`, `proc-macro2`, `quote`,
  and `syn`. They run on the build machine only.
- Never: `esp-agent-retrieval` at run time and `esp-agent`: the expansion names them
  through `library_path()`, and a dependency would form a cycle.

## `no_std`

This is a `proc-macro` crate that runs on the build machine with `std`.

## API rules

- The first argument is the embedder expression and is passed to
  `PackedCorpus::from_bytes` unchanged. Keys come in any order and each at most once.
- Relative paths resolve against `CARGO_MANIFEST_DIR`, like `model!`. A document's name is
  the source path as written.
- Every source file, `model.safetensors`, and `tokenizer.json` are tracked with
  `include_bytes!`, so changing one regenerates the artifact.
- `library_path()` names the `esp-agent` facade (`::esp_agent::search`, or its renamed
  name) when the crate being compiled depends on it, otherwise `esp-agent-retrieval`.
  Keep both paths working.
- Refer to built-in items through absolute paths (`::core::...`), and report every
  problem as a `compile_error!` that spans the offending argument.

## Tests

Unit tests in `src/input.rs` check the grammar and its diagnostics. Unit tests in
`src/expand.rs` use the `test-util` feature of `esp-agent-pack` to write a model folder
and compare the embedded bytes with those of the host packer. End-to-end coverage lives in
`crates/esp-agent/tests/packed_corpus.rs`.

## Checks

```sh
just test_crate esp-agent-corpus-packer-macros
just clippy_features_host "-- -D warnings"
just doc
```

Everything else: see the root `AGENTS.md`.
