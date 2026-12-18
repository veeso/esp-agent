# Crates

`esp-agent` is the facade for the runtime's layer crates. It always exposes
embeddings and the `Agent` factory. Stored-text search comes with the `search` feature, which is on by
default. Enable the `turns` feature to add conversation and command
recognition (`turns` also enables the `entity-resolution` feature for [resolving entities](entity-resolution.md)), the `classifier` feature to add [classification and routing](classification.md), the `chunker` feature to add [document splitting](chunker.md), or the `evidence` feature to add [evidence extraction](evidence.md) (it enables `search`), through the same dependency.

Choose the layer crates directly if you want to assemble a smaller set of
capabilities. Use `esp-agent-model` for embeddings, add `esp-agent-ranking` to rank
your own candidates with the shared `Query`, add `esp-agent-entity-resolution` to resolve informal references to your own entity IDs,
add `esp-agent-retrieval`
to search stored texts, add `esp-agent-turns` to recognize commands and
keep context between turns, add `esp-agent-classifier` to rank labels by
meaning, add `esp-agent-chunker` to split documents into passages, or add
`esp-agent-evidence` to extract verbatim evidence from search hits. Retrieval,
entity resolution, and the classifier depend on ranking. Evidence depends on ranking and retrieval. Turns depends on entity
resolution and ranking. All these layers depend on the model layer. They can be
used independently or together. A corpus's search payload and a
conversation's action type can be chosen independently.

| Crate                         | What it holds                                                                                                                                                                                                                          | Depend on it directly when                                    |
| ----------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| `esp-agent`                   | The `Agent` factory, the `model`, `ranking`, `search`, `chunker`, `classifier`, `entity_resolution`, `evidence`, and `turns` modules, and the crate guide. See [Feature flags](#feature-flags) for which modules each feature enables. | Use the layers through one dependency                         |
| `esp-agent-model`             | `Model`, `Encoding`, `Embedder`, the WordPiece tokenizer, `Scratch`, `model!`                                                                                                                                                          | The firmware only embeds text                                 |
| `esp-agent-chunker`           | `Chunker`, `ChunkConfig`, `Passage`, `Section`, and `ChunkError` for splitting documents into token-bounded passages that trace to their source                                                                                        | Split text into passages without a document store             |
| `esp-agent-classifier`        | `SemanticClassifier`, `RankedLabel`, `MatchPolicy`, and `ClassifierLimits` for classification, routing, and decisions                                                                                                                  | Add classification and routing without search or turns        |
| `esp-agent-entity-resolution` | `EntityCatalog`, `EntityResolver`, `ResolveScope`, `TargetCatalog`, and `TargetLookup`: catalogs of your entities and the resolution of informal references to their IDs                                                               | Resolve references to your own IDs without conversation turns |
| `esp-agent-evidence`          | `EvidenceExtractor`, `EvidenceLimits`, `Evidence`, and `EvidenceSpan` for verbatim, attributed evidence from search hits, with prerequisites and negations kept                                                                        | Extract evidence from the hits of your own search             |
| `esp-agent-ranking`           | `Ranking`, `Query`, `Index`, `LexicalIndex`, `HybridIndex`, and `SearchError`: the ranking that search, classification, and turns share                                                                                                | Rank your own candidates with the shared `Query`              |
| `esp-agent-retrieval`         | `Corpus` and `TextHit` for stored-text search                                                                                                                                                                                          | Add stored-text search                                        |
| `esp-agent-turns`             | `Conversation`, vocabularies, `targets!`, `target!`, and `vocabulary!`                                                                                                                                                                 | Add command recognition and conversation context              |
| `esp-agent-model-macros`      | The build-time helper of `model!`                                                                                                                                                                                                      | Never: use `model!` through a layer                           |
| `esp-agent-turns-macros`      | Build-time helpers for the turn macros and the `TurnCommands` derive                                                                                                                                                                   | Never: use the macros through a layer                         |
| `esp-agent-patterns`          | The command pattern rules shared by the turn crates                                                                                                                                                                                    | Never: it is internal                                         |
| `esp-agent-pack`              | The model compiler and the `esp-agent-pack` command                                                                                                                                                                                    | Install it to pack a [model image](partitions.md)             |

Firmware owns the action handler. It checks the requested action, target,
and arguments against application policy and device state before using its
drivers to act. A similarity score measures how closely text matches and
serves as input to recognition. Authorization is a firmware decision.

## Creating components

An `Agent` holds one configured model and creates independent components from it.
It is a small `Copy` value, so firmware can keep it in a `static` next to the model.
Construction allocates nothing.

```rust
use esp_agent::{Agent, Model, Query, model};

static MODEL: Model = model!("model");
static AGENT: Agent = Agent::new(MODEL);

let mut manual = AGENT.corpus();
manual.insert("The motor stops above 90 degrees.", 42_u16);
let hits = manual.search(Query::new("Why did the motor stop?"), 3)?;
```

| Factory method                   | Feature             | Direct constructor                                           |
| -------------------------------- | ------------------- | ------------------------------------------------------------ |
| `agent.corpus()`                 | `search`            | `Corpus::new`, `Corpus::with_capacity`                       |
| `agent.classifier()`             | `classifier`        | `SemanticClassifier::new`, `SemanticClassifier::with_limits` |
| `agent.entity_resolver(catalog)` | `entity-resolution` | `EntityResolver::new`, `EntityResolver::with_limits`         |
| `agent.conversation()`           | `turns`             | `Conversation::new`                                          |
| `agent.conversation_builder()`   | `turns`             | `Conversation::builder`                                      |
| `agent.chunker(config)`          | `chunker`           | `Chunker::new`                                               |
| `agent.evidence_extractor()`     | `evidence`          | `EvidenceExtractor::new`, `EvidenceExtractor::with_settings` |

Both paths return the same type. To reserve space for `n` texts, pass a copy of the
embedder to `Corpus::<u16>::with_capacity(*agent.embedder(), n)`. To set classifier
limits, pass a reference to
`SemanticClassifier::<u16>::with_limits(agent.embedder(), limits)`.
Each component keeps its own settings and can outlive the agent. All components
share the same model data in flash.

The `ranking` module has no factory method, because it holds only types that the
components and the queries use. The agent does not route requests or keep memory.
Your firmware decides how to combine the components and when to run them.

## Feature flags

Each factory method exists with the feature of its capability. Embedding, the `Agent`,
`Model`, `EmbedderConfig`, and `model!` need no feature.

| Feature             | What it enables                                                                                                                                                 | Default |
| ------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------- |
| `chunker`           | The `chunker` module and `agent.chunker(config)`: `Chunker`, `ChunkConfig`, `Passage`, `Section`, and `ChunkError`                                              |         |
| `classifier`        | The `classifier` module and `agent.classifier()`: `SemanticClassifier`, `RankedLabel`, `MatchPolicy`, and its limits                                            |         |
| `entity-resolution` | The `entity_resolution` module and `agent.entity_resolver(catalog)`: `EntityCatalog`, `EntityResolver`, `ResolveScope`, and `TargetCatalog`. `turns` enables it |         |
| `evidence`          | The `evidence` module and `agent.evidence_extractor()`: `EvidenceExtractor`, `EvidenceLimits`, `Evidence`, and `EvidenceSpan`. It enables `search`              |         |
| `f16`               | Pooling of model tables stored as `f16` weights                                                                                                                 |         |
| `int8`              | Pooling of model tables stored as 8-bit codes                                                                                                                   |         |
| `ranking`           | The `ranking` module and the root `Query` and `Ranking`. `search`, `classifier`, `entity-resolution`, and `turns` enable it                                     |         |
| `search`            | The `search` module and `agent.corpus()`: `Corpus`, `TextHit`, and their search methods                                                                         | Yes     |
| `turns`             | The `turns` module, `agent.conversation()`, and `agent.conversation_builder()`: conversations and macros                                                        |         |

## Choosing a configuration

The model layer and the `Agent` are always available, with embedding. A layer whose
feature is off is not compiled, and neither is its factory method. Pick the setting that matches what the firmware does:

| Configuration          | Cargo setting                                                                                 | Exposes                                      |
| ---------------------- | --------------------------------------------------------------------------------------------- | -------------------------------------------- |
| default                | `esp-agent = "0.9"`                                                                           | model, ranking, and search                   |
| minimal                | `esp-agent = { version = "0.9", default-features = false }`                                   | model                                        |
| ranking only           | `esp-agent = { version = "0.9", default-features = false, features = ["ranking"] }`           | model and ranking                            |
| turns only             | `esp-agent = { version = "0.9", default-features = false, features = ["turns"] }`             | model, ranking, entity resolution, and turns |
| entity resolution only | `esp-agent = { version = "0.9", default-features = false, features = ["entity-resolution"] }` | model, ranking, and entity resolution        |
| chunker only           | `esp-agent = { version = "0.9", default-features = false, features = ["chunker"] }`           | model and chunker                            |
| evidence only          | `esp-agent = { version = "0.9", default-features = false, features = ["evidence"] }`          | model, ranking, search, and evidence         |
| classifier only        | `esp-agent = { version = "0.9", default-features = false, features = ["classifier"] }`        | model, ranking, and classifier               |
| combined               | `esp-agent = { version = "0.9", features = ["chunker", "classifier", "evidence", "turns"] }`  | every module                                 |

The [home assistant](turns.md#example-with-the-home-assistant) leaves search out
and enables `int8` for its µSEM model.

```toml
[dependencies]
esp-agent = { version = "0.9", default-features = false, features = ["int8", "turns"] }
```

## Table encodings

A model's table holds `f32` weights, which every build reads. The `f16` and
`int8` features add no layer, only the pooling of smaller tables, so they
combine with any configuration above. This firmware only embeds text, from a
table of 8-bit codes:

```toml
[dependencies]
esp-agent = { version = "0.9", default-features = false, features = ["int8"] }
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

The layer crates do not depend on the facade, so `Agent` is not available to firmware that
uses them directly. Such firmware calls the constructors of the layers.

Add the following
dependencies to the firmware manifest. The `int8` feature of `esp-agent-model`
lets the firmware embed an INT8 table, which the µSEM models use. Enable `f16`
instead for an F16 table.

```toml
[dependencies]
esp-agent-model = { version = "0.9", features = ["int8"] }
esp-agent-turns = "0.9"
```

```rust
use esp_agent_model::{Model, model};
use esp_agent_turns::{Conversation, Embedder};

static USEM: Model = model!("model", encoding = "int8-row");

enum Action { TurnOn, TurnOff }

let conversation: Conversation<Action, u32> = Conversation::builder(Embedder::new(USEM))
    .context(2)
    .build();
```
