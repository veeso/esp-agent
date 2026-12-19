# AGENTS.md: esp-agent

Guidance for coding agents working in `crates/esp-agent`.

## Scope

The facade that firmware depends on.

- `src/lib.rs`: the crate-level guide, the `pub mod` declarations, and the curated root
  exports. One file per
  module re-exports its layer and holds that module's `//!` guide: `src/model.rs` (`esp-agent-model`), `src/chunker.rs`
  (`esp-agent-chunker`), `src/classifier.rs`
  (`esp-agent-classifier`), `src/entity_resolution.rs` (`esp-agent-entity-resolution`), `src/evidence.rs` (`esp-agent-evidence`), `src/search.rs` (`esp-agent-retrieval`), and `src/turns.rs`
  (`esp-agent-turns`), and `src/ranking.rs` (`esp-agent-ranking`). `src/turns.rs` also holds the hidden re-export of the turns
  crate's `_private` module that the derive needs.
- Features: `search` (default) re-exports `esp-agent-retrieval`, `ranking` re-exports
  `esp-agent-ranking` (`search`, `classifier`, and `turns` enable it), `entity-resolution` (`turns` enables it) re-exports `esp-agent-entity-resolution`, `evidence` (enables `search`) re-exports `esp-agent-evidence`, `turns`
  re-exports `esp-agent-turns`, `chunker` re-exports `esp-agent-chunker`, and `classifier` re-exports
  `esp-agent-classifier`. `corpus-packer` (enables `search`) adds `search::pack_corpus!`, the
  macro of `esp-agent-corpus-packer-macros`, to the `search` module, and nothing to the crate root.
  The model layer is always re-exported.
- `tests/`: the tests that span layers or include example firmware code:
  `embedder.rs`, `chunker.rs`, `classifier.rs`, `cross_layer.rs`, `entity_resolution.rs`, `evidence.rs`,
  `home_assistant.rs`, `packed_corpus.rs`, `typos.rs`,
  `default_model.rs`, `diagnostic.rs`, and `features.rs`.

## Not here

- Any algorithm, routing, or orchestration. Model and embedding code goes to `esp-agent-model`,
  chunking to `esp-agent-chunker`, search to `esp-agent-retrieval`, turns to `esp-agent-turns`,
  and classification to `esp-agent-classifier`. Firmware owns orchestration.

## Dependencies

- The facade depends on `esp-agent-model`. Its optional layer dependencies are
  `esp-agent-chunker`, `esp-agent-classifier`, `esp-agent-entity-resolution`,
  `esp-agent-corpus-packer-macros`, `esp-agent-evidence`, `esp-agent-ranking`,
  `esp-agent-retrieval`, and `esp-agent-turns`. The macro crate is a proc macro that runs on the
  build machine: `esp-agent-corpus-packer`, `esp-agent-pack`, and `esp-agent-chunker` never
  reach the firmware through it. `esp-agent-corpus-packer`, `esp-agent-chunker`, and
  `esp-agent-ranking` are also dev-dependencies of the tests.
- Never: `esp-hal` or any chip crate, and no cargo features that select chips.

## `no_std`

`#![no_std]`. The crate must build for the host and for every supported chip.

## API rules

- Re-export every public item of the layers with `#[doc(inline)]`, so the docs
  of `esp-agent` read as one crate and `esp_agent::<module>::X` is the same type as
  the layer's `X`.
- The crate root holds the capability modules plus exactly `Embedder`, `Model`, `EmbedderConfig`,
  `model!`, and, with `ranking`, `Query` and `Ranking`. Never re-export another item at the top
  level. A change to this list is deliberate, documented, and tested in `features.rs`.
- The facade has no factory, routing, registry, or memory. Firmware creates an `Embedder`,
  builds each component with the constructor of its layer, keeps the components it needs
  across requests, and decides when to replace them.
- Every code example in `docs/`, `README.md`, and the rustdoc of `esp-agent` creates an
  `Embedder` and builds components from it with the constructors of the facade modules,
  including excerpts included from tests and examples. Show the advanced constructor in
  prose with its arguments, such as `Corpus::<u16>::with_capacity(e, n)`.
- Tests of a layer crate cannot use the facade. Keep the construction outside the anchor and
  show the facade setup on the page.
- Every feature-gated item of the facade, including root exports, pairs
  `#[cfg(feature = "x")]` with `#[cfg_attr(docsrs, doc(cfg(feature = "x")))]` for the same
  feature.
- Open every module file with a `//!` guide that mirrors the matching sections of the
  crate-level guide in `src/lib.rs`: the first sentence stays and links the re-exported layer crate, the feature that enables
  the module comes next, and one section per capability follows, each with a
  `rust,ignore` example taken from the crate-level guide. Link to the items of the module
  by name. Add the same guide to the file of every new module, and update it with the
  crate-level guide when a capability changes.
- Keep the guide in `src/lib.rs` in step with the book, and keep every
  intra-doc link resolving.
- The crate's `readme` is `crates/esp-agent/README.md`. Keep its examples in step with the root
  `README.md`.

## Tests

- `chunker.rs` needs `chunker` and `search`. It checks passage boundaries and
  traces indexed passages back to the source used by the firmware example.
- `embedder.rs` needs no optional feature. It checks the settings of the embedder, its static
  initialization, and that construction allocates nothing.
- `cross_layer.rs` needs `chunker`, `classifier`, `search`, and `turns`. It pins that facade
  types are the layer types, that the chunker honors the limit of the embedder, that a
  classifier owns its embedder, that two conversations keep their own memory, and that corpus
  hits stay borrowed during a turn and survive the replacement of a conversation.
- `entity_resolution.rs` needs `entity-resolution`, embeds usem-500k-en, and holds the excerpts
  that the Resolving Entities guide includes.
- `evidence.rs` needs `evidence`, embeds usem-500k-en, and holds the excerpts that the
  Extracting Evidence guide includes. `evidence_example.rs` needs `chunker`, `classifier`, and `evidence`,
  includes `examples/evidence/src/manual.rs`, and answers the prompts of its banner.
- `packed_corpus.rs` needs `corpus-packer`, embeds usem-500k-en, checks that `pack_corpus!` writes
  the bytes of the host packer, that a mismatched embedder is a run-time error, and holds the
  excerpt that the guide includes for `PackedCorpus::from_bytes`.
- `home_assistant.rs`, `typos.rs`, and `default_model.rs` include example firmware
  code, which imports `esp_agent::`, so they live here. `typos.rs` and
  `default_model.rs` embed the usem-500k-en model from `just download_test_model`.
- `classifier.rs` needs `classifier` (it includes the `examples/matcher` routes and embeds usem-500k-en) and `default_model.rs` needs `search`;
  declare such needs with `required-features` in `Cargo.toml`.
- `diagnostic.rs` builds downstream crates that depend only on `esp-agent`.
- `features.rs` builds a downstream crate for each feature set (minimal,
  default, ranking-only, turns-only, entity-resolution-only, classifier-only, chunker-only, evidence-only,
  corpus-packer-only, and combined) and pins the layers each one compiles and
  exposes. The `corpus-packer` sets must not link `esp-agent-corpus-packer`, `esp-agent-pack`,
  `esp-agent-chunker`, `serde`, or `serde_json`, and `pack_corpus!` must expand in a downstream crate. It also checks that the crate root exports the curated list, that `Agent` does not exist, and
  that the modules and the `Query` and `Ranking` exports of unselected capabilities are absent.

## Checks

```sh
just test
just clippy "-- -D warnings"
just doc
just doc_docsrs
```

## Adding a public capability module

Every new public module extends this inventory and follows this checklist in the change that
introduces it.

| Module              | Owning crate                  | Feature             | Allowed dependencies                                                                                                  | Construction path                                    |
| ------------------- | ----------------------------- | ------------------- | --------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| `model`             | `esp-agent-model`             | none                | `esp-agent-model-macros`                                                                                              | `Embedder::new`, `Embedder::with_config`             |
| `ranking`           | `esp-agent-ranking`           | `ranking`           | `esp-agent-model`                                                                                                     | none: it holds types that components and queries use |
| `search`            | `esp-agent-retrieval`         | `search`            | `esp-agent-model`, `esp-agent-ranking`                                                                                | `Corpus::new`, `Corpus::with_capacity`               |
| `classifier`        | `esp-agent-classifier`        | `classifier`        | `esp-agent-model`, `esp-agent-ranking`                                                                                | `SemanticClassifier::new`                            |
| `turns`             | `esp-agent-turns`             | `turns`             | `esp-agent-entity-resolution`, `esp-agent-model`, `esp-agent-ranking`, `esp-agent-patterns`, `esp-agent-turns-macros` | `Conversation::new`, `Conversation::builder`         |
| `chunker`           | `esp-agent-chunker`           | `chunker`           | `esp-agent-model`                                                                                                     | `Chunker::new`                                       |
| `evidence`          | `esp-agent-evidence`          | `evidence`          | `esp-agent-model`, `esp-agent-ranking`, `esp-agent-retrieval`                                                         | `EvidenceExtractor::new`                             |
| `entity_resolution` | `esp-agent-entity-resolution` | `entity-resolution` | `esp-agent-model`, `esp-agent-ranking`                                                                                | `EntityResolver::new`                                |

1. Record the module, owning crate, feature, allowed dependencies and construction path. Add or
   update the owning crate's `AGENTS.md` to define its responsibilities. A capability that fits
   no layer, such as generative text, is a new `no_std` crate, never the facade, behind an
   opt-in facade feature of the same name over an optional dependency that enables only the
   crates it needs. The facade exposes it as a module of the same name in its own
   `src/<feature>.rs`.
2. Expose the constructors of the layer through the module. Firmware builds each component
   from an `Embedder`, so the facade adds no factory method. Explain when no constructor
   applies, as with `ranking`, and check the page with `just doc_docsrs`.
3. Keep constructors and module paths public. Keep specialized types in their modules. Document
   and test deliberate changes to the curated root exports.
4. Extend feature and dependency tests, host packages, publish order, Clippy and documentation
   recipes as applicable. Test the module enabled alone, disabled and combined.
5. Extend the README, facade and module guides, feature tables and mdBook. Create every
   component in their code examples from an `Embedder` with the constructor of its layer,
   and show the advanced constructor, such as `with_limits`, in prose.
6. Ship an example firmware crate with the module, in the same change, as a new folder of
   `examples/` that follows `examples/AGENTS.md`: a serial console whose banner lists real
   prompts, registered in the `just` recipes, with a guide section that includes its code
   and a host test that exercises its data module. A capability without an example is not
   finished.

Everything else: see the root `AGENTS.md`.
