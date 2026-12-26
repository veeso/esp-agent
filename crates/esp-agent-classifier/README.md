# esp-agent-classifier

Semantic classification and routing for bare-metal ESP32 chips.
`esp-agent-classifier` ranks firmware-defined labels by meaning. Give each
label a few example phrases. The classifier embeds each phrase once with a
static embedding model. For each query, it returns the closest labels and
their scores.

It is a layer of [`esp-agent`](https://crates.io/crates/esp-agent), which
re-exports everything here with its opt-in `classifier` feature, and it builds
on `esp-agent-model` and `esp-agent-ranking`. Depend on it directly when firmware needs to
classify text or route requests but has no document store and no conversation.
Read the [documentation website](https://esp-agent.veeso.dev) for guides.

## Usage

Add the following
dependencies to the firmware manifest. No library feature flags are required.

```toml
[dependencies]
esp-agent-classifier = "0.10"
esp-agent-model = "0.10"
esp-agent-ranking = "0.10"
```

```rust
use esp_agent_classifier::SemanticClassifier;
use esp_agent_model::{Embedder, Model, model};
use esp_agent_ranking::Query;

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
let ranked = classifier.classify(Query::new("The bearing is making a strange noise"), 2)?;
// ranked[0].label is the candidate route, not a safety decision.
```

When firmware needs a decision, `decide` applies a policy to the ranking: the
query matches one label, is ambiguous between close labels, or is unknown.

```rust
use esp_agent_classifier::{MatchDecision, MatchPolicy};

match classifier.decide(Query::new("turn on the pump"), &MatchPolicy::default())? {
    MatchDecision::Matched(route, evidence) => { /* act on route.label */ }
    MatchDecision::Ambiguous(routes, evidence) => { /* ask which one was meant */ }
    MatchDecision::Unknown(reason, evidence) => { /* say it is not supported */ }
}
```

`classify` takes the same `Query` as search and turns, so a filter, a hint, and a
lexical or hybrid ranking work here too. `decide` ranks by meaning only.

The default thresholds are starting points measured with potion-2M. Measure
them again for another model.

A label ranks by its best example, so adding more phrases never lowers its
score. Classification is prototype-based: it has no trained head and does not
guarantee zero-shot generalization.

## License

Licensed under the [Apache License 2.0](LICENSE).
