# Splitting Documents

A chunker cuts a document into passages that firmware can index. Every passage is
an exact slice of the source text. It comes with its document ID, its position,
its byte range, and an optional section tag, so a search hit leads back to the
place it came from. Each passage fits a token budget that you set, counted with
the tokenizer of the embedder that indexes it.

For example, split a maintenance log into passages and use their byte ranges to
show the entries surrounding a reported fault. The input is UTF-8 text that
firmware already has. You can also store, print, or send the passages directly.

Chunking is behind the `chunker` [feature flag](crates.md#feature-flags) of
`esp-agent`. Enable `int8` for the µSEM model used below.

```toml
[dependencies]
esp-agent = { version = "0.9", default-features = false, features = ["chunker", "int8"] }
```

The example below also indexes the passages, so it adds `search`.

## Split, index, and trace a search result

The `chunker` example embeds a four-chapter operating guide for the SQLite CLI.
It walks through creating a readings database, inspecting measurements, exporting
a report, and checking a backup. Each chapter occupies a byte range of the
same text in flash. The procedures use commands from the
[SQLite command-line reference](https://www.sqlite.org/cli.html). The limits are
token counts: a passage aims for `MIN_TOKENS`, never exceeds `MAX_TOKENS`, and
repeats at most `OVERLAP_TOKENS` of the passage before it.

```rust
{{#include ../../examples/chunker/src/manual.rs:limits}}
```

The firmware stores a payload of its own next to each passage. The passage
metadata says where the text comes from, and the application adds a link to the
command reference.

```rust
{{#include ../../examples/chunker/src/manual.rs:payload}}
```

`agent.chunker(config)` takes a `ChunkConfig` and validates it against the settings of
the agent, as the direct constructor `Chunker::new` does with an embedder.
`split_sections` returns the passages, and each one is inserted with its payload.
The passages borrow only the manual and the tags, so inserting them does not
conflict with using the agent or the store.

```rust
{{#include ../../examples/chunker/src/manual.rs:split_and_index}}
```

A search hit carries the payload, so the firmware prints the document, the
passage, the section, and the reference URL. It uses the byte range to display
the original excerpt.

```rust
{{#include ../../examples/chunker/src/main.rs:trace}}
```

From the repository root, flash the example and open the serial monitor on an
ESP32-S3 with:

```sh
just run_chunker
```

For another [supported board](boards.md), select the scenario with its run
recipe, for example `just run_c6 chunker`. Ask `How do I export a CSV report with column headers?`
to retrieve the commands that write `report.csv`. The console prints the chapter
`Export a CSV report`, the byte range, and the excerpt containing `.once report.csv`.

To go from the passages to a short, attributed answer, see
[Diagnosing from a Manual](diagnostics.md).

## Choose a strategy

| Strategy                 | Cuts                                          | Embeds text |
| ------------------------ | --------------------------------------------- | ----------- |
| `ChunkConfig::Recursive` | At the separators you list, in priority order | No          |
| `ChunkConfig::Semantic`  | At the token limit or a change of topic       | Yes         |

A recursive chunker tries the first separator, and cuts the pieces that are still
too long at the next one. The separator stays at the end of the piece before it.
Adjacent pieces merge until they reach the minimum. When no separator matches,
the text is cut at word boundaries, and a word that is too long for the budget is
cut at character boundaries.

A semantic chunker reads sentences and lines in order. It splits any that exceed
`max_tokens` into smaller units before embedding. It embeds each resulting unit
once and compares meaningful vectors with the average of the passage so far. A passage ends
before a unit that would exceed the maximum, or, once the passage holds the
minimum, before a unit whose cosine similarity is below the threshold. A unit that
the model knows no word of stays in the passage and never changes its topic. The
chunker keeps one running sum, not the vectors of the document.

## Limits

Both strategies share these rules, which `Chunker::new` checks before any text is
split:

- `max_tokens` is a hard limit that includes the overlap. It is at least one and at
  most the `max_length` of the embedder.
- `min_tokens` is a preference, not above `max_tokens`. A shorter passage still
  appears when the text or a boundary leaves nothing to merge.
- `overlap_tokens` is below `max_tokens` and limits how many tokens a passage can
  repeat from a contiguous suffix of the previous passage. If a cut falls inside
  a word, the suffix can include part of that word. The chunker chooses the cuts
  first, then shortens or omits the overlap to keep the passage within budget.
- A separator is never empty, and a threshold is a number from `-1.0` to `1.0`.

Tokens are counted on the original slice, so every unknown word costs one token
even when the model gives it no vector. Split and index with the same embedder
configuration, so the budget that the chunker checked is the one the store uses.

## Sections

`split_sections` takes sections that you identified, such as the chapters of a
manual. They must partition the text: each one is nonempty, starts and ends on a
character boundary, and starts where the previous one ends, from the first byte to
the last. Otherwise the call returns `ChunkError::InvalidSection` before it splits
anything. No passage and no overlap crosses a section boundary, and the passages
carry the tag of their section. Ordinals count across the sections of a document.

## Repeatable results

The same text and limits always give the same passages, so the IDs of a document
repeat. The IDs are the document ID you give and the ordinal of the passage. They
do not survive edits to the text: after a change, split and index the document
again.
