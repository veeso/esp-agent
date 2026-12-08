# esp-agent-model-macros

A support crate for the `model!` macro of
`esp-agent-model`. It compiles a
model folder into the constant that `model!` turns into a `Model`, while the
firmware builds.

Firmware should not depend on this crate. Depend on
[`esp-agent`](https://crates.io/crates/esp-agent) or `esp-agent-model` instead,
and call the macro through them. Read the
[documentation website](https://esp-agent.veeso.dev) for guides.

## Usage

```rust
use esp_agent_model::{Model, model};

static POTION: Model = model!("model");
```

## License

Licensed under the [Apache License 2.0](LICENSE).
