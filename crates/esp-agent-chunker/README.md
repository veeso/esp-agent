# esp-agent-chunker

Split documents into traceable, token-bounded passages for bare-metal ESP32 chips.
`esp-agent-chunker` cuts a text into passages that firmware can index. Every
passage is an exact slice of the source, with its document ID, position, byte
range, and an optional section tag. Each one fits a token budget that is counted
with the tokenizer of a static embedding model, unknown words included.

It is a layer of [`esp-agent`](https://crates.io/crates/esp-agent), which
re-exports everything here with its opt-in `chunker` feature, and it builds on
`esp-agent-model` only. Depend on it directly when firmware needs to split text
but has no document store. Read the [documentation website](https://esp-agent.veeso.dev)
for guides.

## Usage

Add the following dependencies to the firmware manifest. No library feature
flags are required.

```toml
[dependencies]
esp-agent-model = "0.10"
esp-agent-chunker = "0.10"
```

```rust
use esp_agent_chunker::{ChunkConfig, Chunker};
use esp_agent_model::{Embedder, Model, model};

static POTION: Model = model!("model");

let embedder = Embedder::new(POTION);
let config = ChunkConfig::Recursive {
    min_tokens: 16,
    max_tokens: 96,
    overlap_tokens: 8,
    separators: &["\n\n", "\n", " "],
};
let chunker = Chunker::new(&embedder, config)?;
let text = "Device log\nTemperature sensor connected.\n";
for passage in chunker.split(1, text)? {
    assert_eq!(passage.text, &text[passage.metadata.range]);
}
```

`ChunkConfig::Semantic` cuts where the topic changes instead of at separators.
`max_tokens` is a hard limit that includes the overlap, and `min_tokens` is a
preference. `Chunker::split_sections` splits sections you identified and never
crosses one.

## License

Licensed under the [Apache License 2.0](LICENSE).
