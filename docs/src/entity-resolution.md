# Resolving Entities

An entity is anything your firmware knows by an identifier it chose: a lamp, a
subsystem, a manual section, or an error code. People do not say identifiers.
They say “the lamp by the couch” or “main light”. An `EntityResolver` turns such
a reference into the identifiers of your own entities, within a scope such as a
room, and says so when the reference fits several entities instead of guessing.

The firmware keeps the authority over identity and capabilities. The resolver
returns only identifiers that its catalog holds, and the firmware still checks
every action against its own policy and device state before it acts.

Entity resolution is behind the `entity-resolution` [feature flag](crates.md#feature-flags)
of `esp-agent`, which `turns` enables. Enable `int8` for the µSEM model used below.

```toml
[dependencies]
esp-agent = { version = "0.10", default-features = false, features = ["entity-resolution", "int8"] }
```

## Declare entities with scopes

An `Entity` has an identifier of your own type, such as an enum, a name, any
number of aliases, an optional description, and an optional scope of your own
type. The name is what the user says. An alias is another phrase for the same
entity. The description says in a sentence what the entity is, and the resolver
matches it by meaning. An entity without a scope matches only a lookup in the
global scope.

An `EntityCatalog` holds the entities, plus groups that select several
entities at once and choices that ask which one the user means. Here a floor
lamp has two aliases and a description, and two lamps share the alias “main
light”.

```rust
{{#include ../../examples/entity-resolution/src/catalog.rs:scoped_catalog}}
```

With `USEM` set to the [model embedded in your firmware](models.md), create
the resolver from an `Embedder`:

```rust
use esp_agent::Embedder;
use esp_agent::entity_resolution::{EntityResolver, Resolution, ResolvePolicy, ResolveScope};
use esp_agent::ranking::Query;

let embedder = Embedder::new(USEM);
let mut resolver = EntityResolver::new(&embedder, home(), ResolvePolicy::DEFAULT).unwrap();
let living = ResolveScope::Within(Room::Living);
assert_eq!(
    resolver.resolve(Query::new("the standing lamp"), living).unwrap(),
    Resolution::Resolved(vec![Lamp::Couch])
);
```

The resolver owns the catalog and embeds the name, each alias, and the
description of every entity once, so a lookup embeds only the query. For other
limits, call `EntityResolver::with_limits(&embedder, catalog, policy, limits)`.
`ResolverLimits` bound the entities (32 by default) and the cached prototype
vectors (128 by default), and a catalog over a limit is a `ResolverError`.

## The order of lookups

`resolve` takes a `Query` and a `ResolveScope`: `Global` considers every entity,
and `Within(scope)` only the entities of that scope. A reference resolves in
this order, ignoring ASCII case, outer whitespace, trailing punctuation, and one
leading “the”:

1. The name of an entity in scope.
2. A group phrase. It selects all its members in any scope, and the filter of the
   query never removes one.
3. A choice phrase, narrowed to its members in scope. It asks the user to
   choose even if only one member remains. If no member remains, an eligible
   exact alias can still resolve.
4. An alias of an entity in scope. One entity resolves, several are ambiguous.
5. The meaning. Zero embeddings are not evidence for a match. Each entity in
   scope scores as its best nonzero prototype. Entities at or above the minimum
   similarity are candidates if they match the best score or trail it by less
   than the minimum margin. One candidate resolves and several are ambiguous.

If a name, choice, or alias matches only entities excluded by the scope or
filter, and no eligible exact selector matches, the resolver returns
`Unknown(NoCandidates)` instead of searching for a similar entity. In a turn,
spelling correction and ranked target binding preserve a declared selector as
written even when it is out of scope. Spelling correction does not turn a
written alias into a reference to a remembered target.

The result is `Resolved` with the identifiers, `Ambiguous` with the candidates,
or `Unknown` with the reason. Groups and choices keep their declared member
order; other lists use catalog order. The query can carry
a filter that restricts the type of entity, such as only lamps. A hint is ignored,
and a ranking other than the semantic one is a `ResolveError`, because the policy
calibrates cosine similarities.

`ResolvePolicy` defaults to a minimum similarity of 0.20 and a minimum margin of
0.15. A similarity at the floor qualifies, but a nonzero gap exactly equal to
the margin does not. Tied best scores remain ambiguous even with a zero margin.
Measure these defaults again for your model. A text with no word that the model knows
has no prototype, so its entity stays reachable by its exact name and aliases.
With `EmbedderConfig::max_length` set to zero, exact lookup still works, but a
nonempty reference that needs semantic lookup returns `Unknown(ZeroTokenBudget)`.

## Ask when the reference is ambiguous

“Main light” names the ceiling lamp and the kitchen lamp. Without a scope the
resolver returns both, and your firmware asks which one. In the kitchen it names
one lamp, so the scope removes the ambiguity.

```rust
{{#include ../../crates/esp-agent/tests/entity_resolution.rs:ambiguity}}
```

## Change the catalog through the resolver

Use `insert` and `update` to add or replace an entity. The resolver checks the
catalog rules and limits and embeds prototypes only for that entity before
changing the catalog or cache. A refused change leaves both as they were.
`insert_group` and `insert_choice` add selectors without embedding anything.
`remove` drops the entity's cached prototypes and removes its ID from every
group and choice. `clear` drops the entire catalog and cache. Neither operation
embeds anything, and the resolver never returns an ID it no longer holds.

```rust
{{#include ../../crates/esp-agent/tests/entity_resolution.rs:refresh}}
```

## Run the entity resolution example

The standalone example uses the resolver without the `turns` feature. Run
`just run_s3 entity-resolution` on an ESP32-S3, or pass `entity-resolution` to
the [run recipe for your board](boards.md). The serial monitor lists the devices
in each room with the IDs you will see in lookup results, then suggests queries
and lets you enter your own. Try `standing lamp` for an alias or
`the lamp by the couch` for a description. A room prefix such as `kitchen:` or
`living room:` narrows just that query. To see the catalog change, enter
`remove ceiling lamp` and repeat the global lookup:

```text
> main light
Ambiguous: [Ceiling, Kitchen]. Try a room prefix or a more specific name.
> kitchen: main light
Resolved: [Kitchen]
> remove ceiling lamp
Removed the ceiling lamp. Try 'main light' again.
> main light
Resolved: [Kitchen]
```

## Use the resolver in a conversation

The resolver implements `TargetLookup`, so `TurnCommands::handler` and
`CommandHandler` accept `&resolver` like any catalog, and a conversation resolves
the target of a command through it. Set the scope that lookups use, for example
the room of the user, with `set_scope`. A turn finds the target of a paraphrase
by an exact name, alias, group, or choice. A description resolves by meaning only
when it is the whole target of a command. In a clarification, a candidate's
canonical name takes priority over the other candidates' aliases.
Pending choices and remembered targets, such as the lamp in “turn it off”, must
still exist and be in the current scope when used.
An explicit group command still selects the entire group across scopes. A
follow-up to that group asks the user to choose among the members currently in
scope, even if only one remains.

The home assistant example does this with two lamps. The catalog gives each lamp
aliases and a description, and the firmware lets only a close description resolve.

```rust
{{#include ../../examples/home-assistant/src/home.rs:catalog}}
```

See [Turns](turns.md) for the conversation itself.
