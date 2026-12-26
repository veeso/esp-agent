# esp-agent-retrieval

On-device semantic search for bare-metal ESP32 chips. `esp-agent-retrieval`
stores texts with a payload each, embeds them with a static embedding model,
and searches them for the stored texts closest in meaning to a query.

It is the retrieval layer of [`esp-agent`](https://crates.io/crates/esp-agent),
which re-exports everything here with its default `search` feature, and it builds on
`esp-agent-model` and `esp-agent-ranking`. Depend on it
directly when firmware needs search but no conversation turns. Read the
[documentation website](https://esp-agent.veeso.dev) for guides.

## Usage

Add the following
dependencies to the firmware manifest. No library feature flags are required.

```toml
[dependencies]
esp-agent-model = "0.10"
esp-agent-ranking = "0.10"
esp-agent-retrieval = "0.10"
```

```rust
use esp_agent_model::{Embedder, Model, model};
use esp_agent_ranking::Query;
use esp_agent_retrieval::Corpus;

static POTION: Model = model!("model");

let mut corpus = Corpus::new(Embedder::new(POTION));
corpus.insert("The thermostat lowers the heating to 17 degrees at night.", 1);
corpus.insert("A watchdog reset in the log means the main task stopped responding.", 2);
let best = corpus.search(Query::new("What does a watchdog reset mean?"), 1).expect("a semantic search cannot fail");
```

For allocation-free search in a firmware loop, call `search_into` with a warm
`Scratch`, a warm `LexicalScratch`, and a hits vector that has room for `top_k` hits.

```rust
use esp_agent_model::Scratch;
use esp_agent_ranking::{LexicalScratch, Query};

let mut scratch = Scratch::new();
let mut lexical = LexicalScratch::new();
let mut hits = Vec::with_capacity(3);
corpus
    .search_into(
        Query::new("What does a watchdog reset mean?"),
        3,
        &mut scratch,
        &mut lexical,
        &mut hits,
    )
    .expect("a semantic search cannot fail");
```

## Filter by device context

The filter excludes passages for other revisions before ranking. A missing
revision returns no hits. A hint puts preferred eligible passages first.
Within each group, hits rank by descending cosine similarity and ties keep
insertion order. Using the same `POTION` model as above, look up the reset
instructions for revision 2 and check what happens for revision 3.

```rust
struct Manual {
    revision: u8,
    error: u16,
}

let mut manuals = Corpus::new(Embedder::new(POTION));
manuals.insert("Press Reset.", Manual { revision: 1, error: 7 });
manuals.insert("Hold Reset.", Manual { revision: 2, error: 7 });
manuals.insert("Check the cable.", Manual { revision: 2, error: 9 });
let lookup = |revision| {
    manuals.search(Query::new("Reset").filter(|m: &Manual| m.revision == revision), 1).expect("a semantic search cannot fail")
};
assert_eq!(lookup(2)[0].text, "Hold Reset.");
assert!(lookup(3).is_empty());
```

## Combine exact terms with meaning

Embeddings can rank `E43` above `E42` for a question about `E42`, because a
model knows little about codes. Build the corpus with a lexical index, which
keeps codes, numbers, and units whole, and search with a hybrid ranking. The
semantic and the lexical candidates are fused, filters apply to both, and every
hit reports the rank and score for each branch that kept it. Semantic search
stays the default.

```rust
use esp_agent_ranking::{LexicalConfig, LexicalIndex, Ranking};

let mut manual = Corpus::new(Embedder::new(POTION)).with_lexical_index(LexicalConfig::default());
manual.insert("Error E43 indicates excessive water temperature.", 43);
manual.insert("Error E42 indicates excessive motor temperature.", 42);
let bytes = manual.lexical_index().map(LexicalIndex::heap_size);
let hits = manual.search(
    Query::new("What should I do when I get error E42?").with_ranking(Ranking::hybrid(0.7)),
    2,
)?;
assert_eq!(*hits[0].payload, 42);
```

See [Search](https://esp-agent.veeso.dev/search.html#hybrid-search) for fusion, filters, and how to size the index.

## Load a packed corpus

A corpus artifact that `esp-agent-corpus-packer` wrote on the host holds the
passages, their vectors, and the lexical index. `PackedCorpus::from_bytes`
validates it once and refers to its vectors and text in place, at any
alignment. The bytes can stay in flash; the metadata tables and query buffers
still need heap space. The `pack_corpus!` macro of
`esp-agent` and the `esp-agent-corpus-packer` host library write the artifact, and the
[Packed Knowledge guide](https://esp-agent.veeso.dev/packed-corpus.html) shows how.

```rust
use esp_agent_retrieval::PackedCorpus;

let corpus = PackedCorpus::from_bytes(Embedder::new(POTION), include_bytes!("manual.espcorpus"))?;
let passages = corpus.len();
let first = corpus.text(0);
```

## License

Licensed under the [Apache License 2.0](LICENSE).
