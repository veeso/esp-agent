# Search

Semantic search finds the stored texts closest in meaning to a query. The
firmware embeds the texts, embeds the query, and ranks the results on the chip.

Search is behind the `search` [feature flag](crates.md#feature-flags) of
`esp-agent`, which is on by default. Enable `int8` for the µSEM model used below.

```toml
[dependencies]
esp-agent = { version = "0.8", features = ["int8"] }
```

## What it is good for

- Look up an answer in an offline FAQ or manual.
- Match free text to a fixed set of intents or commands.
- Route a request to a handler based on the best match.
- Find near-duplicate log or sensor messages.

Each search scans the whole index, so search cost grows with the number of
entries. Start with a corpus on the order of hundreds of entries and measure
latency and heap use on your board. The static models mean-pool token vectors,
so word order is lost. Choose a [model](models.md) that supports the language
of your texts and queries.

## Two levels

`Index::search(&query_vector, k)` ranks vectors you supply. Each `Hit` gives
its `score`, insertion `index`, and `payload`. When you already have a
`Knowledge` store, you can access its index and look up the original text by
index.

```rust
let query = knowledge.embedder().embed("What does a watchdog reset mean?");
for hit in knowledge.index().search(&query, 3) {
    let text = knowledge.text(hit.index);
    // hit.score, hit.payload, text
}
```

`Agent::search` does that lookup for you. It takes a `SearchQuery` with the
text and the number of hits, embeds the text using the store's embedder, and
returns `TextHit` values with the `score`, `index`, `text`, and `payload`.

```rust
use esp_agent::search::SearchQuery;

for hit in agent.search(SearchQuery::new("What does a watchdog reset mean?", 3)) {
    // hit.score, hit.text, hit.payload
}
```

## Ranking rules

The index ranks entries by descending cosine similarity and keeps insertion
order when scores tie. A `k` larger than the store returns every entry. A `k`
of zero returns no hits. A query with no known words scores every entry `0.0`,
so the first entries inserted appear first. A query without a filter or a hint
ranks exactly like this.

## Advanced search options

`SearchQuery::new(text, top_k)` is the plain query. Its builder methods add
constraints and buffers, and each one is optional.

### Reuse buffers

Keep a `Scratch` for the embedding buffers and a `Vec::with_capacity(k)` for
the hits, and pass them as `scratch` and `context_hits`. The search reserves
`k.min(knowledge.len())` slots before filtering, even if fewer entries qualify.
It fills the hits vector and returns an empty one. `Index::search_into` fills
the hits vector when you already have a query vector. Calls reuse the buffers and allocate only
if they need to grow. Use `agent.knowledge().text(hit.index)` to borrow the
original text for a hit in `context_hits`.

```rust
extern crate alloc;

use alloc::vec::Vec;
use esp_agent::model::Scratch;
use esp_agent::search::SearchQuery;

let mut scratch = Scratch::new();
let mut hits = Vec::with_capacity(3);
agent.search(
    SearchQuery::new("What does a watchdog reset mean?", 3)
        .scratch(&mut scratch)
        .context_hits(&mut hits),
);
```

### Strict filters

`filter` takes a closure that reads the payload of an entry. It runs before the
best `k` are chosen, so an entry it rejects never appears, even when it scores
higher than every entry it accepts. When nothing qualifies, the result is empty:
the search never falls back to entries outside the filter. The closure can
capture the state of the device.

Use the imports and `USEM` model from the [quick start](index.md). Revision
2 has its own reset instructions. Revision 3 has no matching manual.

```rust
{{#include ../../crates/esp-agent/tests/default_model.rs:manual_lookup}}
```

### Context hints

`hint` takes a closure too, but it only orders the entries the filter accepts.
The search evaluates it once per eligible entry for a nonzero limit.
Matching entries rank first. Within each group, scores descend and ties keep
insertion order. A hint can change which entries make the top `k`, and it
never adds an entry the filter rejected. Here error 9 puts the cable check
first for revision 2.

```rust
{{#include ../../crates/esp-agent/tests/default_model.rs:manual_hint}}
```

### Look up one chapter of a manual

The SQLite guide from [Splitting Documents](chunker.md) tags every passage with
its chapter. A filter on `metadata.tag` keeps the lookup inside one chapter, and
a chapter with no passages returns no hits.

```rust
{{#include ../../crates/esp-agent/tests/chunker.rs:chapter_filter}}
```

## Example with the semantic search console

The example embeds `usem-500k-en` and searches this corpus.

```rust
{{#include ../../examples/common/src/corpus.rs}}
```

At startup it embeds each sentence once and builds the agent.

```rust
{{#include ../../examples/semantic-search/src/main.rs:search_setup}}
```

For each query, it reuses its buffers, measures the search time, and prints
the ranked sentences.

```rust
{{#include ../../examples/semantic-search/src/main.rs:search_answer}}
```

From the repository root, run the command for your board.

```sh
just run_s3
# ESP32-S31, ESP32-C5, ESP32-C6, ESP32-P4, ESP32, ESP32-S2, ESP32-C2, ESP32-C3, ESP32-C61, or ESP32-H2
just run_s31
just run_c5
just run_c6
just run_p4
just run_esp32
just run_s2
just run_c2
just run_c3
just run_c61
just run_h2
```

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
