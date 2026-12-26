# esp-agent-corpus-packer

Packs documents into a read-only corpus artifact for
[`esp-agent`](https://crates.io/crates/esp-agent). The packer runs on the build
machine: it splits each document into passages, embeds them with the model of
the firmware, builds an optional lexical index, and writes one versioned file.
Firmware keeps the file in flash and searches it without chunking, embedding,
or indexing a passage on the chip.

## Usage

Add the crate to the `build-dependencies` of the firmware, never to its
`dependencies`:

```toml
[build-dependencies]
esp-agent-corpus-packer = "0.10"
```

Pack the documents and write the artifact that the firmware includes:

```rust
use std::path::Path;

use esp_agent_corpus_packer::{CorpusPackerConfig, SourceDocument, pack_corpus};

let manual = std::fs::read_to_string("manual.md")?;
let documents = [SourceDocument { name: "manual.md", text: &manual }];
let bytes = pack_corpus(Path::new("model"), &documents, &CorpusPackerConfig::default())?;
std::fs::write("manual.espcorpus", bytes)?;
```

`CorpusPackerConfig` selects the model encoding, the embedder settings, the
chunking strategy, and the lexical index. Read the
[documentation website](https://esp-agent.veeso.dev) for the guide.

## License

Licensed under the [Apache License 2.0](LICENSE).
