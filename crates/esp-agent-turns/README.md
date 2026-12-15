# esp-agent-turns

Conversation turns for bare-metal ESP32 chips. `esp-agent-turns` recognizes the
commands your firmware declares, asks which device the user means when a phrase
is ambiguous, and remembers what a follow-up such as "turn it off" refers to.
It corrects typing mistakes by edit distance against the handler's command and
device words. A static embedding model ranks command phrases by meaning when
the user paraphrases a command.

It is the turn layer of [`esp-agent`](https://crates.io/crates/esp-agent),
which re-exports everything here with its `turns` feature, and it builds on
`esp-agent-model` and `esp-agent-ranking`. Depend on it
directly when firmware needs commands but no stored-text search. Read the
[documentation website](https://esp-agent.veeso.dev) for guides.

## Usage

Add the following
dependencies to the firmware manifest. No library feature flags are required.

```toml
[dependencies]
esp-agent-model = "0.8"
esp-agent-ranking = "0.8"
esp-agent-turns = "0.8"
```

Declare the devices and the commands, then run each line through a
`Conversation`:

```rust
use esp_agent_model::{Model, model};
use esp_agent_ranking::Query;
use esp_agent_turns::{Conversation, Embedder, TargetCatalog, TurnCommands, targets};

static POTION: Model = model!("model");

static LAMPS: TargetCatalog = targets! {
    device Desk = 1, "desk lamp" { replies ["desk", "desk one"]; }
    device Floor = 2, "floor lamp" { replies ["floor", "floor one"]; }
    choose "lamp" from [Desk, Floor];
};

#[derive(TurnCommands)]
#[commands(previous = "it")]
enum Action {
    #[command("turn on {target}", "turn {target} on")]
    TurnOn,
    #[command("turn off {target}", "turn {target} off")]
    TurnOff,
}

let mut conversation = Conversation::builder(Embedder::new(POTION)).context(2).build();
let mut handler = Action::handler(&LAMPS, |action, ids| home.dispatch(action, ids));
let outcome = conversation.turn(Query::new("Turn on the lamp"), 0.20, &mut handler)?;
```

`turn` takes a `Query`, whose ranking, filter, and hint choose how command phrases
compete, and returns `Executed`, `Failed`, `Clarify`, `NeedTarget`, `Unrecognized`,
or `Cancelled`. `context(2)` keeps at most two targets in each list of the
memory.

## License

Licensed under the [Apache License 2.0](LICENSE).
