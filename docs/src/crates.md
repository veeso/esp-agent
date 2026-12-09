# Crates

`esp-agent` is the facade for the runtime's layer crates. It always exposes
embeddings. Stored-text search comes with the `search` feature, which is on by
default. Enable the `turns` feature to add conversation and command
recognition, or the `classifier` feature to add [classification and routing](classification.md), through the same dependency.

Choose the layer crates directly if you want to assemble a smaller set of
capabilities. Use `esp-agent-model` for embeddings, add `esp-agent-retrieval`
to search stored texts, add `esp-agent-turns` to recognize commands and
keep context between turns, or add `esp-agent-classifier` to rank labels by
meaning. Retrieval, turns, and the classifier depend on the model layer and
can be used independently or together. An agent's search payload and a
conversation's action type can be chosen independently.

| Crate                    | What it holds                                                                                                                                                           | Depend on it directly when                             |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| `esp-agent`              | The `model`, `search`, `classifier`, and `turns` modules and the crate guide, with search behind `search`, turns behind `turns`, and classification behind `classifier` | Use the layers through one dependency                  |
| `esp-agent-model`        | `Model`, `Embedder`, the WordPiece tokenizer, `Scratch`, `model!`                                                                                                       | The firmware only embeds text                          |
| `esp-agent-classifier`   | `SemanticClassifier`, `ClassifiedResult`, and `ClassifierLimits` for classification and routing                                                                         | Add classification and routing without search or turns |
| `esp-agent-retrieval`    | `Index`, `Knowledge`, and `Agent` for stored-text search                                                                                                                | Add stored-text search                                 |
| `esp-agent-turns`        | `Conversation`, catalogs, vocabularies, `targets!`, `target!`, and `vocabulary!`                                                                                        | Add command recognition and conversation context       |
| `esp-agent-model-macros` | The build-time helper of `model!`                                                                                                                                       | Never: use `model!` through a layer                    |
| `esp-agent-turns-macros` | Build-time helpers for the turn macros and the `TurnCommands` derive                                                                                                    | Never: use the macros through a layer                  |
| `esp-agent-patterns`     | The command pattern rules shared by the turn crates                                                                                                                     | Never: it is internal                                  |
| `esp-agent-pack`         | The model compiler and the `esp-agent-pack` command                                                                                                                     | Install it to pack a [model image](partitions.md)      |

Firmware owns the action handler. It checks the requested action, target,
and arguments against application policy and device state before using its
drivers to act. A similarity score measures how closely text matches and
serves as input to recognition. Authorization is a firmware decision.

## Feature flags

| Feature      | What it enables                                                                   | Default |
| ------------ | --------------------------------------------------------------------------------- | ------- |
| `classifier` | The `classifier` module: `SemanticClassifier`, `ClassifiedResult`, and its limits |         |
| `search`     | The `search` module: `Knowledge`, `Index`, `Agent`, and their search methods      | Yes     |
| `turns`      | The `turns` module: `Conversation`, catalogs, vocabularies, and the turn macros   |         |

## Choosing a configuration

The model layer is always available. A layer whose feature is off is not
compiled. Pick the setting that matches what the firmware does:

| Configuration   | Cargo setting                                                                                                 | Exposes                              |
| --------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------ |
| default         | `esp-agent = { path = "../esp-agent/crates/esp-agent" }`                                                      | model and search                     |
| minimal         | `esp-agent = { path = "../esp-agent/crates/esp-agent", default-features = false }`                            | model                                |
| turns only      | `esp-agent = { path = "../esp-agent/crates/esp-agent", default-features = false, features = ["turns"] }`      | model and turns                      |
| classifier only | `esp-agent = { path = "../esp-agent/crates/esp-agent", default-features = false, features = ["classifier"] }` | model and classifier                 |
| combined        | `esp-agent = { path = "../esp-agent/crates/esp-agent", features = ["classifier", "turns"] }`                  | model, search, turns, and classifier |

A firmware that only recognizes commands, like the
[home assistant](turns.md#example-with-the-home-assistant), leaves search out:

```toml
[dependencies]
esp-agent = { path = "../esp-agent/crates/esp-agent", default-features = false, features = ["turns"] }
```

## Measuring the footprint

`just size_s3` builds the `home-assistant` firmware for the ESP32-S3 without
and with `search`, and prints both image sizes and their difference:

```sh
just size_s3
```

`home-assistant` is a turns-only firmware. The recipe builds it alone, since
building it together with the search examples turns `search` back on. The
release profile links with link-time optimization, which drops search code the
firmware never calls, so the difference shows what search adds to this
firmware's image.

## Depending on layers directly

With this repository checked out next to your firmware crate, add the following
dependencies to the firmware manifest. No library feature flags are required.

```toml
[dependencies]
esp-agent-model = { path = "../esp-agent/crates/esp-agent-model" }
esp-agent-turns = { path = "../esp-agent/crates/esp-agent-turns" }
```

```rust
use esp_agent_model::{Model, model};
use esp_agent_turns::{Conversation, Embedder};

static POTION: Model = model!("model");

enum Action { TurnOn, TurnOff }

let conversation: Conversation<Action> = Conversation::builder(Embedder::new(POTION))
    .context(2)
    .build();
```
