# esp-agent

![esp-agent logo](https://esp-agent.veeso.dev/logo-150.png)

[![license-mit](https://img.shields.io/crates/l/esp-agent.svg?logo=rust)](https://opensource.org/licenses/Apache-2.0)
[![latest-version](https://img.shields.io/crates/v/esp-agent.svg?logo=rust)](https://crates.io/crates/esp-agent)
[![docs](https://docs.rs/esp-agent/badge.svg?logo=rust)](https://docs.rs/esp-agent)
[![Docs](https://img.shields.io/badge/docs-esp--agent.veeso.dev-blue)](https://esp-agent.veeso.dev)

[![CI](https://github.com/veeso/esp-agent/actions/workflows/ci.yml/badge.svg)](https://github.com/veeso/esp-agent/actions/workflows/ci.yml)
[![TruffleHog](https://github.com/veeso/esp-agent/actions/workflows/trufflehog.yml/badge.svg)](https://github.com/veeso/esp-agent/actions/workflows/trufflehog.yml)
[![zizmor](https://github.com/veeso/esp-agent/actions/workflows/zizmor.yml/badge.svg)](https://github.com/veeso/esp-agent/actions/workflows/zizmor.yml)
[![Coverage](https://coveralls.io/repos/github/veeso/esp-agent/badge.svg?branch=main)](https://coveralls.io/github/veeso/esp-agent?branch=main)
[![Conventional Commits](https://img.shields.io/badge/Conventional%20Commits-1.0.0-%23FE5196?logo=conventionalcommits&logoColor=white)](https://www.conventionalcommits.org)

`esp-agent` is a modular, offline natural-language runtime for
resource-constrained firmware, written in Rust with `no_std`. Embedded and edge
developers can use it to build on-device text interfaces for device control,
maintenance, and diagnostics. Firmware supplies the input, decides what to
display, and validates and authorizes requests before acting on hardware.

The project aims to use static embeddings and deterministic rules to help
devices find relevant instructions, clarify incomplete requests, and produce
structured responses within resource budgets set by firmware.

## What it does today

- Turn text into vectors with a static embedding model. See the [model guide](https://esp-agent.veeso.dev/models.html#embed-it).
- Find relevant stored texts by meaning. Try the [semantic search console](https://esp-agent.veeso.dev/search.html#example-with-the-semantic-search-console).
- Classify text and route requests to firmware-defined labels, with no document store. See
  the [technical fault example](https://esp-agent.veeso.dev/classification.html#classify-a-technical-fault).
- Return short, verbatim, attributed evidence from search hits, with the prerequisites and
  negations a sentence depends on, or abstain. See the
  [evidence guide](https://esp-agent.veeso.dev/evidence.html).
- Pack documents on the host into a read-only corpus that the firmware searches in
  flash, with no run-time chunking, passage embedding, or index building. Semantic
  and hybrid searches still embed the query on the device. See the
  [packed knowledge guide](https://esp-agent.veeso.dev/packed-corpus.html).
- Recognize declared commands and pass typed actions to firmware. The
  [home assistant example](https://esp-agent.veeso.dev/turns.html#example-with-the-home-assistant)
  shows how to clarify which lamp the user means and resolve “it” in a follow-up.

The `esp-agent` facade always exposes the model layer as its `model` module,
with `Embedder`, `Model`, and `model!` at the crate root. It adds stored-text search as its `search` module through the
default `search` feature. Enable `turns` to add the `turns` module for
conversations, or turn off default features to leave search out. You can
also depend directly on the layers you need. Retrieval and conversations share the model layer and can be
used independently or together. See the [crate guide](https://esp-agent.veeso.dev/crates.html).

Each firmware chooses which [static embedding models](#embedding-models) to
include. The semantic search example embeds `usem-500k-en` and reads
its embedding table (INT8 rows, 8,000 tokens x 64 dims) and tokenizer vocabulary
in place from flash. Together they occupy about 0.64 MiB. A reusable `Scratch`
retains heap capacity between queries. Calls that fit those buffers need no new
allocation for scratch data.

Read the [documentation website](https://esp-agent.veeso.dev) for guides
to choosing a model, searching stored texts, and handling conversation turns.

## Use it as a library

Add the following
dependency to the firmware manifest. The default model stores its table as INT8
rows, so enable `int8`. Search, through the default `search` feature, needs no
other setting. Add `"turns"` to `features` to also hold conversations.

```toml
[dependencies]
esp-agent = { version = "0.10", features = ["int8"] }
```

To embed text only with µSEM, leave search out and keep the `int8` feature.

```toml
[dependencies]
esp-agent = { version = "0.10", default-features = false, features = ["int8"] }
```

To classify text or route requests without search, add the `classifier` feature.

```toml
[dependencies]
esp-agent = { version = "0.10", default-features = false, features = ["classifier", "int8"] }
```

To extract evidence from search hits, add the `evidence` feature, which enables `search`.

```toml
[dependencies]
esp-agent = { version = "0.10", features = ["evidence", "int8"] }
```

To pack documents on the host, add the `corpus-packer` feature, which enables `search`.

```toml
[dependencies]
esp-agent = { version = "0.10", features = ["corpus-packer", "int8"] }
```

To recognize commands without search, add the `turns` feature.

```toml
[dependencies]
esp-agent = { version = "0.10", default-features = false, features = ["int8", "turns"] }
```

The `f16` and `int8` features store a model's table in fewer bytes. Name the
[encoding](https://esp-agent.veeso.dev/crates.html#table-encodings) in `model!`:

```toml
[dependencies]
esp-agent = { version = "0.10", features = ["f16", "int8"] }
```

The [configuration guide](https://esp-agent.veeso.dev/crates.html#choosing-a-configuration)
lists every setting.

Then embed text from your firmware:

```rust
use esp_agent::{Embedder, EmbedderConfig, Model, model};

static USEM: Model = model!("model", encoding = "int8-row");

let mut config = EmbedderConfig::default();
config.max_length = 128;
let embedder = Embedder::with_config(USEM, config);
let vector = embedder.embed("Replace the pump bearing when vibration rises above 7 millimeters per second.");
```

An `Embedder` pairs a model with its settings. It is a small `Copy` value and
`Embedder::new` is a `const fn`, so firmware can keep it in a `static`. Pass it
to the constructor of each component you need. A component copies the settings
and never borrows the embedder, and every component refers to the same model
data in flash.

| Component            | Feature             | Constructor                                                                  |
| -------------------- | ------------------- | ---------------------------------------------------------------------------- |
| `Corpus`             | `search`            | `Corpus::new(e)`, `Corpus::with_capacity(e, n)`                              |
| `SemanticClassifier` | `classifier`        | `SemanticClassifier::new(&e)`, `SemanticClassifier::with_limits(&e, limits)` |
| `EntityResolver`     | `entity-resolution` | `EntityResolver::new(&e, catalog, policy)`, `EntityResolver::with_limits`    |
| `Conversation`       | `turns`             | `Conversation::new(e)`, `Conversation::builder(e)`                           |
| `Chunker`            | `chunker`           | `Chunker::new(&e, config)`                                                   |
| `PackedCorpus`       | `search`            | `PackedCorpus::from_bytes(e, bytes)`                                         |
| `EvidenceExtractor`  | `evidence`          | `EvidenceExtractor::new(&e)`, `EvidenceExtractor::with_settings`             |

In the table, `e` is an `Embedder`. The library does not route requests or keep
memory for you: your application owns its components, for example a `Corpus`
and a `Conversation` in one struct, and decides when to run them and when to
replace them. See [Building an agent](https://esp-agent.veeso.dev/building-an-agent.html).

Then store texts in a `Corpus` and search them with a `Query`:

```rust
use esp_agent::search::Corpus;
use esp_agent::{Embedder, Model, Query, model};

static USEM: Model = model!("model", encoding = "int8-row");
static EMBEDDER: Embedder = Embedder::new(USEM);

let mut corpus = Corpus::new(EMBEDDER);
corpus.insert("The thermostat lowers the heating to 17 degrees at night.", 1);
corpus.insert("A watchdog reset in the log means the main task stopped responding.", 2);
let best = corpus.search(Query::new("What does a watchdog reset mean?"), 1).expect("a semantic search cannot fail");
```

The same `Query` drives classification and turns. Each hit returned by `search` holds the score, the insertion index, and references to both the original
text and its payload.
Scores are cosine similarities, so they stay correct when the embedder's
`normalize` setting is off. A plain search ranks by descending score, and entries with
equal scores keep their insertion order. A `k` larger than the number of
entries returns every entry, and a `k` of zero returns none. A query with no
known words scores every entry `0.0`, so the hits are the first entries in
insertion order. The corpus gives read-only access to its embedder, because
changing the embedder settings after inserting texts would mix vectors built
with different settings.

### Filter by device context

The filter excludes passages for other revisions before ranking. A missing
revision returns no hits. A hint puts preferred eligible passages first.
Within each group, hits rank by descending cosine similarity and ties keep
insertion order. Using the same embedder as above, look up the reset
instructions for revision 2 and check what happens for revision 3.

```rust
struct Manual {
    revision: u8,
    error: u16,
}

let mut manuals = Corpus::new(EMBEDDER);
manuals.insert("Press Reset.", Manual { revision: 1, error: 7 });
manuals.insert("Hold Reset.", Manual { revision: 2, error: 7 });
manuals.insert("Check the cable.", Manual { revision: 2, error: 9 });
let lookup = |revision| {
    manuals.search(Query::new("Reset").filter(|m: &Manual| m.revision == revision), 1).expect("a semantic search cannot fail")
};
assert_eq!(lookup(2)[0].text, "Hold Reset.");
assert!(lookup(3).is_empty());
```

See [Search](https://esp-agent.veeso.dev/search.html#advanced-search-options) for hints and buffer reuse.

### Combine exact terms with meaning

Embeddings can rank `E43` above `E42` for a question about `E42`, because a
model knows little about codes. Build the corpus with a lexical index, which
keeps codes, numbers, and units whole, and search with a hybrid ranking. The
semantic and the lexical candidates are fused, filters apply to both, and every
hit reports the rank and score for each branch that kept it. Semantic search
stays the default.

```rust
use esp_agent::Ranking;
use esp_agent::ranking::{LexicalConfig, LexicalIndex};
use esp_agent::search::Corpus;

let mut manual = Corpus::new(EMBEDDER).with_lexical_index(LexicalConfig::default());
manual.insert("Error E43 indicates excessive water temperature.", 43);
manual.insert("Error E42 indicates excessive motor temperature.", 42);
let bytes = manual.lexical_index().map(LexicalIndex::heap_size);
let hits = manual.search(
    Query::new("What should I do when I get error E42?").with_ranking(Ranking::hybrid(0.7)),
    2,
)?;
assert_eq!(*hits[0].payload, 42);
```

See [Search](https://esp-agent.veeso.dev/search.html#hybrid-search) for fusion, filters, and how to size the index, and
[Ranking](https://esp-agent.veeso.dev/ranking.html) for the rankings that search, classification, and turns share.

### Classify and route text

A `SemanticClassifier` ranks labels you define by how close their example
phrases are in meaning to a query. It needs the `classifier` feature, and no
document store or conversation.

```rust
use esp_agent::Query;
use esp_agent::classifier::SemanticClassifier;

#[derive(Clone, PartialEq, Eq)]
enum Fault {
    Mechanical,
    Electrical,
}

let mut classifier = SemanticClassifier::new(&EMBEDDER);
classifier.add_examples(Fault::Mechanical, &["motor noise", "bearing vibration"])?;
classifier.add_examples(Fault::Electrical, &["short circuit", "voltage drop"])?;
let ranked = classifier.classify(Query::new("The bearing is making a strange noise"), 2)?;
// Inspect ranked[0].label and ranked[0].score to choose a route.
```

`add_examples` embeds each example once and caches its vector. A cached example
has a payload of `dim * 4 + 8` bytes on a 32-bit chip. With a 64-dimension model, that
is 264 bytes per example or about 16.5 KiB for 64 examples. A label scores
as its best example, and labels with equal scores keep their insertion order. Classification is
prototype-based, so it does not guarantee zero-shot generalization. See
the [technical fault console](https://esp-agent.veeso.dev/classification.html#classify-a-technical-fault),
which you can run on an ESP32-S3 with `just run_classification`.

### Extract evidence from search hits

An `EvidenceExtractor` turns the hits of a search into short, verbatim evidence: the sentences
that answer a question, with the prerequisites and negations they depend on, and the byte
range that locates each one in its source. It needs the `evidence` feature, which enables
`search`. `EvidenceExtractor::new(&embedder)` creates it. For your own policy and limits, call
`EvidenceExtractor::with_settings(&embedder, policy, limits)`:

```rust
use esp_agent::Query;
use esp_agent::evidence::{EvidenceExtractor, EvidenceLimits};
use esp_agent::search::Corpus;

let mut corpus = Corpus::new(EMBEDDER);
corpus.insert("The motor automatically shuts down when its temperature exceeds 85°C.", ());
let question = "When does the motor shut down?";
let candidates = corpus.search(Query::new(question), 1)?;
let evidence = EvidenceExtractor::new(&EMBEDDER)
    .extract(question, &candidates, EvidenceLimits::new(2, 256))?;
for span in &evidence.spans {
    // "The motor automatically shuts down when its temperature exceeds 85°C."
    println!(
        "{text} (text {index}, bytes {range:?})",
        text = span.text,
        index = span.index,
        range = span.range,
    );
}
```

A span is always one contiguous slice of one hit and is never cut to fit a limit. Keep
instructions with their governing conditions in the same hit. The extractor cannot detect
missing conditions when the quoted instruction appears complete. Check `is_abstention`
and `is_truncated` independently, because a limit can leave no evidence to return:

```rust
if evidence.is_truncated() {
    // Report omissions, even if no evidence was returned.
}
if evidence.is_abstention() {
    // No evidence was returned.
}
```

With the `chunker` feature, store the `Metadata` of each passage as its payload, and
`span.source_range(metadata.range.start)` gives the bytes of the span in the source
document. Run the [evidence example](https://esp-agent.veeso.dev/evidence.html#run-the-evidence-example)
on an ESP32-S3 with `just run_evidence`.

### Pack knowledge on the host

Firmware can use a `Chunker` to split documents before inserting their passages
into a `Corpus`, which embeds and indexes them in RAM. The `pack_corpus!` macro
does that work at build time and writes a read-only artifact into the firmware
image. `PackedCorpus` searches it in flash with the same `Query` and the same
hits. The macro needs the `corpus-packer` feature, which enables `search`, and
evaluates to a
`Result<PackedCorpus<'static>, PackedCorpusError>`:

```rust
use esp_agent::search::{PackedCorpus, pack_corpus};
use esp_agent::{Embedder, Model, Query, model};

static USEM: Model = model!("model", encoding = "int8-row");
static EMBEDDER: Embedder = Embedder::new(USEM);

let corpus: PackedCorpus = pack_corpus!(
    EMBEDDER,
    model = "model",
    encoding = "int8-row",
    sources = ["manuals/px-200.md", "manuals/vx-50.md"],
    chunker = recursive {
        min_tokens: 32,
        max_tokens: 128,
        overlap_tokens: 16,
        separators: ["\n\n", "\n", " "],
    },
)?;
let hits = corpus.search(Query::new("What does error E42 mean?"), 3)?;
```

`PackedCorpus::from_bytes(embedder, bytes)` loads an artifact that was packed
earlier, such as one in a flash partition. It rejects an artifact that is damaged
or was packed for another model or other embedder settings. See the
[Packed Knowledge guide](https://esp-agent.veeso.dev/packed-corpus.html) for the
arguments, the host library, and the artifact format.

### Resolve entities

An `EntityResolver` turns an informal reference such as "the standing lamp" or "main
light" into the ID that your firmware chose for an entity, within a scope such as a
room. It needs the `entity-resolution` feature, which `turns` enables. The ID type and the
scope type are yours, for example enums. Create the resolver with
`EntityResolver::new(&embedder, catalog, ResolvePolicy::DEFAULT)`. For other limits, call
`EntityResolver::with_limits(&embedder, catalog, policy, limits)`.

```rust
use esp_agent::entity_resolution::{
    Entity, EntityCatalog, EntityResolver, Resolution, ResolvePolicy, ResolveScope,
};
use esp_agent::ranking::Query;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lamp { Couch, Ceiling, Kitchen }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Room { Living, Kitchen }

let mut catalog = EntityCatalog::new();
catalog.insert(
    Entity::new(Lamp::Couch, "floor lamp")
        .with_alias("standing lamp")
        .with_description("A floor lamp next to the couch")
        .with_scope(Room::Living),
)?;
catalog.insert(Entity::new(Lamp::Ceiling, "ceiling lamp").with_alias("main light").with_scope(Room::Living))?;
catalog.insert(Entity::new(Lamp::Kitchen, "kitchen lamp").with_alias("main light").with_scope(Room::Kitchen))?;

let mut resolver = EntityResolver::new(&EMBEDDER, catalog, ResolvePolicy::DEFAULT)?;

// A unique alias in the scope resolves to its ID.
let living = ResolveScope::Within(Room::Living);
assert_eq!(
    resolver.resolve(Query::new("the standing lamp"), living)?,
    Resolution::Resolved(vec![Lamp::Couch])
);
// A reference that fits two entities is ambiguous, until the scope decides.
assert_eq!(
    resolver.resolve(Query::new("main light"), ResolveScope::Global)?,
    Resolution::Ambiguous(vec![Lamp::Ceiling, Lamp::Kitchen])
);
let kitchen = ResolveScope::Within(Room::Kitchen);
assert_eq!(
    resolver.resolve(Query::new("main light"), kitchen)?,
    Resolution::Resolved(vec![Lamp::Kitchen])
);
// Removing a lamp updates the next global lookup.
resolver.remove(Lamp::Ceiling);
assert_eq!(
    resolver.resolve(Query::new("main light"), ResolveScope::Global)?,
    Resolution::Resolved(vec![Lamp::Kitchen])
);
```

The resolver tries the exact name, a group, a choice, and the aliases, then the meaning of the
names, aliases, and descriptions. A group phrase selects all its members in any scope. The
[Resolving Entities guide](https://esp-agent.veeso.dev/entity-resolution.html) covers the order
of lookups, the policy, and the cache.

### Hold a conversation

A `Conversation` dispatches recognized commands to a firmware handler and
remembers what a follow-up refers to. Enable memory with
`Conversation::builder(embedder)`, or use `Conversation::new(embedder)` for a
conversation without memory. Pass a `TurnHandler` that knows your devices to `Conversation::turn`.
The conversation can then ask which device you mean, keep the choice, and
resolve "it" in the next command.

```rust
use esp_agent::Query;
use esp_agent::turns::Conversation;

let mut conversation = Conversation::builder(EMBEDDER).context(2).build();
let outcome = conversation.turn(Query::new("Turn on the lamp"), 0.20, &mut home)?;
```

`context(2)` keeps at most two targets in each list: the choices of a pending
question and the targets of the last successful command. Without `context`, or
with zero, the conversation keeps no memory and explicit commands still work. The
handler parses the original text, resolves targets in its own catalog, and
dispatches the action. The second argument is the lowest similarity at which a
line is accepted as a command. A unique exact match qualifies for any finite minimum
in `0.0..=1.0`. A paraphrase such as "switch on the lamp" or a misspelling such
as "trun on the lamp" qualifies when its meaning is close enough to a declared
phrase. Typing mistakes, as in "turn on the lamb", are corrected toward your commands and devices.
`turn` takes a `Query` and returns `Executed`, `Failed`, `Clarify`, `NeedTarget`,
`Unrecognized`, or `Cancelled`, which answers a
[cancel phrase](https://esp-agent.veeso.dev/turns.html#cancel-phrases) such as
"never mind".

Each clone of a conversation has its own memory. A firmware can keep a `Corpus`
for search and a `Conversation` for commands side by side: the corpus's payload
type and the conversation's action type are independent. A query can also carry a
ranking, a filter, and a hint. See [Ranking](https://esp-agent.veeso.dev/ranking.html) for a turn
filter that tells "on" from "off".

#### Declare devices and commands

Instead of writing the handler, declare your devices with `targets!` and the
commands on your action enum with `#[derive(TurnCommands)]`. The ordinary
adapter then forwards each parsed action to your firmware:

```rust
use esp_agent::entity_resolution::TargetCatalog;
use esp_agent::turns::{TurnCommands, targets};

static LAMPS: TargetCatalog<u32> = targets! {
    device Desk = 1, "desk lamp" { aliases ["desk", "desk one"]; }
    device Floor = 2, "floor lamp" { aliases ["floor", "floor one"]; }
    choose "lamp" from [Desk, Floor];
    group ["living room", "living room lights"] = [Desk, Floor];
};

#[derive(TurnCommands)]
#[commands(previous = "it")]
enum Action {
    #[command("turn on {target}", "turn {target} on")]
    TurnOn,
    #[command("turn off {target}", "turn {target} off")]
    TurnOff,
    #[command("dim {target} to {level} percent", "dim {target} to {level}%")]
    SetBrightness { level: Percent },
}

let mut handler = Action::handler(&LAMPS, |action, ids| home.dispatch(action, ids));
let outcome = conversation.turn(Query::new("Dim the lamp to 37%"), 0.20, &mut handler)?;
```

"Lamp" is a `choose` phrase, so the conversation asks which lamp and `desk one` is an
alias that only answers that question. "Living room lights" is a `group`,
so one dispatch acts on both lamps. The patterns match the whole line and
convert each value with its `FromStr`, so "Dim it to 150%" is not a command.
Both macros check their declarations at build time. The exact matcher borrows
the input. Field conversions and semantic ranking can allocate.

To change the command language while a conversation runs, declare a vocabulary
with `vocabulary!`. Build your handler with `CommandHandler::new` and
select the language with `set_vocabulary`. A `previous` phrase such as "spegnila"
refers to the last target without naming it, and the conversation keeps its memory
across the switch:

```rust
use esp_agent::turns::{CommandHandler, Vocabulary, vocabulary};

static ITALIAN: Vocabulary<Action> = vocabulary! {
    Action::TurnOn => explicit ["accendi {target}"], previous ["accendila", "accendilo"];
    Action::TurnOff => explicit ["spegni {target}"], previous ["spegnila", "spegnilo"];
};
let mut handler = CommandHandler::new(&LAMPS, Vocabulary::<Action>::derived(), |action, ids| {
    home.dispatch(action, ids)
});
handler.set_vocabulary(ITALIAN);
```

A language can also arrive at run time, for example from a coordinator on your
network. Build a `RuntimeVocabulary` from its strings and install it the same
way. Each phrase is checked as `vocabulary!` checks it, within limits that you
set, and a bad or oversized phrase returns an error instead of aborting:

```rust
use esp_agent::turns::RuntimeVocabulary;

let mut german = RuntimeVocabulary::<Action>::new();
german.insert_explicit("TurnOff", "schalte {target} aus")?;
german.insert_previous("TurnOff", "ausschalten")?;
handler.set_vocabulary(german);
```

To ask for a value that a command lacks, such as the brightness in “Dim the
lamp”, add `drafts` to the action enum and build a draft conversation. It asks
which target, then one value at a time, and keeps what it has for each session:

```rust
use esp_agent::Query;
use esp_agent::turns::{Conversation, DraftLimits, DraftTurnOutcome};

#[derive(TurnCommands)]
#[commands(previous = "it", cancel("cancel", "never mind"), drafts)]
enum Action {
    #[command("dim {target} to {level} percent", "dim {target} to {level}%")]
    SetBrightness { level: Percent },
}

let mut conversation = Conversation::builder(EMBEDDER)
    .context(8)
    .drafts(DraftLimits::default())
    .build();
let mut handler = Action::handler(&LAMPS, |action, ids| home.dispatch(action, ids));
match conversation.turn(Query::new("dim the desk lamp"), 0.75, &mut handler)? {
    DraftTurnOutcome::NeedField(ActionField::SetBrightnessLevel) => ask_level(),
    _ => {}
}
```

`Action::parse_draft` reads the same patterns without running anything, to review
or complete a command yourself.

The conversation has no clock, so your firmware decides when a question expires.
Cancel it on a timeout, and forget the session when the operator changes. A late
“37%” then finds nothing to complete:

```rust
// On a timeout: drops the question, and “it” still means the last lamp.
conversation.cancel();
// When the operator changes: also drops the remembered targets.
conversation.forget();
```

See the [Turns](https://github.com/veeso/esp-agent/blob/main/docs/src/turns.md) guide and the
[macro reference](https://github.com/veeso/esp-agent/blob/main/docs/src/reference/turn-macros.md) for the complete example.

For semantic search in a firmware loop, reuse one `Scratch` and one hits
vector across queries.

```rust
extern crate alloc;

use alloc::vec::Vec;
use esp_agent::model::Scratch;
use esp_agent::ranking::{LexicalScratch, Query};

let mut scratch = Scratch::new();
let mut lexical = LexicalScratch::new();
let mut hits = Vec::with_capacity(3);
corpus
    .search_into(
        Query::new("What does a watchdog reset mean?"),
        3,
        &mut scratch,
        &mut lexical,
        &mut hits,
    )
    .expect("a semantic search cannot fail");
```

`encode_with`, `embed_with`, and `search_into` allocate only when a buffer needs
to grow. Reserve room for `top_k` hits. Use `corpus.text(hit.index)` to borrow
the original text for a hit.

The library ships no model. `model!` embeds the folder you name, which holds
`tokenizer.json` and `model.safetensors`, and a relative path is resolved
against your firmware crate. The embedder is cheap to create because nothing is
copied, and `config_mut` changes the settings (the truncation length and the
normalization) while the firmware runs. The default truncation limit is
`esp_agent::model::EmbedderConfig::DEFAULT_MAX_LENGTH` (512 tokens). A firmware can
call `model!` several times to embed several models and build one `Embedder` for each.

To keep the model in its own flash partition instead of the firmware image, pack
it with `esp-agent-pack` and load it with `Model::from_bytes`. The
[guide](https://esp-agent.veeso.dev/partitions.html) shows how.

The library does not depend on a HAL and does not configure the linker, so your
project keeps full control of the chip setup. Your firmware must:

- provide a global allocator, for example with `esp-alloc`;
- have an application partition large enough for the models it embeds. The
  default `usem-500k-en` image is about 0.9 MB, so 4 MB of flash is enough. The
  general-purpose and medical models need 16 MiB.

See [`examples/semantic-search`](https://github.com/veeso/esp-agent/tree/main/examples/semantic-search) for a complete
firmware that uses the library.

## Supported boards

The library has no HAL dependency and builds for every Espressif target. The
examples that embed `usem-500k-en` produce application images of about 0.9 MB.
4 MB of flash is sufficient when the application partition can hold the image.
The general-purpose and medical models need 16 MiB. The measurements come from
an ESP32-S3.

| Chip      | Architecture | Rust target                     |
| --------- | ------------ | ------------------------------- |
| ESP32-S3  | Xtensa       | `xtensa-esp32s3-none-elf`       |
| ESP32-S31 | RISC-V       | `riscv32imafc-unknown-none-elf` |
| ESP32-C5  | RISC-V       | `riscv32imac-unknown-none-elf`  |
| ESP32-C6  | RISC-V       | `riscv32imac-unknown-none-elf`  |
| ESP32-P4  | RISC-V       | `riscv32imafc-unknown-none-elf` |
| ESP32     | Xtensa       | `xtensa-esp32-none-elf`         |
| ESP32-S2  | Xtensa       | `xtensa-esp32s2-none-elf`       |
| ESP32-C2  | RISC-V       | `riscv32imc-unknown-none-elf`   |
| ESP32-C3  | RISC-V       | `riscv32imc-unknown-none-elf`   |
| ESP32-C61 | RISC-V       | `riscv32imac-unknown-none-elf`  |
| ESP32-H2  | RISC-V       | `riscv32imac-unknown-none-elf`  |

The ESP32, ESP32-S2, and ESP32-C2 have no USB Serial/JTAG port and use UART0
only. The ESP32, ESP32-S2, ESP32-C2, and ESP32-C3 cannot hold the larger
general-purpose models, because they map at most 4 MB or 8 MB of flash. See
[Supported Boards](https://esp-agent.veeso.dev/boards.html) for the limit of
each chip and for porting your own firmware.

## Embedding models

The default model is `usem-500k-en`, which the examples embed. These models use
BERT WordPiece and a static embedding table. The µSEM models store the table as
INT8 rows, and the other models store it as F32. Flash sizes include the weights
and compiled vocabulary, but not the rest of the firmware.

### Embedded devices

Start here for smart homes, industrial maintenance, robotics, edge diagnostics,
IoT, and other embedded devices.

| Model          | Languages | Model data in flash | Parameters | Hugging Face                                       |
| -------------- | --------- | ------------------: | ---------: | -------------------------------------------------- |
| `usem-500k-en` | English   |            0.64 MiB |    512,000 | [veeso](https://huggingface.co/veeso/usem-500k-en) |
| `usem-1m-en`   | English   |            1.27 MiB |  1,024,000 | [veeso](https://huggingface.co/veeso/usem-1m-en)   |

`usem-500k-en` is the default. Pick `usem-1m-en` when you can spare 1.27 MiB,
because it scores higher and refuses the off-topic baseline question. The
[µSEM family](https://esp-agent.veeso.dev/usem/index.html) page lists the
Italian, French, German, Chinese, Spanish, and multilingual editions. These
models are not for general text.

### General purpose

Use these for English text outside the embedded areas, on boards with 16 MiB of
flash.

| Model            | Languages | Model data in flash | Parameters | Hugging Face            |
| ---------------- | --------- | ------------------: | ---------: | ----------------------- |
| `potion-base-2M` | English   |            7.64 MiB |  1,889,792 | [Minish Lab][potion-2m] |
| `potion-base-4M` | English   |           14.85 MiB |  3,779,584 | [Minish Lab][potion-4m] |

Start with `potion-base-2M` for general English search. If your application
partition has room, `potion-base-4M` scores higher on Minish Lab's
[retrieval benchmarks][potion-4m].

### Medical

| Model                           | Languages | Model data in flash | Parameters | Hugging Face           |
| ------------------------------- | --------- | ------------------: | ---------: | ---------------------- |
| `pubmedbert-base-embeddings-2M` | English   |            7.90 MiB |  1,953,408 | [NeuML][pubmedbert-2m] |

For biomedical English text, try `pubmedbert-base-embeddings-2M`, which NeuML
evaluated on [PubMed datasets][pubmedbert-2m].

### Download and embed a model

From your firmware crate directory, download `tokenizer.json` and
`model.safetensors` from the same model revision into `model/`. For example,
to use the same `usem-500k-en` revision as this repository's tests:

```sh
base=https://huggingface.co/veeso/usem-500k-en/resolve/5f7084f9c9dbd1a129d7f086108503982c73e395
mkdir -p model &&
  curl --fail --location "$base/tokenizer.json" -o model/tokenizer.json &&
  curl --fail --location "$base/model.safetensors" -o model/model.safetensors
```

Use `static USEM: Model = model!("model", encoding = "int8-row");` with
`Embedder::new(USEM)` as shown in [Use it as a library](#use-it-as-a-library),
and enable the `int8` feature of `esp-agent`. Without the encoding the table
takes four times the flash. The general-purpose and medical models use plain
`model!("model")`. Check that the resulting image fits the application partition
before flashing, especially with Potion 4M: 16 MiB of total flash does not
guarantee it will fit. Rebuild any stored embeddings when you switch models.

[potion-2m]: https://huggingface.co/minishlab/potion-base-2M
[pubmedbert-2m]: https://huggingface.co/NeuML/pubmedbert-base-embeddings-2M
[potion-4m]: https://huggingface.co/minishlab/potion-base-4M

## Credits

`esp-agent` started as a fork of
[`static-models-bm`](https://github.com/qdrant-labs/static-models-bm) by
[qdrant-labs](https://github.com/qdrant-labs), created by
[AstraBert](https://github.com/AstraBert). The tokenizer, the embedder, and the
idea of running static embedding models on bare metal all come from that work.
Huge thanks and the utmost respect to AstraBert for it.

AstraBert is also the author of
[`statembed`](https://github.com/AstraBert/statembed), the reference that the
tokenizer and pooling are validated against.

## License

`esp-agent` is licensed under the [Apache License 2.0](LICENSE).
