# Crates

`esp-agent` is the facade for the runtime's layer crates. It always exposes
embeddings. Stored-text search comes with the `search` feature, which is on by
default. Enable the `turns` feature to add conversation and command
recognition, the `classifier` feature to add [classification and routing](classification.md), or the `chunker` feature to add [document splitting](chunker.md), through the same dependency.

Choose the layer crates directly if you want to assemble a smaller set of
capabilities. Use `esp-agent-model` for embeddings, add `esp-agent-retrieval`
to search stored texts, add `esp-agent-turns` to recognize commands and
keep context between turns, add `esp-agent-classifier` to rank labels by
meaning, or add `esp-agent-chunker` to split documents into passages. Retrieval,
turns, the chunker, and the classifier depend on the model layer and
can be used independently or together. An agent's search payload and a
conversation's action type can be chosen independently.

| Crate                    | What it holds                                                                                                                                                                                                 | Depend on it directly when                             |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| `esp-agent`              | The `model`, `search`, `chunker`, `classifier`, and `turns` modules and the crate guide, with search behind `search`, turns behind `turns`, chunking behind `chunker`, and classification behind `classifier` | Use the layers through one dependency                  |
| `esp-agent-model`        | `Model`, `Encoding`, `Embedder`, the WordPiece tokenizer, `Scratch`, `model!`                                                                                                                                 | The firmware only embeds text                          |
| `esp-agent-chunker`      | `Chunker`, `ChunkConfig`, `Passage`, `Section`, and `ChunkError` for splitting documents into token-bounded passages that trace to their source                                                               | Split text into passages without a document store      |
| `esp-agent-classifier`   | `SemanticClassifier`, `ClassifiedResult`, `MatchPolicy`, and `ClassifierLimits` for classification, routing, and decisions                                                                                    | Add classification and routing without search or turns |
| `esp-agent-retrieval`    | `Index`, `Knowledge`, and `Agent` for stored-text search                                                                                                                                                      | Add stored-text search                                 |
| `esp-agent-turns`        | `Conversation`, catalogs, vocabularies, `targets!`, `target!`, and `vocabulary!`                                                                                                                              | Add command recognition and conversation context       |
| `esp-agent-model-macros` | The build-time helper of `model!`                                                                                                                                                                             | Never: use `model!` through a layer                    |
| `esp-agent-turns-macros` | Build-time helpers for the turn macros and the `TurnCommands` derive                                                                                                                                          | Never: use the macros through a layer                  |
| `esp-agent-patterns`     | The command pattern rules shared by the turn crates                                                                                                                                                           | Never: it is internal                                  |
| `esp-agent-pack`         | The model compiler and the `esp-agent-pack` command                                                                                                                                                           | Install it to pack a [model image](partitions.md)      |

Firmware owns the action handler. It checks the requested action, target,
and arguments against application policy and device state before using its
drivers to act. A similarity score measures how closely text matches and
serves as input to recognition. Authorization is a firmware decision.

## Feature flags

| Feature      | What it enables                                                                                  | Default |
| ------------ | ------------------------------------------------------------------------------------------------ | ------- |
| `chunker`    | The `chunker` module: `Chunker`, `ChunkConfig`, `Passage`, `Section`, and `ChunkError`           |         |
| `classifier` | The `classifier` module: `SemanticClassifier`, `ClassifiedResult`, `MatchPolicy`, and its limits |         |
| `f16`        | Pooling of model tables stored as `f16` weights                                                  |         |
| `int8`       | Pooling of model tables stored as 8-bit codes                                                    |         |
| `search`     | The `search` module: `Knowledge`, `Index`, `Agent`, and their search methods                     | Yes     |
| `turns`      | The `turns` module: `Conversation`, catalogs, vocabularies, and the turn macros                  |         |

## Choosing a configuration

The model layer is always available. A layer whose feature is off is not
compiled. Pick the setting that matches what the firmware does:

| Configuration   | Cargo setting                                                                          | Exposes                                       |
| --------------- | -------------------------------------------------------------------------------------- | --------------------------------------------- |
| default         | `esp-agent = "0.8"`                                                                    | model and search                              |
| minimal         | `esp-agent = { version = "0.8", default-features = false }`                            | model                                         |
| turns only      | `esp-agent = { version = "0.8", default-features = false, features = ["turns"] }`      | model and turns                               |
| chunker only    | `esp-agent = { version = "0.8", default-features = false, features = ["chunker"] }`    | model and chunker                             |
| classifier only | `esp-agent = { version = "0.8", default-features = false, features = ["classifier"] }` | model and classifier                          |
| combined        | `esp-agent = { version = "0.8", features = ["chunker", "classifier", "turns"] }`       | model, search, turns, classifier, and chunker |

The [home assistant](turns.md#example-with-the-home-assistant) leaves search out
and enables `int8` for its µSEM model.

```toml
[dependencies]
esp-agent = { version = "0.8", default-features = false, features = ["int8", "turns"] }
```

## Table encodings

A model's table holds `f32` weights, which every build reads. The `f16` and
`int8` features add no layer, only the pooling of smaller tables, so they
combine with any configuration above. This firmware only embeds text, from a
table of 8-bit codes:

```toml
[dependencies]
esp-agent = { version = "0.8", default-features = false, features = ["int8"] }
```

`model!` quantizes the table while the firmware compiles:

```rust
use esp_agent::model::{Model, model};

static USEM: Model = model!("model", encoding = "int8-row");
```

| Encoding       | Table bytes per weight                        | Feature |
| -------------- | --------------------------------------------- | ------- |
| `"f32"`        | 4, as the model folder stores them (default)  |         |
| `"f16"`        | 2                                             | `f16`   |
| `"int8-table"` | 1, plus one 4-byte scale                      | `int8`  |
| `"int8-row"`   | 1, plus 4 bytes of scale per vocabulary token | `int8`  |

Smaller tables lose precision, so check the results on your own texts.
For a flash partition with a smaller table, see
[Model in a Flash Partition](partitions.md).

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

Add the following
dependencies to the firmware manifest. The `int8` feature of `esp-agent-model`
lets the firmware embed an INT8 table, which the µSEM models use. Enable `f16`
instead for an F16 table.

```toml
[dependencies]
esp-agent-model = { version = "0.8", features = ["int8"] }
esp-agent-turns = "0.8"
```

```rust
use esp_agent_model::{Model, model};
use esp_agent_turns::{Conversation, Embedder};

static USEM: Model = model!("model", encoding = "int8-row");

enum Action { TurnOn, TurnOff }

let conversation: Conversation<Action> = Conversation::builder(Embedder::new(USEM))
    .context(2)
    .build();
```
