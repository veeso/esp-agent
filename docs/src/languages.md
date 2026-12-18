# Switching languages

A device with a language setting must recognize commands in the selected language.
`vocabulary!` declares the phrases of a language, and `set_vocabulary` selects
one while a conversation is running.

## What it is good for

In Italian, a single word such as “Spegnila” says both the action and “the lamp
we just talked about”. A vocabulary can declare such a whole phrase as a
reference to the previous target. The conversation keeps its memory when
the language changes, so “Spegnila” turns off the lamp that an English command
selected.

The Rust blocks below are excerpts from the [complete runnable example][example].
From the repository root, run the vocabulary integration tests:

```sh
just test '--test vocabulary'
```

## Declare the commands once

The action enum and the catalog do not change with the language. The derive
provides the default vocabulary, which is English here.

```rust
{{#include ../../crates/esp-agent-turns/tests/vocabulary.rs:actions}}
```

```rust
use esp_agent::entity_resolution::TargetCatalog;
use esp_agent::turns::targets;

{{#include ../../crates/esp-agent-turns/tests/vocabulary.rs:catalog}}
```

## Add a vocabulary per language

A vocabulary maps phrases to the same actions. An `explicit` pattern names its
target with `{target}`. A `previous` phrase has no target and refers to the last
one.

```rust
{{#include ../../crates/esp-agent-turns/tests/support/italian_vocabulary.rs:italian}}
```

The `cancel` line lists the phrases that [cancel](turns.md#cancel-phrases) in
this language. They switch with the vocabulary: in Italian “annulla” cancels and
“never mind” does not.

Target lookups still use the shared [catalog normalization](reference/turn-macros.md#normalization),
which ignores ASCII case and one leading “the”, but does not strip Italian “il”
or “la”. To capture only the name from “Accendi la Luna”, replace
`"accendi {target}"` with `"accendi la {target}"`. Do not use both patterns: they
would both match that input, so the parser would reject it as ambiguous.
Catalog names and groups are shared by every language, which is why “salotto”
sits next to “living room”.

## Switch during a conversation

Start with the English vocabulary from `Vocabulary::derived()`. Call
`set_vocabulary` on the handler between turns. The conversation is built from the
embedder of the firmware:

```rust
use esp_agent::turns::Conversation;
use esp_agent::{Embedder, Model, model};

static MODEL: Model = model!("model");
static EMBEDDER: Embedder = Embedder::new(MODEL);

let mut conversation = Conversation::builder(EMBEDDER).context(2).build();
```

The excerpt continues with the handler and the turns.

```rust
{{#include ../../crates/esp-agent-turns/tests/vocabulary.rs:switch}}
```

`set_vocabulary` replaces the active phrases. The English command in this
example returns `Unrecognized` after the switch. Call
`handler.set_vocabulary(Vocabulary::derived())` to restore the derived patterns.

As [Turns](turns.md#matching-by-meaning) describes, only the active phrases
compete for a semantic match. An old command can still run if its wording
qualifies as a paraphrase of a newly active phrase. Tune the minimum similarity
for each language and model you ship. Even when the model
recognizes only some words in a line, those words can supply enough signal for
a match. A paraphrase with no signal or a best score below the minimum is
`Unrecognized`. Correcting a misspelled
command word only works for the Latin letters `a` to `z`.

```mermaid
sequenceDiagram
    actor User
    participant Conversation
    participant Handler as CommandHandler
    participant Callback as dispatch callback

    User->>Conversation: Turn on Luna
    Conversation->>Callback: dispatch(TurnOn, [1])
    Note over Handler: Firmware selects Italian
    User->>Conversation: Spegnila
    Note over Conversation: Previous selects the remembered lamp
    Conversation->>Callback: dispatch(TurnOff, [1])
    User->>Conversation: Accendila
    Conversation->>Callback: dispatch(TurnOn, [1])
```

## What a follow-up does

The conversation decides what “previous” means from its memory, in every language.

| Remembered targets | Outcome                            |
| ------------------ | ---------------------------------- |
| One lamp           | `Executed` on that lamp            |
| Several lamps      | `Clarify`, so the user chooses one |
| None               | `NeedTarget`; repeat with a target |

After `NeedTarget`, repeat the command with an explicit target: “Spegni Luna”
rather than just “Luna”. There is no pending question for a bare target name
to answer.

## Languages built at run time

`vocabulary!` compiles a language into the firmware. A `RuntimeVocabulary` is
built from plain strings instead, so the phrases can come from a settings file,
a coordinator on the network, or a table in your code, and a new language does
not need a new firmware. Insert the phrases of each language and keep the
results in a map keyed by language code:

```rust
{{#include ../../crates/esp-agent-turns/tests/discovered_devices.rs:languages}}
```

The first argument of each insertion is the name of an enum variant with at
least one `#[command]`, compared case-sensitively. An insertion that fails
returns a `VocabularyError` and leaves the vocabulary unchanged.

To change language, give the handler a copy of the vocabulary:

```rust
if let Some(words) = languages.get("it") {
    handler.set_vocabulary(words.clone());
}
```

The conversation memory survives the switch, so “Spegnila” still turns off the
lamp an English command selected. Every vocabulary in the map stays in memory,
so drop the languages the device does not offer.

The [vocabularies reference](reference/vocabularies.md) lists the matching rules,
the memory limits, and every error. The
[discovered devices example](turns.md#example-with-discovered-devices) uses this
map in a complete conversation.

[example]: https://github.com/veeso/esp-agent/blob/main/crates/esp-agent-turns/tests/vocabulary.rs
