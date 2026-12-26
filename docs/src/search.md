# Search

Semantic search finds the stored texts closest in meaning to a query. The
firmware embeds the texts, embeds the query, and ranks the results on the chip.

Search is behind the `search` [feature flag](crates.md#feature-flags) of
`esp-agent`, which is on by default. It enables the [`ranking`](ranking.md)
module that holds the `Query` every search takes. Enable `int8` for the µSEM
model used below.

```toml
[dependencies]
esp-agent = { version = "0.10", features = ["int8"] }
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
its `score`, insertion `index`, and `payload`.

A `Corpus` does the embedding for you. `Corpus::new(embedder)` creates it. It stores texts with a payload each,
embeds every text and every query with that `Embedder`, and returns `TextHit`
values with the `score`, `index`, `text`, and `payload`. `Corpus::search` takes
a `Query` and the number of hits. Hits borrow the corpus, never the query. The
firmware keeps the `Corpus` for as long as it needs the stored texts.

```rust
use esp_agent::search::Corpus;
use esp_agent::{Embedder, Model, Query, model};

static USEM: Model = model!("model", encoding = "int8-row");
let embedder = Embedder::new(USEM);
let mut corpus = Corpus::new(embedder);
corpus.insert("A watchdog reset in the log means the main task stopped responding.", 2);
for hit in corpus.search(Query::new("What does a watchdog reset mean?"), 3).expect("a semantic search cannot fail") {
    // hit.score, hit.text, hit.payload
}
```

`Query::new(text)` ranks by meaning. The same `Query` type, with a
[ranking, a filter, and a hint](ranking.md), also drives classification and
turns.

Firmware can use a [`Chunker`](chunker.md) to split documents before inserting
their passages into a `Corpus`, which embeds and indexes them in RAM. To do that
work on the build machine and search the result in flash, pack the documents
into a `PackedCorpus`, which takes the same `Query` and returns the same hits.
See [Packed Knowledge](packed-corpus.md).

## Ranking rules

A semantic search ranks entries by descending cosine similarity and keeps
insertion order when scores tie. A `k` larger than the corpus returns every
entry. A `k` of zero returns no hits. A query with no known words scores every
entry `0.0`, so the first entries inserted appear first. A query without a
filter or a hint ranks exactly like this.

## Advanced search options

`Query` adds the constraints, and each one is optional. The buffers of a search
belong to `search_into`.

### Reuse buffers

`Corpus::search_into` takes the buffers it works in. Pass a `Vec::with_capacity(k)`
for the hits. For semantic and hybrid searches, pass a warm `Scratch`. For
lexical and hybrid searches, pass a warm `LexicalScratch`. Calls reuse the
buffers and allocate only if they need to grow. A failed search leaves the hits
untouched. Use `corpus.text(hit.index)` to borrow the original text of a
`Hit`. `Index::search_into` fills the hits vector when you already have a
query vector.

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

### Strict filters

`filter` takes a closure that reads the payload of an entry. It runs before the
best `k` are chosen, so an entry it rejects never appears, even when it scores
higher than every entry it accepts. When nothing qualifies, the result is empty:
the search never falls back to entries outside the filter. The closure can
capture the state of the device.

Reuse the `embedder`, `Corpus`, and `Query` from [Two levels](#two-levels).
Revision 2 has its own reset instructions. Revision 3 has no matching manual.

```rust
{{#include ../../crates/esp-agent/tests/default_model.rs:manual_lookup}}
```

### Context hints

`hint` takes a closure too, but it only orders the entries the filter accepts.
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

### Hybrid search

An embedding model can rank error `E43` above `E42` for a question about
`E42`, because it represents codes poorly. A lexical index finds the exact
terms instead: it keeps codes, numbers, and units whole, so `E42`, `3.3V`, and
`7mm` are single terms, and it scores them with BM25 after lowercasing. Hybrid
search combines both rankings. The lexical index is optional. Build the corpus
with `with_lexical_index`, then choose the ranking on the query.

Reuse the `embedder`, `Corpus`, and `Query` from [Two levels](#two-levels).
Add the imports below to look up `E42` and rank the E42 text first.

```rust
    use esp_agent::Ranking;
{{#include ../../crates/esp-agent/tests/default_model.rs:hybrid_lookup}}
```

`Ranking::semantic()`, `Ranking::lexical()`, `Ranking::hybrid(weight)`, and
`Ranking::reciprocal_rank(k)` are the rankings a corpus runs.
[Ranking](ranking.md#the-rankings) describes each one, how hybrid fusion scores
an entry, and the errors a query returns. A corpus returns
`SearchError::UnsupportedRanking` for the turns-only `Ranking::word_overlap()`.

Each branch keeps a bounded pool of candidates: the best `max(top_k, candidates)`
entries, never more than the corpus holds, where `candidates` is the field of
`LexicalConfig` and defaults to 32. The semantic pool holds entries with a cosine
similarity above zero, and the lexical pool holds entries with a BM25 score above
zero. An entry that is in neither pool is never a hit, and a paraphrase with few
shared words stays eligible through the semantic pool. The filter runs once per
entry before either pool is built, so neither branch can return an entry it
rejects. The hint orders the fused result and never changes the pools. Hits come
back hinted first, then by descending score, then by insertion order, so repeated
searches return the same order and evidence.

Each hit carries `semantic` and `lexical` fields. A field is `Some(Component { rank, score })`
when the entry was in that branch's pool, with the rank starting at one, and `None`
otherwise. The `score` of a hit is the fused score for a hybrid ranking and the BM25
score for a lexical one. A semantic search leaves both fields empty.

Keep a `LexicalScratch` and pass it to `search_into` to reuse its buffers. Warm
it with the largest pool you need. With warm buffers and a hits vector that has
room for `top_k` hits, a lexical or hybrid search does not allocate.

#### Size the lexical index

The index has no hard cap. It grows with the corpus, like the vector index, and
every `insert` feeds it. Load the corpus, then read the heap it holds:

```rust
{{#include ../../crates/esp-agent/tests/default_model.rs:hybrid_size}}
```

`heap_size` adds up the term strings, the posting lists, and the lengths of the
entries. `LexicalIndex::terms` counts the distinct terms. Budget the following
buffers in `LexicalScratch` for lexical and hybrid searches.

- Four bytes per entry for BM25 scores.
- One bit per distinct indexed term, rounded up to whole bytes, to ignore
  repeated query terms.
- Two pools of 28 bytes per candidate slot, each sized to
  `min(entry_count, max(top_k, candidates))`. With the default limit and
  `top_k` at most 32, the pools together need at most 1,792 bytes.

These figures exclude spare capacity and allocator overhead. The
[baseline](baseline.md#hybrid-search) reports the measured heap, flash,
latency, and quality for the reference corpora.

## Example with the semantic search console

The example embeds `usem-500k-en` and searches this corpus.

```rust
{{#include ../../examples/common/src/corpus.rs}}
```

With the `embedder` from [Two levels](#two-levels), embed each sentence once at startup.

```rust
let mut corpus = Corpus::new(embedder);
{{#include ../../examples/semantic-search/src/main.rs:search_setup}}
```

The console knows the number of sentences in advance, so it creates the corpus
with `Corpus::with_capacity(embedder, CORPUS.len())` to reserve space
for all of them.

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
