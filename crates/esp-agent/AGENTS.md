# AGENTS.md: esp-agent

Guidance for coding agents working in `crates/esp-agent`.

## Scope

The facade that firmware depends on.

- `src/lib.rs`: the crate-level guide and the `pub mod` declarations. One file per
  module re-exports its layer and holds that module's `//!` guide: `src/model.rs` (`esp-agent-model`), `src/chunker.rs`
  (`esp-agent-chunker`), `src/classifier.rs`
  (`esp-agent-classifier`), `src/search.rs` (`esp-agent-retrieval`), and `src/turns.rs`
  (`esp-agent-turns`), and `src/ranking.rs` (`esp-agent-ranking`). `src/turns.rs` also holds the hidden re-export of the turns
  crate's `_private` module that the derive needs.
- Features: `search` (default) re-exports `esp-agent-retrieval`, `ranking` re-exports
  `esp-agent-ranking` (`search`, `classifier`, and `turns` enable it), `turns`
  re-exports `esp-agent-turns`, `chunker` re-exports `esp-agent-chunker`, and `classifier` re-exports
  `esp-agent-classifier`. The model layer is always re-exported.
- `tests/`: the tests that span layers or include example firmware code:
  `chunker.rs`, `classifier.rs`, `cross_layer.rs`, `home_assistant.rs`, `typos.rs`,
  `default_model.rs`, `diagnostic.rs`, and `features.rs`.

## Not here

- Any logic. Model and embedding code goes to `esp-agent-model`, chunking to `esp-agent-chunker`, search to
  `esp-agent-retrieval`, turns to `esp-agent-turns`, and classification to
  `esp-agent-classifier`.
- A new capability that fits no layer, such as generative text: a new crate,
  which the facade may then re-export behind an opt-in feature of the same
  name.

## Dependencies

- The facade depends on `esp-agent-model`. Its optional layer dependencies are
  `esp-agent-chunker`, `esp-agent-classifier`, `esp-agent-ranking`, `esp-agent-retrieval`, and
  `esp-agent-turns`.
- Never: `esp-hal` or any chip crate, and no cargo features that select chips.

## `no_std`

`#![no_std]`. The crate must build for the host and for every supported chip.

## API rules

- Re-export every public item of the layers with `#[doc(inline)]`, so the docs
  of `esp-agent` read as one crate and `esp_agent::<module>::X` is the same type as
  the layer's `X`.
- The crate root holds only modules: never re-export an item at the top level.
- Open every module file with a `//!` guide that mirrors the matching sections of the
  crate-level guide in `src/lib.rs`: the first sentence stays and links the re-exported layer crate, the feature that enables
  the module comes next, and one section per capability follows, each with a
  `rust,ignore` example taken from the crate-level guide. Link to the items of the module
  by name. Add the same guide to the file of every new module, and update it with the
  crate-level guide when a capability changes.
- Keep the guide in `src/lib.rs` in step with the book, and keep every
  intra-doc link resolving.
- The crate's `readme` is the root `README.md`.

## Tests

- `chunker.rs` needs `chunker` and `search`. It checks passage boundaries and
  traces indexed passages back to the source used by the firmware example.
- `cross_layer.rs` pins that facade types are the layer types and that a
  `Corpus` and a `Conversation` work side by side.
- `home_assistant.rs`, `typos.rs`, and `default_model.rs` include example firmware
  code, which imports `esp_agent::`, so they live here. `typos.rs` and
  `default_model.rs` embed the usem-500k-en model from `just download_test_model`.
- `classifier.rs` needs `classifier` (it includes the `examples/matcher` routes and embeds usem-500k-en), `default_model.rs` needs `search`, and `cross_layer.rs` needs `search` and `turns`;
  declare such needs with `required-features` in `Cargo.toml`.
- `diagnostic.rs` builds downstream crates that depend only on `esp-agent`.
- `features.rs` builds a downstream crate for each feature set (minimal,
  default, ranking-only, turns-only, classifier-only, chunker-only, and combined) and pins the layers each one compiles and
  exposes. It also checks that only capability modules are exported at the crate root.

## Checks

```sh
just test
just clippy "-- -D warnings"
just doc
```

Everything else: see the root `AGENTS.md`.
