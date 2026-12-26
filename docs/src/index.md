# esp-agent

![esp-agent logo](https://esp-agent.veeso.dev/logo-150.png)

[![CI](https://github.com/veeso/esp-agent/actions/workflows/ci.yml/badge.svg)](https://github.com/veeso/esp-agent/actions/workflows/ci.yml)
[![Conventional Commits](https://img.shields.io/badge/Conventional%20Commits-1.0.0-%23FE5196?logo=conventionalcommits&logoColor=white)](https://www.conventionalcommits.org)

`esp-agent` is a modular, offline natural-language runtime for
resource-constrained firmware, written in Rust with `no_std`. It helps embedded
and edge developers build text interfaces for device control, maintenance, and
diagnostics. Firmware supplies the input, decides how to present results, and
validates and authorizes requests before carrying out any hardware operation.

The project aims to use static embeddings and deterministic rules so a device
can interpret an operator's request, find relevant instructions, and ask for
the details it needs to respond. Firmware sets the resource budgets and
controls which actions it makes available.

## What it does today

- `Embedder` pairs your embedded model with its settings and turns text into vectors on the
  device. Corpora, classifiers, entity resolvers, evidence extractors, conversations, and
  chunkers each take an embedder and own their state. See [Embed a model](models.md#embed-it)
  and [Building an agent](building-an-agent.md).
- `Corpus::search` ranks stored texts by meaning, by exact terms, or both, and returns
  their associated payloads. Try the [semantic search console](search.md#example-with-the-semantic-search-console).
- `SemanticClassifier::classify` ranks labels you define by meaning, to
  classify text or route a request. `decide` matches a request to one label, asks
  which of several close labels was meant, or rejects it, with the evidence for
  each decision. See [Classification and Routing](classification.md).
- `Conversation::turn` recognizes declared commands and hands typed actions to
  firmware. The [home assistant example](turns.md#example-with-the-home-assistant)
  clarifies which lamp to control and resolves “it” in a follow-up.
- `EntityResolver::resolve` turns an informal reference such as “the lamp by the couch” or
  “main light” into the ID of one of your own entities within a scope, and reports ambiguity
  instead of guessing. See [Resolving Entities](entity-resolution.md).
- `EvidenceExtractor::extract` turns the hits of a search into short, verbatim, attributed
  evidence that keeps the prerequisites and negations a sentence depends on, or abstains. See
  [Extracting Evidence](evidence.md), and [Diagnosing from a Manual](diagnostics.md) for the
  whole flow with the chunker and the classifier.
- `Query` is the one request that search, classification, and turns all take: a ranking, a
  strict filter, and a soft hint. See [Ranking](ranking.md).

The `esp-agent` facade exposes embeddings and enables search by default.
Enable `turns` for conversations or `classifier` for classification and routing.
To leave search out, set `default-features = false` on the `esp-agent` dependency.
See [Choosing a configuration](crates.md#choosing-a-configuration) for feature combinations.
You can also [depend on the layer crates directly](crates.md#depending-on-layers-directly).
`esp-agent` does not provide an agent: you build one from these components.
See [Building an agent](building-an-agent.md).

## Quick start

Add the following
dependency to the firmware manifest. Embedding and search, through the default
`search` feature, need no extra settings. Add `"turns"` to `features` to also
hold conversations. The default model stores its table as INT8 rows, so enable
the `int8` feature too. [Choosing a configuration](crates.md#choosing-a-configuration)
lists the other settings.

```toml
[dependencies]
esp-agent = { version = "0.10", features = ["int8"] }
```

[Download a model](models.md#download-a-model) into `model/` in your firmware
crate. Embed it with `model!` and create an `Embedder` to turn text into a vector.

```rust
use esp_agent::{Embedder, EmbedderConfig, Model, model};

static USEM: Model = model!("model", encoding = "int8-row");

let mut config = EmbedderConfig::default();
config.max_length = 128;
let embedder = Embedder::with_config(USEM, config);
let vector = embedder.embed("Replace the pump bearing when vibration rises above 7 millimeters per second.");
```

To search text, create a `Corpus` from the embedder, insert text with a payload, and search it
with a `Query`. See [Search](search.md) for filters and buffer reuse, and
[Ranking](ranking.md) for the rankings that search, classification, and turns share.

```rust
use esp_agent::search::Corpus;
use esp_agent::{Embedder, Model, Query, model};

static USEM: Model = model!("model", encoding = "int8-row");

let embedder = Embedder::new(USEM);
let mut corpus = Corpus::new(embedder);
corpus.insert("The thermostat lowers the heating to 17 degrees at night.", 1);
corpus.insert("A watchdog reset in the log means the main task stopped responding.", 2);
let best = corpus.search(Query::new("What does a watchdog reset mean?"), 1).expect("a semantic search cannot fail");
```

To handle commands, create a `Conversation` with memory from the same embedder and pass your
`TurnHandler` implementation as `home`. A conversation needs no stored texts.
The [Turns](turns.md) guide shows a complete handler, and the
[turn macros](reference/turn-macros.md) declare devices and commands instead of
writing one.

```rust
use esp_agent::turns::Conversation;

let mut conversation = Conversation::builder(embedder).context(2).build();
let outcome = conversation.turn(Query::new("Turn on the lamp"), 0.20, &mut home)?;
```

## Firmware requirements

See [Supported Boards](boards.md) for the ESP32 targets used by the examples.

- Supply a global allocator, for example with `esp-alloc`.
- Size the application partition for the model and the rest of the firmware.
  The examples that embed `usem-500k-en` produce application images of about
  0.9 MB, so 4 MB of flash is sufficient. The general-purpose and medical models
  need 16 MB. See [Choose a model](models.md#choose-a-model) for model sizes.
  To keep the model out of that partition, see
  [Model in a Flash Partition](partitions.md).

The library leaves HAL selection, chip setup, and linker configuration to your
firmware.

## Build and test on a computer

With `rustup` and `just` installed, run these commands from the repository root.
The host recipes use standard Rust and `just test` downloads `usem-500k-en` on first use.

```sh
rustup toolchain install 1.100 --profile minimal
just build_host
just test
```

To measure test coverage, install
[cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) and run
`just coverage`, which writes an LCOV report to `lcov.info`:

```sh
rustup component add llvm-tools-preview --toolchain 1.100
just coverage
```

To compare releases, the [Quality and Resource Baseline](baseline.md) freezes
one labeled workload and publishes its host and board measurements.

## Credits

`esp-agent` started as a fork of
[`static-models-bm`](https://github.com/qdrant-labs/static-models-bm) by
[qdrant-labs](https://github.com/qdrant-labs), created by
[AstraBert](https://github.com/AstraBert). The tokenizer, the embedder, and the
idea of running static embedding models on bare metal all come from that work.
Huge thanks and the utmost respect to AstraBert for it.

AstraBert is also the author of
[`statembed`](https://github.com/AstraBert/statembed), the reference that the
tokenizer and pooling are validated against.

## License

`esp-agent` is licensed under the [Apache License 2.0](https://github.com/veeso/esp-agent/blob/main/LICENSE).
