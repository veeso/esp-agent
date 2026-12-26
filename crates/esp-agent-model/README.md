# esp-agent-model

Static embedding models for bare-metal ESP32 chips. `esp-agent-model` opens a
Model2Vec-style model, tokenizes text with a `no_std` BERT WordPiece
tokenizer, and turns it into vectors on the chip.

It is the model layer of [`esp-agent`](https://crates.io/crates/esp-agent):
the search and conversation crates build on it, and `esp-agent` re-exports
everything here. Depend on it directly when firmware only needs embeddings.
Read the [documentation website](https://esp-agent.veeso.dev) for guides.

## Usage

Add the following
dependency to the firmware manifest. No library feature flags are required for
`f32` models.

```toml
[dependencies]
esp-agent-model = "0.10"
```

```rust
use esp_agent_model::{Embedder, Model, model};

static POTION: Model = model!("model");

let mut embedder = Embedder::new(POTION);
embedder.config_mut().max_length = 128;
let vector = embedder.embed("Replace the pump bearing when vibration rises above 7 millimeters per second.");
```

`model!` embeds the `tokenizer.json` and `model.safetensors` of a folder in the
firmware. `Model::from_bytes` loads an image that the `esp-agent-pack` command
wrote, for example from a flash partition.

## Smaller tables

The `f16` and `int8` features, both off by default, add the pooling of tables
stored as `f16` weights or 8-bit codes:

```toml
[dependencies]
esp-agent-model = { version = "0.10", features = ["int8"] }
```

```rust
static SMALL: Model = model!("model", encoding = "int8-row");
```

The encodings are `f32`, `f16`, `int8-table` (one scale for the table), and
`int8-row` (one scale per row). `esp-agent-pack --encoding` writes images of the
same encodings.

## Credits

The tokenizer, the embedder, and the idea of running static embedding models on
bare metal come from
[`static-models-bm`](https://github.com/qdrant-labs/static-models-bm) by
[qdrant-labs](https://github.com/qdrant-labs), created by
[AstraBert](https://github.com/AstraBert).

## License

Licensed under the [Apache License 2.0](LICENSE).
