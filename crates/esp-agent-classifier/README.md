# esp-agent-classifier

Semantic classification and routing for bare-metal ESP32 chips.
`esp-agent-classifier` ranks firmware-defined labels by meaning. Give each
label a few example phrases. The classifier embeds each phrase once with a
static embedding model. For each query, it returns the closest labels and
their scores.

It is a layer of [`esp-agent`](https://crates.io/crates/esp-agent), which
re-exports everything here with its opt-in `classifier` feature, and it builds
on `esp-agent-model` only. Depend on it directly when firmware needs to
classify text or route requests but has no document store and no conversation.
Read the [documentation website](https://esp-agent.veeso.dev) for guides.

## Usage

With this repository checked out next to your firmware crate, add the following
dependencies to the firmware manifest. No library feature flags are required.

```toml
[dependencies]
esp-agent-model = { path = "../esp-agent/crates/esp-agent-model" }
esp-agent-classifier = { path = "../esp-agent/crates/esp-agent-classifier" }
```

```rust
use esp_agent_classifier::SemanticClassifier;
use esp_agent_model::{Embedder, Model, model};

static POTION: Model = model!("model");

#[derive(Clone, PartialEq, Eq)]
enum Fault {
    Mechanical,
    Electrical,
}

let embedder = Embedder::new(POTION);
let mut classifier = SemanticClassifier::new(&embedder);
classifier.add_examples(Fault::Mechanical, &["motor noise", "bearing vibration"])?;
classifier.add_examples(Fault::Electrical, &["short circuit", "voltage drop"])?;
let ranked = classifier.classify("The bearing is making a strange noise", 2);
// ranked[0].label is the candidate route, not a safety decision.
```

A label ranks by its best example, so adding more phrases never lowers its
score. Classification is prototype-based: it has no trained head and does not
guarantee zero-shot generalization.

## License

Licensed under the [Apache License 2.0](LICENSE).
