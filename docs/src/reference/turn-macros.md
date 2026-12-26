# Turn macros

Three macros declare the vocabulary of a conversation. `targets!` builds a
catalog of devices that are known when the firmware builds. `target!` builds one
entity for an `EntityCatalog`, which serves catalogs that come from
the outside world at runtime: a radio scan, a Zigbee or Matter coordinator, or a
configuration fetched over the network. `#[derive(TurnCommands)]` builds a typed
parser for an action enum. Use any of them alone or together. The
[Turns](../turns.md) guide shows how a turn uses them.

## targets!

`targets!` evaluates to a `TargetCatalog<T>` that can initialize a local binding
or a `static`. The target type `T` is yours: an integer, an enum, or any `Copy + Eq`
type that the ID expressions of the devices have. Import the catalog types from
`esp_agent::entity_resolution`.

```rust
use esp_agent::entity_resolution::TargetCatalog;
use esp_agent::turns::targets;

type TargetId = u32;

{{#include ../../../crates/esp-agent-turns/tests/conversation.rs:targets}}
```

| Declaration                               | Meaning                                                                                                                          |
| ----------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `device Name = id, "display name" { .. }` | A device with a stable ID, a display name, and optional aliases. The ID is any constant expression, such as `1` or `Lamp::Desk`. |
| `aliases ["alias", ..];`                  | Phrases that pick this device out of a clarification only.                                                                       |
| `choose "phrase" from [Name, ..];`        | A phrase that names several devices, so the conversation asks the user to choose one.                                            |
| `group ["phrase", ..] = [Name, ..];`      | Phrases that select every member at once, in one dispatch.                                                                       |

### Three kinds of phrase

- The display name of a device selects that device in a command and in a
  reply. `resolve_targets` returns `Resolved` with its ID.
- A `choose` phrase makes `resolve_targets` return `Ambiguous` with the
  members. A `group` phrase returns `Resolved` with every member. These are the
  two meanings of a selector with several IDs: choose one, or act on all.
- An alias is only compared inside `matches_target`, among the devices a
  clarification offered. “Desk one” answers the question but is not a command
  target, so `resolve_targets("desk one")` is `Missing`.

Use `contains_selector(text)` in a handwritten parser to check whether a device
name, choice, or group matches without allocating a target list.

Two devices can share an alias. If a reply matches both, the question
stays open. Use `name(id)` to turn an ID back into its display name.

### How a conversation uses the catalog

The diagram follows the catalog above through the conversation from the
[Turns](../turns.md) guide. The conversation asks the catalog about each selector in a
command, and about each reply to a question it asked. Desk is ID 1 and Floor is
ID 2.

```mermaid
sequenceDiagram
    actor User
    participant Conversation
    participant Catalog as LAMPS catalog
    participant Callback as dispatch callback

    User->>Conversation: Dim the lamp to 37%
    Conversation->>Catalog: resolve_targets("the lamp")
    Note right of Catalog: a choose phrase
    Catalog-->>Conversation: Ambiguous([1, 2])
    Conversation-->>User: Which lamp, the desk lamp or the floor lamp?

    User->>Conversation: The desk one
    Note over Conversation: Not a command, so it answers the question
    Conversation->>Catalog: matches_target(1, "The desk one")
    Catalog-->>Conversation: true, the alias "desk one"
    Conversation->>Catalog: matches_target(2, "The desk one")
    Catalog-->>Conversation: false
    Conversation->>Callback: dispatch(SetBrightness 37, [1])
    Callback-->>User: The desk lamp is at 37 percent.

    User->>Conversation: Turn on the living room lights
    Conversation->>Catalog: resolve_targets("the living room lights")
    Note right of Catalog: a group phrase
    Catalog-->>Conversation: Resolved([1, 2])
    Conversation->>Callback: dispatch(TurnOn, [1, 2]) once
    Callback-->>User: The living room lights are on.

    User->>Conversation: Turn on desk one
    Conversation->>Catalog: resolve_targets("desk one")
    Note right of Catalog: an alias is not a command target
    Catalog-->>Conversation: Missing
    Conversation-->>User: Please give the full command and name a lamp.
```

A `choose` phrase sends the user back a question, a `group` phrase runs one
dispatch on every member, and an alias only works as an answer.

### Normalization

Every lookup compares ASCII case-insensitively after trimming outer whitespace
and trailing sentence punctuation (`.`, `!`, `?`), including whitespace between
trailing marks. It also ignores one leading “the”. “THE DESK LAMP ! ?” therefore
selects the desk lamp. Static declarations and runtime inserts use the same
normalization to reject conflicting selectors.

### Build-time checks

The macro fails the build, pointing at the declaration, for a duplicate ID or
device name, a selector that collides with another after normalization, an
empty selector, a member that is not a declared device or is listed twice, and
a `choose` or `group` with no members. Each group needs at least one phrase.
Each alias must contain text after normalization. Devices may share an alias.

The macro compares integer literals by value, so `1` and `0x1` are duplicates.
For other IDs, it compares the text of the expressions. Distinct constant
expressions that evaluate to the same ID may not be detected.

## target! and runtime catalogs

When the devices are not known until the firmware runs, build a
`EntityCatalog<T, S>` instead. It starts empty, owns its strings, and answers
the same lookups as a `targets!` catalog. `target!` builds one device entry from
the values a discovery result gives you. This snippet goes in firmware that
already declares `extern crate alloc` at its crate root.

```rust,ignore
use alloc::vec::Vec;
use esp_agent::ranking::Query;
use esp_agent::entity_resolution::EntityCatalog;
use esp_agent::turns::{TurnCommands, target};

let mut catalog = EntityCatalog::<u32, ()>::new();
let mut lamp_ids = Vec::new();
let mut room_ids = Vec::new();
for device in coordinator.devices() {
    catalog.insert(target!(device.id, device.name, aliases = device.aliases))?;
    room_ids.push(device.id);
    if device.is_lamp {
        lamp_ids.push(device.id);
    }
}
if !lamp_ids.is_empty() {
    catalog.insert_choice("lamp", lamp_ids)?;
}
if !room_ids.is_empty() {
    catalog.insert_group(["living room"], room_ids)?;
}

let mut handler = Action::handler(&catalog, dispatch);
let outcome = conversation.turn(Query::new("turn on desk lamp"), 0.20, &mut handler)?;
```

If the coordinator reported a device named “desk lamp”, the callback receives its
ID. An alias such as “desk one” picks that device during a clarification.

If `TurnCommands` configures a previous-target word, the parser checks it
against the captured target before catalog lookup, ignoring ASCII case and
allowing trailing sentence punctuation with whitespace between the marks.
With `previous = "it"`, `turn on it` refers to the remembered target even if
the catalog contains a device named `it`. `turn on the it` is an explicit
selector and can still find that device. Check discovered device names, choice
phrases, and group phrases against the reserved word before publishing them.

### Arguments

`target!` takes the arguments of `format!`: positional ones first, then named
ones. The positional order is `id`, `name`, `aliases`. A raw spelling such as
`r#name` names the same argument as `name`.

| Form                                        | Meaning                                               |
| ------------------------------------------- | ----------------------------------------------------- |
| `target!(id, name)`                         | A device without aliases.                             |
| `target!(id, name, aliases)`                | A device with aliases, all positional.                |
| `target!(id = .., name = .., aliases = ..)` | Named arguments, in any order. `aliases` is optional. |
| `target!(id, name = .., aliases = ..)`      | Positional arguments first, then named ones.          |

A trailing comma is allowed, and each expression is evaluated once, in the order
written. The values can be owned or borrowed. If `aliases` is a `&[&str]`, pass
`aliases = aliases.iter().copied()`: the iterator yields `&str` instead of
`&&str`, without cloning the strings at the call site.

| Argument  | Type                                                                                  |
| --------- | ------------------------------------------------------------------------------------- |
| `id`      | The ID of the target type, which the catalog infers.                                  |
| `name`    | Anything `Into<String>`: `&str`, `String`, or `&String`.                              |
| `aliases` | Any `IntoIterator` of `Into<String>`: an array, a `Vec<String>`, or a `&Vec<String>`. |

### Choices and groups

`insert_choice(phrase, members)` and `insert_group(phrases, members)` are plain
method calls. They keep the distinction between choosing one device and acting on
a whole group, and the members must already be in the catalog.

| Runtime call                   | `targets!` declaration               |
| ------------------------------ | ------------------------------------ |
| `insert(target!(..))`          | `device Name = id, "name" { .. }`    |
| `insert_choice("phrase", ..)`  | `choose "phrase" from [Name, ..];`   |
| `insert_group(["phrase"], ..)` | `group ["phrase", ..] = [Name, ..];` |

To use choices, [enable conversation memory](../turns.md#conversation-memory)
with a `.context(n)` limit large enough to hold every member of the choice.
Otherwise the conversation returns `NeedTarget` instead of asking for clarification, so
there is no pending question for an alias to answer.

Lookups, normalization, and the three kinds of phrase behave exactly as in
`targets!`. See [Three kinds of phrase](#three-kinds-of-phrase) and
[Normalization](#normalization). `contains_selector`, `matches_target`, and
`name` are available too.

### Runtime checks

Every insertion applies the [build-time checks](#build-time-checks) of
`targets!` when it runs, and reports a `CatalogError`.

| Error                         | Cause                                                         |
| ----------------------------- | ------------------------------------------------------------- |
| `DuplicateId(id)`             | Another device has the ID.                                    |
| `ConflictingSelector(phrase)` | A normalized selector already exists or repeats in this call. |
| `EmptySelector`               | A name or phrase is empty after normalization.                |
| `EmptyAlias`                  | An alias is empty after normalization.                        |
| `NoPhrases`                   | A group has no phrase.                                        |
| `NoMembers`                   | A choice or group has no member.                              |
| `UnknownMember(id)`           | A member is not a device of the catalog.                      |
| `UnknownId(id)`               | `replace` found no device with the ID.                        |
| `DuplicateMember(id)`         | A member is listed twice.                                     |

The scope of an entity is set with `.with_scope(..)` on the result of `target!`. A failed call leaves the catalog unchanged, so the entries from before stay
usable. Mistakes in the argument list of `target!`, such as a missing ID or an
unknown key, remain compile errors.

### Refreshing between turns

To refresh the catalog, drop the handler that borrows it, `remove(id)` the
devices that vanished, `insert` the new ones, and build a new handler. Removing a
device also takes it out of every choice and group, and drops a choice or group
left without members. Inserting a device does not add it to existing choices or
groups. To update membership from discovery, use `clear()` or start a new
catalog, then insert the current devices and recreate the choices and groups
with their updated IDs before building a new handler.

Keep each device's ID stable across refreshes. The conversation remembers IDs, not
names. Do not assign a departed device's ID to a different device while a
conversation can still remember it. Start a new conversation before reusing it.

When a command refers to a remembered group, the standard handler drops missing
IDs from the choices it offers. It also drops missing IDs from a pending
question when the user replies. The user must still identify one of the
remaining choices, even if there is only one. If none remain, the conversation returns
`NeedTarget` without keeping a pending question.

A previous-target command such as `turn on it` first asks the handler whether the single
remembered ID is still available, and returns `NeedTarget` when it is not. Before acting,
the callback should still check all IDs against the current catalog (with `name(id)`) or
device registry, and return an error if any device is missing.

To resolve aliases, scopes, and descriptions instead of exact names, let an
`EntityResolver` own the catalog and change it through the resolver, which keeps its
cached meanings fresh. See [Resolving Entities](../entity-resolution.md).

## #[derive(TurnCommands)]

The derive implements `TurnCommands::parse_command` for an enum. It also declares
its phrases, so a turn can rank them by meaning. Each variant
with `#[command("pattern", ..)]` attributes can be spelled by the user.
Variants without the attribute are skipped so handwritten code can build them.
The derive also implements `NamedActions`, so a
[run-time vocabulary](vocabularies.md#run-time-vocabularies) can spell the same
variants by name.

```rust
{{#include ../../../examples/home-assistant/src/home.rs:examples}}
```

If the manifest lists both `esp-agent` and `esp-agent-turns` and enables only
one, set `#[commands(crate = ::esp_agent::turns)]` or
`#[commands(crate = ::esp_agent_turns)]` on the enum to select the enabled
dependency. Use its local name if the dependency is renamed in Cargo.toml.

`#[commands(previous = "it")]` on the enum names the word that means the
previous target. Without it, every target is explicit.

`#[commands(cancel("cancel", "never mind"))]` declares the
[cancel phrases](vocabularies.md#cancel-phrases), alone or next to `previous`.
The derive stores them, normalized, in `TurnCommands::CANCEL`, which the adapter
and `Vocabulary::derived()` use. Without it, nothing cancels.

`#[commands(drafts)]`, alone or next to the other clauses, also reads
[unfinished commands](../turns.md#typed-drafts). For an enum named `Action`, the
derive then implements `DraftCommands` and adds these items with the visibility
of the enum:

- `ActionField` has the variant `Target` and one variant for each field of each
  command, named after both, such as `SetBrightnessLevel` for the `level` of
  `SetBrightness`.
- `ActionDraft<'_>` is the `CommandDraft` of the enum. It also takes the generic
  parameters of the enum, if it has any.
- `Action::parse_draft(input, &limits)` reads a line without running anything.

### Patterns

A pattern is literals and captures in braces. Literals match ignoring ASCII
case, and `{{` and `}}` write a literal brace.

- `{target}` captures a non-empty slice of the input and becomes
  `TargetSelector::Explicit`, or `Previous` when it equals the configured word.
- `{field}` captures the text of a named field and converts it with the field
  type's `core::str::FromStr`. A value it rejects means the input is not that
  command. Any firmware type works, and its parser owns its cost.

A pattern matches the **whole** input, after trimming outer whitespace and
trailing sentence punctuation. The pattern itself is trimmed the same way, so
`"is {target} on?"` matches “Is the lamp on” and “Is the lamp on?”. Text around a capture is trimmed too. “Dim it to
2% later” is not a command, and neither is “Dim it to 101%” for a `Percent`
that stops at 100.

When a literal such as “ to ” also occurs inside the target, the matcher tries
each possible delimiter and validates typed fields as it goes. A rejected field
skips the remaining captures for that split. “Dim entrée to hall to 100 percent”
captures the target “entrée to hall”. Input that two patterns or two splits both
accept is declined as ambiguous rather than guessed.

### Build-time checks

The derive rejects, with a message pointing at the attribute or field, an
unknown capture name, a field that no capture fills, a pattern with no
`{target}`, a repeated capture, two adjacent captures with no literal between
them, a duplicate pattern in the enum after ignoring case, more than eight
captures, a field named `target`, and a tuple variant. Each `#[command(..)]`
attribute must include at least one pattern.

It also rejects an empty `cancel()` list, a second `cancel` clause, and a cancel
phrase that holds a capture or a brace, is empty after trimming, or repeats
another ignoring case.

With `drafts`, it rejects a second `drafts` clause and two fields that get the
same `ActionField` variant, such as the field `b_c` of `A` and the field `c` of
`AB`, which are both `ABC`.

### The adapter

`Action::handler(&CATALOG, callback)` returns a `TurnHandler` that parses with
the derived parser, looks targets up in the catalog, and forwards dispatch to
`callback`, which keeps your success and error types. The catalog can be a
`TargetCatalog`, an `EntityCatalog`, an `EntityResolver`, or any type that implements
`TargetLookup`. The adapter uses `TargetLookup::target_available` to check
pending choices and remembered targets. A `TargetCatalog` only accepts IDs it
contains. The default for custom lookups keeps every target.
The adapter recognizes the phrases of `TurnCommands::CANCEL`. It has no cancel
hook, so use `CommandHandler::with_cancel` when your firmware needs one.

The adapter ranks the phrases of the derive when no pattern spells the input, as
[Turns](../turns.md#matching-by-meaning) describes. It always checks the original
input for the target and every value. Use
`CommandHandler::new(&CATALOG, Vocabulary::<Action>::derived(), callback)`
instead to get a handler whose vocabulary you can replace at run time. It
accepts the same catalogs. See [Vocabularies](vocabularies.md). For a handler of
your own, call `Action::parse_command` from `parse` for exact commands, or
`Vocabulary::<Action>::derived().parse_turn(input, embedder, min_similarity, query, &CATALOG)`
to include commands that only resemble a pattern, as the
[firmware example](../turns.md#example-with-the-home-assistant) does.

When storing a handler for a local catalog, pass `&catalog` rather than
`&&catalog`. An extra temporary reference cannot outlive the call.
If the catalog is behind a smart pointer, pass `&*catalog`.

## Allocation

The `targets!` and `#[derive(TurnCommands)]` macros compile their syntax on the
build host. On the device, the catalog is read-only data, and the generated exact
matcher borrows its input. Field conversions can allocate. Semantic ranking
allocates temporary buffers. `resolve_targets` returns an owned list, and so
does the conversation's `turn`.

An `EntityCatalog` owns its strings, so inserting allocates. Its lookups
allocate only the returned list, as the static catalog's do.
