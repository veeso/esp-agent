# Crates

`esp-agent` is the facade for the runtime's layer crates. It always exposes
embeddings and stored-text search. Enable the `turns` feature to add
conversation and command recognition through the same dependency.

Choose the layer crates directly if you want to assemble a smaller set of
capabilities. Use `esp-agent-model` for embeddings, add `esp-agent-retrieval`
to search stored texts, or add `esp-agent-turns` to recognize commands and
keep context between turns. Both retrieval and turns depend on the model
layer and can be used independently or together. An agent's search payload
and a conversation's action type can be chosen independently.

| Crate                    | What it holds                                                                    | Depend on it directly when                        |
| ------------------------ | -------------------------------------------------------------------------------- | ------------------------------------------------- |
| `esp-agent`              | Re-exports of the layers and the crate guide, with turns behind `turns`          | Use the layers through one dependency             |
| `esp-agent-model`        | `Model`, `Embedder`, the WordPiece tokenizer, `Scratch`, `model!`                | The firmware only embeds text                     |
| `esp-agent-retrieval`    | `Index`, `Knowledge`, and `Agent` for prompt search                              | Add stored-text search                            |
| `esp-agent-turns`        | `Conversation`, catalogs, vocabularies, `targets!`, `target!`, and `vocabulary!` | Add command recognition and conversation context  |
| `esp-agent-model-macros` | The build-time helper of `model!`                                                | Never: use `model!` through a layer               |
| `esp-agent-turns-macros` | Build-time helpers for the turn macros and the `TurnCommands` derive             | Never: use the macros through a layer             |
| `esp-agent-patterns`     | The command pattern rules shared by the turn crates                              | Never: it is internal                             |
| `esp-agent-pack`         | The model compiler and the `esp-agent-pack` command                              | Install it to pack a [model image](partitions.md) |

Firmware owns the action handler. It checks the requested action, target,
and arguments against application policy and device state before using its
drivers to act. A similarity score measures how closely text matches and
serves as input to recognition. Authorization is a firmware decision.

## Feature flags

| Feature | What it enables                                                                           | Default |
| ------- | ----------------------------------------------------------------------------------------- | ------- |
| `turns` | Re-exports `esp-agent-turns`: `Conversation`, catalogs, vocabularies, and the turn macros |         |

Enable it in the firmware manifest to hold conversations through the facade:

```toml
[dependencies]
esp-agent = { path = "../esp-agent/crates/esp-agent", features = ["turns"] }
```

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
