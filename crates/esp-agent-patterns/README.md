# esp-agent-patterns

A support crate for the command patterns of
`esp-agent-turns`. It parses and
checks patterns such as `"dim {target} to {level}%"` with one set of rules,
whether they are declared while the firmware compiles or received while it
runs.

Firmware should not depend on this crate. Its items can change in any release.
Depend on [`esp-agent`](https://crates.io/crates/esp-agent) or
`esp-agent-turns` instead, and write patterns through them. Read the
[documentation website](https://esp-agent.veeso.dev) for guides.

## Usage

```rust
use esp_agent_turns::{Vocabulary, vocabulary};

static ITALIAN: Vocabulary<Action> = vocabulary! {
    Action::TurnOn => explicit ["accendi {target}"], previous ["accendila"];
    Action::TurnOff => explicit ["spegni {target}"], previous ["spegnila"];
};
```

## License

Licensed under the [Apache License 2.0](LICENSE).
