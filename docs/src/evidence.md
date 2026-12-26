# Extracting Evidence

An operator who asks "When does the motor shut down?" wants one sentence and the
place it comes from, not the whole manual. An evidence extractor takes the hits of
a [search](search.md) and returns short, verbatim slices of them. Each slice comes
with its byte range, the hit and the corpus entry it belongs to, the payload stored
with that entry, and a score, so the operator can read it and locate its source.

The extractor never writes text of its own. A span is always one contiguous slice of
one hit, and it is never joined to a slice of another hit. Context cues keep conditions
and warnings with the selected sentence or reject it when they indicate missing context.
If no complete span can be returned, the extractor abstains. Firmware decides how to
present the result.

Extraction is behind the `evidence` [feature flag](crates.md#feature-flags) of
`esp-agent`, which enables `search`. Enable `int8` for the µSEM model used below.

```toml
[dependencies]
esp-agent = { version = "0.10", features = ["evidence", "int8"] }
```

## Extract evidence from a search

Search with the filters, hints, and ranking that you need, then pass the hits and the
question to `extract`. The example indexes one sentence from the manual and asks when the
motor shuts down. `EvidenceExtractor::new(&embedder)` creates the extractor from the embedder, and
`EvidenceLimits::new(2, 256)` allows at most two spans and 256 bytes in total.

```rust
{{#include ../../crates/esp-agent/tests/evidence.rs:extract}}
```

The first span is `The motor automatically shuts down when its temperature exceeds 85°C.`
Its `range` is a byte range of its hit, `hit` is the position of the hit in
`candidates`, `index` is the insertion position of the text in the corpus, and `payload`
is the value stored with it. A semantic or a hybrid search works the same way. A filter
keeps its meaning, because the extractor reads only the hits.

For another policy or other limits, call
`EvidenceExtractor::with_settings(&embedder, policy, limits)`. The extractor keeps its
own copy of the settings and does not borrow the embedder.

## How the extractor works

1. It reads at most `max_candidates` hits and embeds the question once.
2. It splits each hit into sentences with their byte ranges, embeds up to `max_sentences`
   of them, and scores each by its cosine similarity with the question.
3. It keeps the sentences at or above `min_similarity`, best first. An all-zero query vector
   abstains, and all-zero sentence vectors never qualify. Equal scores keep the order of the
   hits and then of the text, so the result is deterministic.
4. It expands each sentence to the context it needs and merges spans that touch in one hit.
   A complete shorter duplicate that preserves its governing context competes at its own
   rank if it fits the remaining byte budget and no pending longer span containing it fits.

A sentence ends after `.`, `?`, or `!` followed by whitespace or the end of the hit. A newline
alone may be a line wrap and does not end a sentence.
A decimal number such as `2.5`, a version such as `v1.2`, or a numbered reference such as
`Fig. 3` does not end a sentence at its period.

## Trace a span to its source

The range of a span is relative to its hit. When you split the manual with a
[chunker](chunker.md) and store the `Metadata` of each passage as its payload, the span
leads back to the source document. This fixture treats each paragraph as a self-contained
section. It indexes only sections that fit in a single passage:

```rust
{{#include ../../examples/evidence/src/manual.rs:chunk}}
```

```rust
{{#include ../../examples/evidence/src/manual.rs:index}}
```

`source_range` adds the start of the passage to the range of the span. The slice of the
document at that range is exactly the text of the span. Spans from the same hit never overlap,
but overlapping passages can produce overlapping source ranges. The extractor does not know
the source document or passage offsets.

The `evidence` example prints one answer span at most and reports omissions even when no span
is returned:

```rust
{{#include ../../examples/evidence/src/main.rs:answer}}
```

## Keep prerequisites and negations

A sentence rarely stands alone in a manual. The extractor expands the selected sentence
with four rules, which match the words of `ContextCues` ignoring ASCII case:

1. A sentence that starts with an _opener_, such as "Then", "This", or "It", continues the
   one before it, so the span starts there. If an earlier sentence holds a _qualifier_,
   such as "before", "if", "unless", "only", "never", "must", or "do not", the span starts at the
   earliest of them, because a prerequisite or a prohibition governs what follows.
2. A first sentence that still starts with an opener has its context in an earlier
   passage, which the extractor cannot see. It is dropped, not returned dangling.
3. A qualifier immediately after the selected sentence or after a chain of openers belongs
   to the span, along with the intervening sentences. The qualifier can start with an
   ordinary subject, as in "The supply must be disconnected first."
4. A span of more than `max_context_sentences` sentences gives the whole passage unless the
   passage starts with a dangling opener, in which case the selected sentence is dropped.

`EvidenceSpan::context` says what the extractor did: `SpanContext::Sentence` is the
selected sentence alone, `Expanded` adds its neighbors, and `Passage` is the whole passage.
In the pump manual, the excerpt for "What does error E42 mean?" includes the shutdown
temperature, the error display, and the restart condition: "The pump restarts only after
the temperature falls below 60°C." The excerpt for "How often should the impeller seal be
replaced?" includes the instruction to disconnect the mains supply first.

Keep instructions, prerequisites, and prohibitions together when indexing your manual.
The extractor sees each hit's text but does not interpret its payload or join neighboring
hits. It cannot detect a split-off condition if the remaining instruction appears complete.
Omit incomplete procedure fragments from the evidence corpus rather than quoting them alone.

The default cues are English. Set `EvidencePolicy::cues` to a `ContextCues` with the
openers and qualifiers of another language.

## Detect abstention and truncation

An empty result means that no evidence was returned, not that the manual lacks an answer.
Check abstention and truncation independently; a limit can leave no room for any complete
span:

```rust
{{#include ../../crates/esp-agent/tests/evidence.rs:abstain}}
```

`Evidence::is_truncated` is `true` when a limit left something out, and `Evidence::omitted`
counts it:

| Field of `Omitted` | What it counts                                                   |
| ------------------ | ---------------------------------------------------------------- |
| `candidates`       | Hits beyond `max_candidates`, which were not read                |
| `sentences`        | Sentences beyond `max_sentences`, which were not scored          |
| `spans`            | Spans left out because `max_spans` was reached                   |
| `bytes`            | Spans left out because they would exceed `max_total_bytes`       |
| `unreliable`       | Sentences dropped because their context lies outside the passage |

A span that does not fit is left out whole, so the output never holds a cut sentence. A
smaller span after it can still fit. `unreliable` does not make a result truncated: the
extractor could not isolate that sentence, so it did not return it.

## Limits and policy

`EvidenceLimits` bound what a call returns. `ExtractorLimits` cap the candidates and
scored sentences and bound their bookkeeping memory. Context and omission counting scan
the text without collecting all its sentence ranges. Embedding still uses tokenizer scratch
for the text it processes. Every limit must be at least one, and `extract`
returns `EvidenceError::InvalidLimits` before it reads a candidate otherwise.

| Setting                                  | Default | What it bounds                                              |
| ---------------------------------------- | ------- | ----------------------------------------------------------- |
| `EvidenceLimits::max_spans`              | by call | Spans in the result                                         |
| `EvidenceLimits::max_total_bytes`        | by call | Bytes of all spans together                                 |
| `ExtractorLimits::max_candidates`        | 8       | Hits that are read                                          |
| `ExtractorLimits::max_sentences`         | 64      | Sentences that are embedded and scored                      |
| `ExtractorLimits::max_context_sentences` | 4       | Sentences of a span before it becomes the whole passage     |
| `EvidencePolicy::min_similarity`         | 0.64    | The lowest cosine similarity that makes a sentence evidence |
| `EvidencePolicy::identifier_weight`      | 0.0     | The maximum boost when all distinct query identifiers match |

The threshold is a starting point that depends on the model. A threshold below the
similarity of an unrelated sentence returns an answer to a question that the manual does
not answer, and a threshold above the similarity of a relevant sentence abstains on a
question that the manual does answer. Measure it on your own texts, as the
[baseline](baseline.md#evidence-extraction) does.

An identifier is a word of the question that holds an ASCII digit, such as `E42`, `2000`,
or `PX-200`. Matching ignores case but keeps internal hyphens: `PX-200` matches `px-200`,
not `AX-200` or `200`. With a weight above zero, matching considers at most the first 1024
bytes of the question and each sentence, ignoring a trailing word cut at that boundary.
The boost is proportional to the share of distinct query identifiers the sentence repeats.
It reorders the sentences that passed the threshold and never admits one.

See [Diagnosing from a Manual](diagnostics.md) for the whole flow, from splitting the manual to
routing the question, with the code of the example.

## Run the evidence example

The `evidence` example indexes the manual of a pump controller, with seven sections, and answers
questions about it on the serial console. Each answer shows the score, the section, the bytes of
the manual, and the sentences themselves. From the repository root, flash it and open the
serial monitor on an ESP32-S3 with:

```sh
just run_evidence
```

For another [supported board](boards.md), select the scenario with its run recipe, for
example `just run_c6 evidence`. Ask `At what motor temperature does the pump stop?` to get the
sentence with 85°C and none of the water thresholds. Ask `What does error E42 mean?` to get
the sentence that stops the pump together with the one that shows the error. Ask
`What does the controller cost?` and the console says no evidence was returned. Type
`Turn off the pump` and the console leaves the request to the firmware instead of searching the
manual.

The console requires a command verb before routing a line as a device action. Ask
`Can I update the firmware while the pump is running?` to see the manual's prohibition. The
console uses a score floor calibrated for its manual and model: `Can I update the firmware over
Bluetooth?` returns no evidence. The score is a retrieval signal, not proof that the manual
supports a requested method.

## Run the tests

The excerpts above run as tests on your computer:

```sh
just test_crate esp-agent "--features evidence --test evidence"
just test_crate esp-agent "--features chunker,classifier,evidence --test evidence_example"
```
