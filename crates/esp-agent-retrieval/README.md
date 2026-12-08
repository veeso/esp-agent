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

With this repository checked out next to your firmware crate, add the following
dependencies to the firmware manifest. No library feature flags are required.

```toml
[dependencies]
esp-agent-model = { path = "../esp-agent/crates/esp-agent-model" }
esp-agent-retrieval = { path = "../esp-agent/crates/esp-agent-retrieval" }
```

```rust
use esp_agent_model::{Embedder, Model, model};
use esp_agent_retrieval::{Agent, Knowledge};

static POTION: Model = model!("model");

let mut knowledge = Knowledge::new(Embedder::new(POTION));
knowledge.insert("Paris is the capital of France.", 1);
knowledge.insert("Water boils at 100 degrees Celsius.", 2);
let agent = Agent::new(POTION, &knowledge).expect("the store is embedded with POTION");
let best = agent.search("Which city is France's capital?", 1);
```

`Agent::new` fails with `AgentError::ModelMismatch` when the store was embedded
with another model. Any number of agents can borrow the same store.

To search without allocating in a firmware loop, keep one `Scratch` and one
hits vector and pass them to `search_with`:

```rust
use esp_agent_model::Scratch;

let mut scratch = Scratch::new();
let mut hits = Vec::with_capacity(3);
agent.search_with("Which city is France's capital?", 3, &mut scratch, &mut hits);
```

## License

Licensed under the [Apache License 2.0](LICENSE).
