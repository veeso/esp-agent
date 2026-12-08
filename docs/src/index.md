# esp-agent

![esp-agent logo](https://esp-agent.veeso.dev/logo-150.png)

[![CI](https://github.com/veeso/esp-agent/actions/workflows/ci.yml/badge.svg)](https://github.com/veeso/esp-agent/actions/workflows/ci.yml)
[![Conventional Commits](https://img.shields.io/badge/Conventional%20Commits-1.0.0-%23FE5196?logo=conventionalcommits&logoColor=white)](https://www.conventionalcommits.org)

`esp-agent` is an early-stage Rust `no_std` library for running a small agent
entirely on an Espressif chip with 16 MB of flash: the ESP32-S3, ESP32-S31,
ESP32-C5, ESP32-C6, or ESP32-P4 (see [Supported Boards](boards.md)). Your
firmware embeds the model and keeps its inputs and results on the chip.

## What it does today

- `Embedder` turns text into vectors on the chip.
- `Knowledge` stores each vector with its original text and an application payload.
- `Agent::prompt` finds the stored texts closest to a query.
- `Conversation::turn` uses a handler you provide to run a command and can keep
  context for a follow-up.

The library is split into [crates](crates.md) by layer, and `esp-agent`
re-exports them, so firmware needs only this one dependency. Turns are behind
the `turns` [feature flag](crates.md#feature-flags).

## Quick start

With this repository checked out next to your firmware crate, add the following
dependency to the firmware manifest. Embedding and search need no feature
flags. Add `features = ["turns"]` to also hold conversations.

```toml
[dependencies]
esp-agent = { path = "../esp-agent/crates/esp-agent" }
```

[Download a model](models.md#download-a-model) into `model/` in your firmware
crate. Embed it with `model!` and create an `Embedder` to turn text into a vector.

```rust
use esp_agent::{Embedder, Model, model};

static POTION: Model = model!("model");

let mut embedder = Embedder::new(POTION);
embedder.config_mut().max_length = 128;
let vector = embedder.embed("Qdrant is a vector search engine written in Rust.");
```

To search text, insert it with a payload into a `Knowledge` store and query
that store through an agent. See [Search](search.md) for ranking and buffer reuse.

```rust
use esp_agent::{Agent, Embedder, Knowledge, Model, model};

static POTION: Model = model!("model");

let mut knowledge = Knowledge::new(Embedder::new(POTION));
knowledge.insert("Paris is the capital of France.", 1);
knowledge.insert("Water boils at 100 degrees Celsius.", 2);
let agent = Agent::new(POTION, &knowledge).expect("the store is embedded with POTION");
let best = agent.prompt("Which city is France's capital?", 1);
```

To handle commands, build a `Conversation` with memory and pass your
`TurnHandler` implementation as `home`. A conversation needs no knowledge store.
The [Turns](turns.md) guide shows a complete handler, and the
[turn macros](reference/turn-macros.md) declare devices and commands instead of
writing one.

```rust
use esp_agent::{Conversation, Embedder};

let mut conversation = Conversation::builder(Embedder::new(POTION)).context(2).build();
let outcome = conversation.turn("Turn on the lamp", 0.20, &mut home);
```

## Firmware requirements

- Supply a global allocator, for example with `esp-alloc`.
- Size the application partition for the model and the rest of the firmware.
  In practice, Potion 2M needs a board with 16 MiB of flash. See
  [Choose a model](models.md#choose-a-model) for model sizes.
  To keep the model out of that partition, see
  [Model in a Flash Partition](partitions.md).

The library leaves HAL selection, chip setup, and linker configuration to your
firmware.

## Build and test on a computer

With `rustup` and `just` installed, run these commands from the repository root.
The host recipes use standard Rust and `just test` downloads Potion 2M on first use.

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
