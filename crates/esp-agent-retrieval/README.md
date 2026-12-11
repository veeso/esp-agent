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
esp-agent-model = "0.7"
esp-agent-retrieval = "0.7"
```

```rust
use esp_agent_model::{Embedder, Model, model};
use esp_agent_retrieval::{Agent, Knowledge};

static POTION: Model = model!("model");

let mut knowledge = Knowledge::new(Embedder::new(POTION));
knowledge.insert("The thermostat lowers the heating to 17 degrees at night.", 1);
knowledge.insert("A watchdog reset in the log means the main task stopped responding.", 2);
let agent = Agent::new(POTION, &knowledge).expect("the store is embedded with POTION");
let best = agent.search("What does a watchdog reset mean?", 1);
```

`Agent::new` fails with `AgentError::ModelMismatch` when the store was embedded
with another model. Any number of agents can borrow the same store.

To search without allocating in a firmware loop, keep one `Scratch` and one
hits vector and pass them to `search_with`:

```rust
use esp_agent_model::Scratch;

let mut scratch = Scratch::new();
let mut hits = Vec::with_capacity(3);
agent.search_with("What does a watchdog reset mean?", 3, &mut scratch, &mut hits);
```

## License

Licensed under the [Apache License 2.0](LICENSE).
