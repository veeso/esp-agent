# esp-agent-retrieval

On-device semantic search for bare-metal ESP32 chips. `esp-agent-retrieval`
stores texts with a payload each, embeds them with a static embedding model,
and searches them for the stored texts closest in meaning to a query.

It is the retrieval layer of [`esp-agent`](https://crates.io/crates/esp-agent),
which re-exports everything here with its default `search` feature, and it builds on
`esp-agent-model`. Depend on it
directly when firmware needs search but no conversation turns. Read the
[documentation website](https://esp-agent.veeso.dev) for guides.

## Usage

Add the following
dependencies to the firmware manifest. No library feature flags are required.

```toml
[dependencies]
esp-agent-model = "0.8"
esp-agent-retrieval = "0.8"
```

```rust
use esp_agent_model::{Embedder, Model, model};
use esp_agent_retrieval::{Agent, Knowledge, SearchQuery};

static POTION: Model = model!("model");

let mut knowledge = Knowledge::new(Embedder::new(POTION));
knowledge.insert("The thermostat lowers the heating to 17 degrees at night.", 1);
knowledge.insert("A watchdog reset in the log means the main task stopped responding.", 2);
let agent = Agent::new(POTION, &knowledge).expect("the store is embedded with POTION");
let best = agent.search(SearchQuery::new("What does a watchdog reset mean?", 1)).expect("a semantic search cannot fail");
```

`Agent::new` fails with `AgentError::ModelMismatch` when the store was embedded
with another model. Any number of agents can borrow the same store.

For allocation-free semantic search in a firmware loop, reuse a warm `Scratch`
and a hits vector as `scratch` and `context_hits`. For lexical and hybrid
searches, also pass a warm `LexicalScratch` as `lexical_scratch`.

```rust
use esp_agent_model::Scratch;
use esp_agent_retrieval::SearchQuery;

let mut scratch = Scratch::new();
let mut hits = Vec::with_capacity(3);
agent.search(
    SearchQuery::new("What does a watchdog reset mean?", 3)
        .scratch(&mut scratch)
        .context_hits(&mut hits),
).expect("a semantic search cannot fail");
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

let mut manuals = Knowledge::new(Embedder::new(POTION));
manuals.insert("Press Reset.", Manual { revision: 1, error: 7 });
manuals.insert("Hold Reset.", Manual { revision: 2, error: 7 });
manuals.insert("Check the cable.", Manual { revision: 2, error: 9 });
let agent = Agent::new(POTION, &manuals).unwrap();
let lookup = |revision| {
    agent.search(SearchQuery::new("Reset", 1).filter(|m: &Manual| m.revision == revision)).expect("a semantic search cannot fail")
};
assert_eq!(lookup(2)[0].text, "Hold Reset.");
assert!(lookup(3).is_empty());
```

## Combine exact terms with meaning

Embeddings can rank `E43` above `E42` for a question about `E42`, because a
model knows little about codes. Build the store with a lexical index, which
keeps codes, numbers, and units whole, and search with the hybrid strategy. The
semantic and the lexical candidates are fused, filters apply to both, and every
hit reports the rank and score for each branch that kept it. Semantic search
stays the default.

```rust
use esp_agent_retrieval::{FusionConfig, LexicalConfig, LexicalIndex, SearchStrategy};

let mut manual = Knowledge::new(Embedder::new(POTION)).with_lexical_index(LexicalConfig::default());
manual.insert("Error E43 indicates excessive water temperature.", 43);
manual.insert("Error E42 indicates excessive motor temperature.", 42);
let bytes = manual.lexical_index().map(LexicalIndex::heap_size);
let agent = Agent::new(POTION, &manual).unwrap();
let hits = agent.search(
    SearchQuery::new("What should I do when I get error E42?", 2).with_strategy(
        SearchStrategy::Hybrid(FusionConfig::Weighted { semantic_weight: 0.7 }),
    ),
)?;
assert_eq!(*hits[0].payload, 42);
```

See [Search](https://esp-agent.veeso.dev/search.html#hybrid-search) for fusion, filters, and how to size the index.

## License

Licensed under the [Apache License 2.0](LICENSE).
