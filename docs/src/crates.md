# Crates

`esp-agent` is split into crates by layer. Firmware usually depends on
`esp-agent` alone, which re-exports every layer it enables. A firmware that needs only one
layer can depend on that crate and on `esp-agent-model` instead.

| Crate                    | What it holds                                                                    | Depend on it directly when                        |
| ------------------------ | -------------------------------------------------------------------------------- | ------------------------------------------------- |
| `esp-agent`              | Re-exports of the layers and the crate guide, with turns behind `turns`          | Almost always: it is the default dependency       |
| `esp-agent-model`        | `Model`, `Embedder`, the WordPiece tokenizer, `Scratch`, `model!`                | The firmware only embeds text                     |
| `esp-agent-retrieval`    | `Index`, `Knowledge`, and `Agent` for prompt search                              | The firmware searches texts but runs no commands  |
| `esp-agent-turns`        | `Conversation`, catalogs, vocabularies, `targets!`, `target!`, and `vocabulary!` | The firmware runs commands but searches no texts  |
| `esp-agent-model-macros` | The build-time helper of `model!`                                                | Never: use `model!` through a layer               |
| `esp-agent-turns-macros` | Build-time helpers for the turn macros and the `TurnCommands` derive             | Never: use the macros through a layer             |
| `esp-agent-patterns`     | The command pattern rules shared by the turn crates                              | Never: it is internal                             |
| `esp-agent-pack`         | The model compiler and the `esp-agent-pack` command                              | Install it to pack a [model image](partitions.md) |

`esp-agent-retrieval` and `esp-agent-turns` both build on `esp-agent-model` and
never on each other. An `Agent` and a `Conversation` can run side by side in one
firmware: the payload type of a knowledge store and the action type of a
conversation are independent.

## Feature flags

The `esp-agent` facade always re-exports the model and retrieval layers. The
turn layer is optional, so firmware that only searches texts does not compile
it.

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
