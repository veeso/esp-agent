# esp-agent-evidence

Verbatim evidence extraction for bare-metal ESP32 chips. `esp-agent-evidence` turns the hits
of a search into short, attributed evidence: the sentences that answer a question, with the
prerequisites and negations they depend on, and the byte ranges that locate them in their
source. If no complete span can be returned, the extractor abstains.

It is a layer of [`esp-agent`](https://crates.io/crates/esp-agent), which re-exports
everything here with its `evidence` feature, and it builds on `esp-agent-model`,
`esp-agent-ranking`, and `esp-agent-retrieval`. Depend on it directly when firmware needs
evidence but nothing else of the facade. Read the
[documentation website](https://esp-agent.veeso.dev) for guides.

## Usage

Add the following dependencies to the firmware manifest. No library feature flags are
required.

```toml
[dependencies]
esp-agent-evidence = "0.10"
esp-agent-model = "0.10"
esp-agent-ranking = "0.10"
esp-agent-retrieval = "0.10"
```

A search hit leads to its evidence like this:

```rust
use esp_agent_evidence::{EvidenceExtractor, EvidenceLimits};
use esp_agent_ranking::Query;

let extractor = EvidenceExtractor::new(&embedder);
let question = "When does the motor shut down?";
let candidates = corpus.search(Query::new(question), 3)?;
let evidence = extractor.extract(question, &candidates, EvidenceLimits::new(2, 256))?;
if evidence.is_truncated() {
    // Report omissions, even if no evidence was returned.
}
if evidence.is_abstention() {
    // No evidence was returned.
}
```

Each span is a verbatim slice of one hit with its byte range, its corpus index, its payload,
and its score. Keep instructions with their prerequisites and negations when you index or
select passages. The extractor cannot detect missing context when the instruction looks
self-contained. `Evidence::omitted` reports what the limits left out.

## License

Licensed under the [Apache License 2.0](LICENSE).
