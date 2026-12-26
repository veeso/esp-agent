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
  the [technical fault example](https://esp-agent.veeso.dev/classification.html#classify-a-technical-fault),
  and match, clarify, or reject a request with the evidence for each decision. See the
  [request matcher example](https://esp-agent.veeso.dev/classification.html#match-clarify-or-reject-a-request).
- Split documents into token-bounded passages that trace back to their source bytes, then
  index them. See the [document splitting guide](https://esp-agent.veeso.dev/chunker.html).
- Return short, verbatim, attributed evidence from search hits, with the prerequisites and
  negations a sentence depends on, or abstain. See the
  [evidence guide](https://esp-agent.veeso.dev/evidence.html) and the
  [manual diagnostics walkthrough](https://esp-agent.veeso.dev/diagnostics.html).
- Pack documents on the host into a read-only corpus that the firmware searches in
  flash, with no run-time chunking, passage embedding, or index building. Semantic
  and hybrid searches still embed the query on the device. See the
  [packed knowledge guide](https://esp-agent.veeso.dev/packed-corpus.html).
- Recognize declared commands and pass typed actions to firmware. The
  [home assistant example](https://esp-agent.veeso.dev/turns.html#example-with-the-home-assistant)
  shows how to clarify which lamp the user means and resolve “it” in a follow-up.
- Rank every request the same way. Search, classification, and turns take one `Query`
  with a ranking, a strict filter, and a soft hint. See the
  [ranking guide](https://esp-agent.veeso.dev/ranking.html).

The `esp-agent` facade always exposes the model layer as its `model` module,
with `Embedder`, `Model`, and `model!` at the crate root. It adds stored-text search as its `search` module through the
default `search` feature. Enable `turns` to add the `turns` module for
conversations, or turn off default features to leave search out. You can
also depend directly on the layers you need. Retrieval, classification, entity resolution, and conversations share the ranking and
model layers and can be used independently or together. See the [crate guide](https://esp-agent.veeso.dev/crates.html).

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

To split documents into passages without search, add the `chunker` feature.

```toml
[dependencies]
esp-agent = { version = "0.10", default-features = false, features = ["chunker", "int8"] }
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

To decide instead of rank, `decide` applies a `MatchPolicy` to the same ranking. A query
matches one label, is ambiguous between close labels, or is unknown, and every decision
carries its evidence:

```rust
use esp_agent::Query;
use esp_agent::classifier::{MatchDecision, MatchPolicy};

match classifier.decide(Query::new("turn on the pump"), &MatchPolicy::default())? {
    MatchDecision::Matched(route, evidence) => { /* act on route.label */ }
    MatchDecision::Ambiguous(routes, evidence) => { /* ask which one was meant */ }
    MatchDecision::Unknown(reason, evidence) => { /* say it is not supported */ }
}
```

`Evidence::best_score` holds the highest score when labels were scored.
`runner_up_margin` holds the gap to second place when at least two labels were
scored. `known_token_ratio` is the fraction of query tokens the model knows.

The starting points, measured with Potion 2M, are `min_similarity(0.20)`, `min_margin(0.15)`,
and `min_known_token_ratio(0.5)`. Each threshold must be finite and within
`0.0..=1.0`, including both endpoints. An invalid threshold makes `decide`
return a `PolicyError`. A decision is a label,
not a command or a safety decision. Run the [request matcher console](https://esp-agent.veeso.dev/classification.html#match-clarify-or-reject-a-request)
on an ESP32-S3 with `just run_matcher`.

### Split a document into passages

A `Chunker` cuts a document into passages that fit a token budget. Every passage is an exact
slice of the source, with its document ID, position, byte range, and an optional section tag.
It needs the `chunker` feature, and no document store. Tokens are counted with the tokenizer
of the embedder, unknown words included. `Chunker::new(&embedder, config)` validates the
configuration:

```rust
use esp_agent::chunker::{ChunkConfig, Chunker};

let config = ChunkConfig::Recursive {
    min_tokens: 16,
    max_tokens: 96,
    overlap_tokens: 8,
    separators: &["\n\n", "\n", " "],
};
let chunker = Chunker::new(&EMBEDDER, config)?;
let text = "Device log\nTemperature sensor connected.\n";
for passage in chunker.split(1, text)? {
    assert_eq!(passage.text, &text[passage.metadata.range]);
}
```

`ChunkConfig::Semantic` cuts where the topic changes instead. `max_tokens` is a hard limit
that includes the overlap, and `min_tokens` is a preference. With both `chunker` and
`search`, index each passage and retrieve its original source bytes:

```rust
use esp_agent::Query;
use esp_agent::search::Corpus;

let mut corpus = Corpus::new(EMBEDDER);
for passage in chunker.split(1, text)? {
    corpus.insert(passage.text, passage.metadata);
}
for hit in corpus.search(Query::new("temperature sensor"), 1)? {
    let excerpt = &text[hit.payload.range.clone()];
    assert_eq!(hit.text, excerpt);
}
```

Run the
[document splitting example](https://esp-agent.veeso.dev/chunker.html) on an ESP32-S3 with
`just run_chunker`.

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

The `packed-corpus` example compares loading a packed corpus with building the
same corpus in memory. `just bench_packed_corpus_s3` now times the first packed
load and reuses that corpus for the query measurements. The table records an
earlier run that timed a packed reload and the first in-memory build:

| Measure                  | In-memory `Corpus` | `PackedCorpus`         |
| ------------------------ | ------------------ | ---------------------- |
| Setup time               | 593 ms (build)     | 14 ms (reload)         |
| Heap                     | 109,664 B          | 1,556 B                |
| Flash                    | 15,858 B           | 73,234 B               |
| Semantic query           | 2,077 µs           | 3,107 µs               |
| Hybrid query             | 4,255 µs           | 5,582 µs               |
| Largest score difference | reference          | 0 (same top 3 indices) |

Measured with the release profile on an ESP32-S3 (revision v0.2) on 2026-12-18.
The first packed load was not timed, and query latencies are after warm-up. The
comparison ran with a 204,800-byte heap, because the in-memory corpus fails an
allocation with the default 73,744-byte heap. The
[Packed Knowledge guide](https://esp-agent.veeso.dev/packed-corpus.html#measured-costs)
has the details.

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

See [`examples/semantic-search`](examples/semantic-search) for a complete
firmware that uses the library.

## Supported boards

The library has no HAL dependency and builds for every Espressif target. The
examples that embed `usem-500k-en` produce application images of about 0.9 MB.
4 MB of flash is sufficient when the application partition can hold the image.
The `partition-model` example and the general-purpose and medical models need
16 MiB. CI builds and lints the examples for each supported chip. The measurements
come from an ESP32-S3.

| Chip      | Architecture | Rust target                     | Example feature | Run recipe  |
| --------- | ------------ | ------------------------------- | --------------- | ----------- |
| ESP32-S3  | Xtensa       | `xtensa-esp32s3-none-elf`       | `esp32s3`       | `run_s3`    |
| ESP32-S31 | RISC-V       | `riscv32imafc-unknown-none-elf` | `esp32s31`      | `run_s31`   |
| ESP32-C5  | RISC-V       | `riscv32imac-unknown-none-elf`  | `esp32c5`       | `run_c5`    |
| ESP32-C6  | RISC-V       | `riscv32imac-unknown-none-elf`  | `esp32c6`       | `run_c6`    |
| ESP32-P4  | RISC-V       | `riscv32imafc-unknown-none-elf` | `esp32p4`       | `run_p4`    |
| ESP32     | Xtensa       | `xtensa-esp32-none-elf`         | `esp32`         | `run_esp32` |
| ESP32-S2  | Xtensa       | `xtensa-esp32s2-none-elf`       | `esp32s2`       | `run_s2`    |
| ESP32-C2  | RISC-V       | `riscv32imc-unknown-none-elf`   | `esp32c2`       | `run_c2`    |
| ESP32-C3  | RISC-V       | `riscv32imc-unknown-none-elf`   | `esp32c3`       | `run_c3`    |
| ESP32-C61 | RISC-V       | `riscv32imac-unknown-none-elf`  | `esp32c61`      | `run_c61`   |
| ESP32-H2  | RISC-V       | `riscv32imac-unknown-none-elf`  | `esp32h2`       | `run_h2`    |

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

## How it works

The library is split into layer crates, and `esp-agent` re-exports them all:

| Crate                            | What it holds                                                                                                                                                                         |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `esp-agent-model`                | `Model`, the WordPiece tokenizer, `Embedder`, and `model!`                                                                                                                            |
| `esp-agent-chunker`              | `Chunker`, `ChunkConfig`, `Passage`, and `Section` for splitting documents into passages                                                                                              |
| `esp-agent-classifier`           | `SemanticClassifier`, `RankedLabel`, `MatchPolicy`, and `ClassifierLimits` for classification and routing                                                                             |
| `esp-agent-entity-resolution`    | `EntityCatalog`, `EntityResolver`, `ResolveScope`, `TargetCatalog`, and `TargetLookup`: your entities and the resolution of references to their IDs                                   |
| `esp-agent-evidence`             | `EvidenceExtractor`, `EvidenceLimits`, `Evidence`, and `EvidenceSpan` for verbatim, attributed evidence from search hits                                                              |
| `esp-agent-ranking`              | `Ranking`, `Query`, `Index`, and `LexicalIndex`, the ranking that search, classification, and turns share                                                                             |
| `esp-agent-retrieval`            | `Corpus`, `PackedCorpus`, and `TextHit`, the stored-text search                                                                                                                       |
| `esp-agent-turns`                | `Conversation`, vocabularies, `targets!`, `target!`, and `vocabulary!`                                                                                                                |
| `esp-agent`                      | The facade: the `Embedder` and `model!` exports, the `model`, `ranking`, `chunker`, `classifier`, `entity_resolution`, `evidence`, `search`, and `turns` modules, and the crate guide |
| `esp-agent-corpus-packer`        | The host library that packs documents into a corpus artifact: `pack_corpus` and `CorpusPackerConfig`                                                                                  |
| `esp-agent-corpus-packer-macros` | The build-time helper of `pack_corpus!`                                                                                                                                               |
| `esp-agent-model-macros`         | The build-time helper of `model!`                                                                                                                                                     |
| `esp-agent-turns-macros`         | Build-time helpers for the turn macros and the `TurnCommands` derive                                                                                                                  |
| `esp-agent-patterns`             | The command pattern rules the turn crates share                                                                                                                                       |
| `esp-agent-pack`                 | The model compiler and the `esp-agent-pack` command                                                                                                                                   |

- `crates/esp-agent-model/src/lib.rs` defines the public `model!` macro. Its
  `compile_model!` helper in `crates/esp-agent-model-macros/` turns
  `tokenizer.json` into a sorted binary vocabulary and reads the shape of
  `model.safetensors` while the firmware builds. It fails the build if the
  table contains non-finite weights, has a dtype other than F32, or its size disagrees with its shape.
- `crates/esp-agent-model/src/model.rs` is the `Model` value that `model!` produces.
- `crates/esp-agent-model/src/tokenizer.rs` is a `no_std` BERT WordPiece tokenizer: normalize (clean text, CJK spacing, accent stripping, lowercase), split on whitespace and punctuation, then greedy longest-match WordPiece.
- `crates/esp-agent-model/src/embedder.rs` looks up the token rows, mean-pools them, and optionally L2-normalizes (`normalize`, default `true`). Its settings live in `EmbedderConfig`.
- `crates/esp-agent-chunker/src/chunker.rs` is `Chunker`, which validates a `ChunkConfig` and splits a text into `Passage`s. `src/recursive.rs` cuts at separators, `src/semantic.rs` cuts where the topic changes, `src/ranges.rs` counts tokens and cuts oversized pieces, and `src/passage.rs` holds `Passage`, `Metadata`, and `Section`.
- `crates/esp-agent-ranking` holds the ranking that the next three crates share: `Ranking` and `Query` (`src/ranking.rs`, `src/query.rs`), `Index` (`src/index.rs`), the BM25 `LexicalIndex` (`src/lexical.rs`), `HybridIndex` (`src/hybrid.rs`), and the fusion of the scores (`src/fusion.rs`).
- `crates/esp-agent-classifier/src/classifier.rs` is `SemanticClassifier`, which embeds the examples of each label once and ranks labels for a `Query` by their best example, and `src/policy.rs` holds `MatchPolicy`, `Evidence`, and `MatchDecision`, which `decide` returns.
- `crates/esp-agent-evidence/src/extractor.rs` is `EvidenceExtractor`, which scores the sentences of search hits against the query, selects those above a threshold, expands them with `src/context.rs`, merges the spans, and fits them into the output limits. `src/sentences.rs` splits a hit into sentences with byte ranges, `src/settings.rs` holds `EvidenceLimits`, `ExtractorLimits`, `EvidencePolicy`, and `ContextCues`, and `src/evidence.rs` holds `Evidence`, `EvidenceSpan`, `SpanContext`, and `Omitted`.
- `crates/esp-agent-retrieval/src/corpus.rs` is `Corpus`, which pairs an `Embedder` with an `Index` of `esp-agent-ranking`, keeps the original texts, and searches them for the closest ones with a `Query`.
- `crates/esp-agent-retrieval/src/packed.rs` is `PackedCorpus`, the read-only corpus that validates a corpus artifact once and searches its vectors, text, and lexical index in place, with `PackedPassage`, `PackedDocument`, and `PackedCorpusError`.
- `crates/esp-agent-corpus-packer/` is the `std` host library: `src/pack.rs` is `pack_corpus`, which chunks, embeds, and indexes documents, `src/config.rs` holds `CorpusPackerConfig` and `SourceDocument`, and `src/artifact.rs` writes the artifact. `crates/esp-agent-corpus-packer-macros/` compiles `pack_corpus!` on top of it.
- `crates/esp-agent-entity-resolution/src/lookup.rs` is the `TargetLookup` trait and `TargetMatch`, `src/catalog.rs` is `TargetCatalog<T>`, the read-only catalog that `targets!` builds, `src/entity.rs` is `EntityCatalog<T, S>`, the owned catalog that firmware fills at runtime, with `Entity<T, S>`, and `src/resolver.rs` is `EntityResolver`, which owns a catalog, caches the embedded prototypes of its entities, and resolves a reference within a scope by name, alias, and meaning.
- `crates/esp-agent-turns/src/conversation.rs` is `Conversation`, which runs conversation turns. `crates/esp-agent-turns/src/context.rs` holds its bounded memory and the `TurnHandler` types. `crates/esp-agent-turns/src/commands.rs` is the `TurnCommands` trait, the switchable `CommandHandler` and its `Vocabulary`, and the matching helpers. `crates/esp-agent-turns/src/runtime_vocabulary.rs` is `RuntimeVocabulary`, the vocabulary that firmware builds from strings at runtime. `crates/esp-agent-turns/src/semantic.rs` ranks the active phrases against a line with the ranking, filter, and hint of the query and reads the target and values of the winner from the original text. `crates/esp-agent-turns/src/spelling.rs` corrects typing mistakes toward the words of the commands and devices. `crates/esp-agent-turns/src/drafts.rs` recognizes unfinished commands, and `src/draft_conversation.rs` is `DraftConversation`, which completes them across turns. `crates/esp-agent-patterns` holds the pattern rules that the turn crate and the macros share. `crates/esp-agent-turns-macros/src/catalog.rs` and `commands.rs` compile the static catalog and command declarations, `target.rs` compiles the arguments of `target!`, and `vocabulary.rs` compiles `vocabulary!`.
- `examples/` holds one firmware crate per example, plus the code they share:
  - `examples/semantic-search` embeds the usem-500k-en model, indexes sample
    sentences in a `Corpus`, and runs an interactive serial search
    console that prints the search time and ranked matches.
  - `examples/chunker` splits a SQLite CLI guide into passages with `Chunker`, indexes them in a `Corpus`, and traces each search result back to its section and bytes.
  - `examples/evidence` answers questions about a pump controller manual with `EvidenceExtractor` and prints an excerpt with its source bytes, or reports that no evidence was returned.
  - `examples/classification` ranks mechanical and electrical faults entered at the serial prompt.
  - `examples/matcher` matches, clarifies, or rejects requests entered at the serial prompt with `SemanticClassifier::decide`.
  - [`examples/entity-resolution`](https://esp-agent.veeso.dev/entity-resolution.html#run-the-entity-resolution-example)
    is a serial console for resolving lamp references by name, alias, or description in a room.
  - `examples/home-assistant` drives two simulated lamps through `DraftConversation::turn`.
    Its catalog, vocabulary, and replies live in `src/home.rs`.
  - `examples/packed-corpus` answers questions about two synthetic manuals that `pack_corpus!` packs at build time and `PackedCorpus` searches in flash, and with its `compare` feature measures it against an in-memory `Corpus`.
  - `examples/baseline` runs the frozen baseline workload once and prints its
    board measurements.
  - `examples/partition-model` is the ESP32-S3 search console that reads its
    model from a flash partition.
  - `examples/common` holds what the examples share: the serial and chip setup
    in `src/board.rs`, the sans-IO line editor for the console in
    `src/console.rs`, the console output in `src/output.rs`, the sample
    sentences, the build script that configures the linker, and the
    usem-500k-en model in `model/` (downloaded, not tracked by git).

The tokenizer produces the same token IDs as [`statembed`](https://github.com/AstraBert/statembed) on inputs covering accents, CJK, emoji, control characters, and truncation.
Pooled embeddings agree within floating-point rounding precision.

## Build and test on a computer

The library also builds and runs on regular desktop and server computers with
the standard Rust toolchain. You do not need the ESP toolchain or a board for
this. CI checks it on Linux. The example firmware still needs a chip.

Install [rustup](https://rustup.rs), [just](https://just.systems), and the
Rust 1.100 toolchain:

```sh
rustup toolchain install 1.100 --profile minimal
```

Then build the library and run its tests for your computer:

```sh
just build_host
just test
```

Both recipes call `cargo +1.100 ... --target host-tuple`, which bypasses the ESP
toolchain pinned in `rust-toolchain.toml` and the ESP32-S3 default target in
`.cargo/config.toml`.

`just test` downloads the usem-500k-en model on first use, because the
default model tests embed it, and later runs reuse the downloaded files.

To measure test coverage, install
[cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) and the
`llvm-tools-preview` component, then run `just coverage`. It runs the same tests
and writes an LCOV report to `lcov.info`, the file CI uploads to
[Coveralls](https://coveralls.io/github/veeso/esp-agent):

```sh
rustup component add llvm-tools-preview --toolchain 1.100
just coverage
```

## Quality and resource baseline

The [baseline](https://esp-agent.veeso.dev/baseline.html) freezes one labeled
workload of search and command cases, measures it on a computer and on an
ESP32-S3 reference board, and publishes the budgets and results. It qualifies
only the configuration it lists: other chips or settings need their own run. The same workload runs for every supported model, and each model has
its own results. Reproduce it with:

```sh
just download_bench_models
just baseline_host
just baseline_sizes_s3
just baseline_s3 usem-500k-en
```

`just baseline_host` runs the benchmarks for every model and prints the host
report. `just baseline_sizes_s3` prints the release flash image size of every
model. `just baseline_s3 <model>` builds and flashes the `baseline` firmware
for one model, which prints the board measurements.

## Requirements

- A [supported board](#supported-boards) with room for the firmware image in its
  application partition. 4 MB of flash is sufficient for the examples that embed
  `usem-500k-en`. Use 16 MiB for the `partition-model` example and the larger models.
- The ESP Rust toolchain installed with [`espup`](https://github.com/esp-rs/espup),
  including `rust-src`. The repository pins version 1.100.0.0:

  ```sh
  espup install --toolchain-version 1.100.0.0
  ```

- The standard Rust 1.100 toolchain, for the library build and tests on your
  computer (see [Build and test on a computer](#build-and-test-on-a-computer)).

- `espflash` 4.6.0 or newer.
- [just](https://just.systems) for task execution.
- [dprint](https://dprint.dev) 0.56.1 and nightly rustfmt for formatting.
- [mdBook](https://rust-lang.github.io/mdBook/) 0.5.4 and
  [mdbook-mermaid](https://github.com/badboy/mdbook-mermaid) 0.17.1 for the documentation website.
- [cargo-deny](https://embarkstudios.github.io/cargo-deny/) for dependency
  policy.
- [cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) for test coverage.
- [TruffleHog](https://github.com/trufflesecurity/trufflehog) for secret
  scanning.
- [git-cliff](https://git-cliff.org) for changelog generation.
- [zizmor](https://docs.zizmor.sh) for GitHub Actions auditing.
- `curl` and `shasum`, which `just download_test_model` uses to download the
  usem-500k-en model into `examples/common/model/`. The build, run,
  Clippy, and test recipes run it for you, so you only run it by hand to
  prefetch the model.
- On ESP32-S31-Korvo-1, use the UART USB-C connector for flashing and the
  serial monitor.

On macOS with Homebrew, install the packaged tools with:

```sh
brew install cargo-deny cargo-llvm-cov dprint git-cliff just mdbook shellcheck trufflehog zizmor
rustup toolchain install nightly --profile minimal --component rustfmt
cargo install mdbook-mermaid --version 0.17.1 --locked
```

## Run the example

The build and run recipes target the example firmware crates `semantic-search`,
`chunker`, `evidence`, `classification`, `matcher`, `entity-resolution`, `home-assistant`, `packed-corpus`, and `baseline`, and for the ESP32-S3 also
`partition-model`. Select exactly one chip per build. Every command goes
through a `just` recipe:
recipes with the suffix `_s3`, `_s31`, `_c5`, `_c6`, `_p4`, `_esp32`, `_s2`, `_c2`, `_c3`, `_c61`, or `_h2` run for one chip.

### ESP32-S3

```bash
source ~/export-esp.sh
just run_s3
```

This builds, flashes, and opens the serial monitor. Press `Ctrl+R` in the
monitor to reset the board and print the output again, or `Ctrl+C` to exit.
To watch output without reflashing, run `just monitor`. To build without
flashing, run `just build_s3`.

### ESP32-S31-Korvo-1

Build the firmware without flashing:

```bash
just build_s31
```

To flash it and open the serial monitor:

```bash
just run_s31
```

This builds, flashes with the 16 MiB flash configuration, and opens the serial
monitor on the board UART USB-C connector.

### Other chips

Build or flash the firmware with the recipe of your chip:

```bash
just build_c6
just run_c6
```

Replace `c6` with `c5`, `p4`, `esp32`, `s2`, `c2`, `c3`, `c61`, or `h2` for the
other chips. The console listens and prints on both the USB Serial/JTAG port
and UART0 of the chip. The ESP32, ESP32-S2, and ESP32-C2 have no USB Serial/JTAG
port and use UART0 only.

Every target prints the startup details, list eight indexed sentences, and wait
at the interactive prompt. For example:

```text
model ready: 8000 tokens x 64 dims, int8-row table in flash
indexed 8 sentences

Indexed sentences:
  - The pump motor stops when the bearing temperature exceeds 90 degrees Celsius.
  - Replace the pump bearing when vibration rises above 7 millimeters per second.
  - ...

> Where do I type the Wi-Fi password?
<timing> us
  1. [0.853] Enter the Wi-Fi network name and password in the provisioning menu.
  2. [0.168] Connect the display data line to GPIO 21 and the clock line to GPIO 22.
  3. [0.122] After a crash, the firmware saves a core dump to flash for later analysis.

>
```

### Choose a demo

The run recipes take the demo as their first argument. Without it they flash
`semantic-search`:

```bash
just run_chunker
just run_evidence
just run_classification
just run_matcher
just run_packed_corpus
just run_s3 entity-resolution
just run_s3 home-assistant
just run_s31 home-assistant
just run_s3 semantic-search
```

An unknown name fails before anything is flashed. A second argument passes
Cargo flags, as in `just run_s3 home-assistant '--verbose'`. Cargo
flags alone, such as `just run_s3 '--verbose'`, still work and run
`semantic-search`.

### Talk to the simulated lamps

`home-assistant` controls two simulated lamps, a desk lamp and a floor lamp.
Both are called "lamp", and "living room lights" means both. It changes only
simulated state and drives no hardware. The conversation remembers up to two
targets. Type this at the prompt:

```text
> Dim the lamp to 37%
Which lamp, the desk lamp or the floor lamp?
> The desk one
The desk lamp is at 37 percent.
> Turn it on
The desk lamp is on.
> Turn on the living room lights
The living room lights are on.
> Dim it to 12%
Which lamp, the desk lamp or the floor lamp?
> Floor
The floor lamp is at 12 percent.
```

The conversation can also ask for a missing value. After "Dim the lamp" it asks
which lamp, and then for the brightness. Any new command cancels that question:

```text
> Dim the lamp
Which lamp, the desk lamp or the floor lamp?
> The desk one
To what brightness?
> 150%
To what brightness?
> 37 percent
The desk lamp is at 37 percent.
```

"It" means the last lamp only when that command acted on a single lamp. After
the command for both lamps the conversation asks for a specific one.

## Troubleshooting

- **Permission denied on `/dev/ttyACM0`:** run `sudo usermod -aG dialout $USER`, then log out and in.
- **Board not listed or `Connecting...` fails:** use a data-capable USB cable. Hold BOOT, tap RESET, release BOOT, then try again.
- **`waiting for download` after flashing:** release BOOT and tap RESET, or unplug and replug the board.
- **Flash size errors:** add `--flash-size 16mb` to the runner in `.cargo/config.toml`.

## Development

### Common tasks

Run `just` to list every recipe.

```sh
just build
just build_s3
just build_s31
just build_c5
just build_c6
just build_p4
just build_host
just download_test_model
just run_s3
just run_s31
just run_c5
just run_c6
just run_p4
just monitor
just lock
just fmt
just fmt_check
just clippy "-- -D warnings"
just clippy_features "-- -D warnings"
just doc
just book
just book_serve
just test
just coverage
just test_bench
just bench_all
just bench tokenize
just bench chunker
just bench_smoke
just bench_report
just download_bench_models
just baseline_host
just baseline_report
just baseline_sizes_s3
just baseline_s3 usem-500k-en
just clippy_bench "-- -D warnings"
just size_s3
just deny
just scan_secrets
just check
just setup_githooks
just changelog_preview 0.1.0
just changelog 0.1.0
```

For recipes with chip variants, the unsuffixed recipe runs every chip: `_s3`, `_s31`, `_c5`, `_c6`, `_p4`, `_esp32`, `_s2`, `_c2`, `_c3`, `_c61`, and then `_h2`.
`build_host`, `test`, `coverage`, `test_bench`, `clippy_bench`, the `bench` recipes, `baseline_host`, and `baseline_report` run on
your computer with the standard Rust toolchain.

### Build the documentation website

From the repository root, build the site with mdBook 0.5.4.

```sh
just book
```

The entry page is `docs/book/index.html`. To preview the site and rebuild on
changes, run `just book_serve`.

### Run the quality gate

`just check` is the local quality gate. It checks formatting and runs Clippy and
rustdoc with warnings denied for each chip. `just clippy_features` runs Clippy
for each facade feature set, on your computer and for each chip. It builds the
library for your computer with `just build_host`, lints the benchmarks with
`just clippy_bench`,
runs the library tests and the benchmark report tests once on it with `just test`
and `just test_bench`, and checks the workspace dependency policy once with
`just deny`.

### Run the benchmarks

The `esp-agent-bench` crate holds criterion benchmarks that run on your computer
with the standard Rust toolchain. Each supported model runs the same five
groups:

- `tokenize`: text normalization and WordPiece encoding.
- `embed`: turning text into vectors, and mean-pooling token ids.
- `search`: storing texts in a `Corpus`, searching it, and searching an `Index`.
- `ranking`: ranking labels and running filtered command turns.
- `chunker`: splitting one document with the recursive and the semantic strategy.

On first use, the benchmark recipes download and verify all five pinned models:
`usem-500k-en`, `usem-1m-en`, `potion-base-2M`, `pubmedbert-base-embeddings-2M`,
and `potion-base-4M`.
The numbers come from a computer, so they do not match the chip. Use them to
tell whether a change makes the library faster or slower.

```sh
just bench_all
just bench ranking
just bench_smoke
just bench_report
```

`just bench_all` runs every group, and `just bench <group>` runs one of
`tokenize`, `embed`, `search`, `ranking`, or `chunker`. `just bench_smoke` runs
every benchmark once without measuring. `just bench_report` prints the
results of the last run as one Markdown table per model. `just baseline_report` adds the
quality cases and allocation counts to that table. The HTML report is in
`target/criterion/report/index.html`.

### Enable the Git hooks

Install the tracked pre-commit hook with:

```sh
just setup_githooks
```

The hook scans staged files for secrets, checks formatting, runs Clippy, and
checks dependencies with cargo-deny.

### Update the changelog

For each release, refresh the shipped capabilities and example links in both
READMEs, the facade crate guide, and the book introduction and crate overview.
Check them against the APIs and features shipping in that release.

Commits follow the
[Conventional Commits](https://www.conventionalcommits.org) specification.
Preview or generate release notes with:

```sh
just changelog_preview 0.1.0
just changelog 0.1.0
```

### Continuous integration

GitHub Actions provides:

- A build and Clippy check for each chip.
- A Clippy check of each facade feature set on the computer and on each chip.
- Formatting, documentation, and dependency-policy checks.
- A library build, the library tests, a lint of the benchmarks, and the
  benchmark report tests on a regular computer (Linux), with the standard Rust
  toolchain.
- Benchmarks on a regular computer for every pull request and every push to
  `main`, also started by hand. The criterion report is uploaded as the
  `criterion-report` artifact for 30 days, and the results are written to the job
  summary. On pull requests from this repository the workflow also posts the
  numbers as one comment that each push updates.
- The documentation website builds on pull requests that touch the book or its
  examples and deploys to GitHub Pages from `main`.
- TruffleHog secret scanning.
- zizmor workflow-security auditing.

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
