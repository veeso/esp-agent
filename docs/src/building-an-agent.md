# Building an Agent

`esp-agent` does not provide an agent. It gives you the components to build one:
embeddings, stored-text search, conversations that recognize commands, and the
other layers. Your application owns them, keeps the ones it needs between
requests, and decides how a request reaches each one. The application also
decides what an action does, which is why the library never acts on its own.

This page builds the smallest assistant: a corpus of stored texts next to a
conversation. The [Turns](turns.md) guide covers commands in depth, and
[Search](search.md) covers the corpus.

## Choose the features

An assistant that searches texts and handles commands needs `search`, which is
on by default, and `turns`. Enable `int8` for the µSEM model used in the guides.

```toml
[dependencies]
esp-agent = { version = "0.10", features = ["turns", "int8"] }
```

See [Choosing a configuration](crates.md#choosing-a-configuration) for smaller
sets, such as `turns` alone.

## Declare your own types

The library knows nothing about your devices. Your application declares its
actions and the IDs of its targets, and embeds its model with `model!`.

```rust
use esp_agent::entity_resolution::TargetCatalog;
use esp_agent::search::Corpus;
use esp_agent::turns::{Conversation, TurnCommands, targets};
use esp_agent::{Embedder, Model, Query, model};

static USEM: Model = model!("model", encoding = "int8-row");

type TargetId = u32;

static LAMPS: TargetCatalog<TargetId> = targets! {
    device Desk = 1, "desk lamp" { aliases ["desk"]; }
};

#[derive(Clone, Debug, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it")]
enum Action {
    #[command("turn on {target}")]
    TurnOn,
}
```

The payload of a corpus is a separate type. Here it is a `u16`, such as the ID
of a manual entry. A corpus and a conversation never share types.

## Own the components

Create an `Embedder` from the model, then give it to each component. The
application keeps them in one value, so it can use them across requests. In the
excerpt, `model` is the `Model` that `model!` produced, such as `USEM`.

```rust
{{#include ../../crates/esp-agent/tests/cross_layer.rs:assistant_setup}}
```

A `Corpus` and a `Conversation` take the `Embedder` by value and keep their own
copy. The `Embedder` is a small `Copy` value that points at the model in flash,
so every component reads the same model data and construction allocates no
table. Each component owns its state: the corpus holds its texts and vectors,
and the conversation holds its memory.

## Replace one component

Replace a component when its state should start over, for example when a
conversation ends. Only the value you replace changes.

```rust
{{#include ../../crates/esp-agent/tests/cross_layer.rs:assistant_restart}}
```

The second lookup still returns the payload `42`. The new `Conversation` is a
separate value with empty memory, and nothing about it touches
`assistant.corpus`, which was built once and keeps the text inserted in the
first step. The old conversation was dropped when the field was overwritten,
and dropping a value releases its data.

There is no session or reset abstraction. Memory lives in RAM and does not
survive a reboot, so the firmware stores anything that must outlast one, such
as a text it can insert again at startup.

## Handle requests

The firmware decides which component answers a request. The `home-assistant`
example reads a line from the serial port, passes it to a conversation, and
acts on the outcome. Read
[Example with the home assistant](turns.md#example-with-the-home-assistant) for
the handler, the catalog, and the replies. Add a [classifier](classification.md)
to route a line to the corpus or to the conversation, as
[Diagnosing from a Manual](diagnostics.md) does.
