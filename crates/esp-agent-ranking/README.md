# esp-agent-ranking

Shared ranking for bare-metal ESP32 chips. `esp-agent-ranking` holds the pieces
that text search, label classification, and command turns share: one `Query`
that borrows the text of a request, a reusable `Ranking`, a strict filter, and a
soft hint.

It is the ranking layer of [`esp-agent`](https://crates.io/crates/esp-agent),
which re-exports everything here as `esp_agent::ranking` and enables it with the
`search`, `classifier`, and `turns` features. It builds on `esp-agent-model`.
Depend on it directly when firmware ranks its own candidates. Read the
[documentation website](https://esp-agent.veeso.dev) for guides.

## Usage

Add the following dependencies to the firmware manifest. No library feature
flags are required.

```toml
[dependencies]
esp-agent-model = "0.10"
esp-agent-ranking = "0.10"
```

```rust
use esp_agent_ranking::{Query, Ranking};

let hybrid = Ranking::hybrid(0.7);
let query = Query::<u16>::new("Motor error E42")
    .with_ranking(hybrid)
    .filter(|code: &u16| *code != 43)
    .hint(|code| *code == 42);
```

A `Ranking` is `Copy` and defaults to `Ranking::semantic()`. A filter removes
candidates before a winner is chosen, and a hint orders the candidates that
remain. A misconfigured ranking returns a `SearchError` before anything is
scored.

## License

Apache-2.0.
