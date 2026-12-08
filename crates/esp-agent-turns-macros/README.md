# esp-agent-turns-macros

A support crate for the turn macros of
`esp-agent-turns`: `targets!`,
`target!`, `vocabulary!`, and `#[derive(TurnCommands)]`. It checks the
declarations while the firmware compiles and expands them into catalogs and
parsers.

Firmware should not depend on this crate. Depend on
[`esp-agent`](https://crates.io/crates/esp-agent) or `esp-agent-turns` instead,
and use the macros through them. Read the
[documentation website](https://esp-agent.veeso.dev) for guides.

## Usage

```rust
use esp_agent_turns::TurnCommands;

#[derive(TurnCommands)]
#[commands(previous = "it")]
enum Action {
    #[command("turn on {target}", "turn {target} on")]
    TurnOn,
    #[command("dim {target} to {level}%")]
    SetBrightness { level: u8 },
}
```

## License

Licensed under the [Apache License 2.0](LICENSE).
