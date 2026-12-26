# Classification and Routing

A classifier ranks labels you define by how close their example phrases are in
meaning to a query. Use it to sort a message into a category, or to route a
request to diagnostics, a manual lookup, or device control. It needs no
document store, no conversation, and no training.

The result is a candidate, not a decision. A score says how close the query is
to a label's examples. When firmware needs a decision, `decide` applies a policy
to the ranking: the query matches one label, is ambiguous between close labels,
or is unknown. Firmware still checks the request against its own policy and
device state before it acts.

Classification is behind the `classifier` [feature flag](crates.md#feature-flags)
of `esp-agent`. Enable `int8` for the µSEM model used below.

```toml
[dependencies]
esp-agent = { version = "0.10", default-features = false, features = ["classifier", "int8"] }
```

## Classify a technical fault

In `faults.rs`, give each label a few example phrases. `add_examples` embeds them once and
keeps only their vectors. `classify` takes a [`Query`](ranking.md) with the text
and returns up to `top_k` `RankedLabel` values, best first, each with its label
and score.

```rust
{{#include ../../examples/classification/src/faults.rs:faults}}
```

The firmware keeps an `Embedder` over its embedded model (`USEM`) in a `static`.

```rust
{{#include ../../examples/classification/src/main.rs:agent}}
```

At startup, it passes the embedder to the `faults` module to build the classifier.

```rust
{{#include ../../examples/classification/src/main.rs:classifier_setup}}
```

For each report entered at the serial prompt, the firmware prints the labels
and their cosine scores.

```rust
{{#include ../../examples/classification/src/main.rs:classify}}
```

From the repository root, flash the example and open the serial monitor on an
ESP32-S3 with:

```sh
just run_classification
```

For another [supported board](boards.md), select the scenario with its run
recipe, for example `just run_c6 classification`. Type `voltage drop` and press
Enter. The first result, `Electrical 1.000`, matches one of the electrical
examples exactly. Try `The bearing is making a strange noise` to see the
mechanical label rank first for a paraphrase.

## Route a fault report

Use `classify(Query::new(&report), 1)` to request only the best match. Read its `label` to
choose a destination, such as a mechanical or electrical diagnostics queue.
Read its `score` to apply a threshold calibrated on your own fault reports
before routing them.

Classification is prototype-based. The classifier compares the query with the
examples you wrote and has no trained head, so it does not promise to
generalize to phrasings that are far from every example. Add the phrases your
operators actually use, and measure the results on your own data.

## Match, clarify, or reject a request

In `routes.rs`, give each route a few example phrases. `add_examples` embeds
them once and keeps only their vectors. `POLICY` holds the thresholds the
firmware applies.

```rust
{{#include ../../examples/matcher/src/routes.rs:routes}}
```

The firmware keeps an `Embedder` over its embedded model (`USEM`) in a `static`.

```rust
{{#include ../../examples/matcher/src/main.rs:agent}}
```

At startup, it passes the embedder to the `routes` module to build the classifier.

```rust
{{#include ../../examples/matcher/src/main.rs:classifier_setup}}
```

For each request entered at the serial prompt, the firmware decides and prints
the outcome.

```rust
{{#include ../../examples/matcher/src/main.rs:decide}}
```

From the repository root, flash the example and open the serial monitor on an
ESP32-S3 with:

```sh
just run_matcher
```

For another [supported board](boards.md), select the scenario with its run
recipe, for example `just run_c6 matcher`. A session with µSEM-500K-en looks like
this:

```text
> turn on the pump
DeviceControl 1.000
lead over the next route: 0.531
> show the pump instructions
Did you mean DeviceControl or ManualLookup?
> best chocolate cake recipe
Not supported: no label is close enough in meaning
```

The first request is one of the examples, so it matches exactly and leads the
next route by a wide margin. The second scores 0.811 for device control and
0.734 for the manual lookup. The lead of 0.077 is under the default margin of
0.15, so the classifier asks instead of guessing. The third scores at most 0.136
for any route, under the 0.20 minimum.

## Rank with a filter, a hint, or exact terms

`classify` takes the same [`Query`](ranking.md) as search and turns. Its
`filter` removes labels before ranking, its `hint` puts preferred labels first,
and its ranking can add exact terms to the meaning. A classifier built with
`with_lexical_index` keeps BM25 postings of the example texts, so a hybrid query
can tell `E42` from `E43` when an embedding cannot. Build the index before the
first `add_examples`: a classifier that already holds examples returns
`ClassifierError::LateLexicalIndex`.

```rust
use esp_agent::classifier::SemanticClassifier;
use esp_agent::ranking::{LexicalConfig, Query, Ranking};
use esp_agent::{Embedder, Model, model};

static USEM: Model = model!("model", encoding = "int8-row");

{{#include ../../crates/esp-agent/tests/classifier.rs:classify_hybrid}}
```

The labels `42` and `43` have one example each, and the label `0` is a manual
that the filter excludes. Semantic ranking narrowly favors `43` for the query
about `E42`. Hybrid ranking at 0.7 favors `42`. A `RankedLabel` also reports the
`example_index` of the best example and, for a hybrid ranking, the `semantic`
and `lexical` component of that example. Their ranks count examples, not
labels.

A lexical query with no matching terms returns no labels. A hybrid query keeps
examples with a positive cosine or BM25 score, so it can return a label even
without shared terms. An example admitted by a branch with zero weight can have
a final score of zero.

A ranking that cannot run returns a `SearchError` before the query is embedded.
`Ranking::word_overlap()` is for command turns, and `classify` returns
`SearchError::UnsupportedRanking` for it.

## How labels are ranked

- A label scores as its best example. With semantic ranking, adding examples
  never lowers its score. BM25 statistics and hybrid fusion can change existing
  example scores as the classifier grows.
- Each label appears once in the results.
- The hint is evaluated once per ranked label after its best example is chosen.
  Results come back hinted labels first, then by descending score. Labels with
  equal scores keep the order in which they were first added. The score is the
  cosine similarity for a semantic ranking, the BM25 score for a lexical one, and
  the fused score for a hybrid one.
- A filter removes a label before the best examples are chosen, so a rejected
  label never appears.
- `top_k` larger than the number of ranked labels returns all ranked labels.
  A `top_k` of zero returns none.
- A classifier with no labels returns no results. `add_examples` with an empty
  slice adds nothing, so it never creates a label.
- With semantic ranking, a query with no known words scores every eligible label
  `0.0`. Without a hint, ties follow the order in which the labels were added.

`similarity(a, b)` compares two texts with the embedder of the classifier and returns
their cosine similarity, for example to check how close a phrase is to a known one.

## How a decision is made

`decide` takes a `Query` and a `MatchPolicy` and follows these steps. The first
step that applies decides.

1. It checks the policy. A threshold that is not finite or lies outside
   `0.0..=1.0` returns a `PolicyError`, even when the query would have been
   rejected anyway. A ranking other than `Ranking::semantic()` returns
   `PolicyError::IncompatibleRanking`, because the thresholds are calibrated on
   cosine similarity. The filter of the query applies, and the hint is ignored:
   a hint never decides a match.
2. It tokenizes the query. No tokens at all is `Unknown(EmptyInput)`. No known
   token is `Unknown(NoKnownTokens)`, whatever the policy. A known-token ratio
   below `min_known_token_ratio` is `Unknown(TooFewKnownTokens)`.
3. A classifier with no labels returns `Unknown(NoCandidates)`.
4. It ranks the labels by cosine similarity, best first. Equal scores keep the
   order in which the labels were first added.
5. When no label scores at least `min_similarity`, or the query embeds to the
   zero vector, the query is `Unknown(BelowMinSimilarity)`.
6. With one label at or above `min_similarity`, that label is `Matched`.
7. With several, a gap between the best two smaller than `min_margin`, or equal
   scores, is `Ambiguous`. It holds the best label and every viable label within
   `min_margin` of it, in rank order. Otherwise the best label is `Matched`.

A score equal to `min_similarity` is viable. A positive lead equal to
`min_margin` is enough to win. A tie for the highest viable score is always
ambiguous.

`classify` is the raw ranking with every score; use it to inspect scores while you
choose thresholds, and to rank with a hybrid query.

### Evidence

Every decision holds an `Evidence` value, and `MatchDecision::evidence` returns
it for any outcome.

| Field               | Meaning                                                                       |
| ------------------- | ----------------------------------------------------------------------------- |
| `best_score`        | The score of the best label, or `None` when no label was scored.              |
| `runner_up_margin`  | The gap between the best and the second label, or `None` with fewer than two. |
| `known_token_ratio` | The share of the query's tokens that the model knows, from `0.0` to `1.0`.    |

### Unknown queries

| Reason               | Cause                                                                              |
| -------------------- | ---------------------------------------------------------------------------------- |
| `EmptyInput`         | The query has no tokens, such as an empty or blank string.                         |
| `NoKnownTokens`      | The model knows none of the query's tokens.                                        |
| `TooFewKnownTokens`  | The known-token ratio is below `min_known_token_ratio`.                            |
| `NoCandidates`       | The classifier has no labels.                                                      |
| `BelowMinSimilarity` | The query embeds to the zero vector, or no label scores at least `min_similarity`. |

`UnknownReason` implements `Display`, so firmware can print the reason as the
example does.

## Choose the thresholds

`MatchPolicy::DEFAULT` sets a minimum similarity of 0.20, a minimum margin of
0.15, and a minimum known-token ratio of 0.5. They are starting points measured
with Potion 2M, not universal values. Measure them again on your own requests
and on any other model.

- 0.20 is the `MIN_SEARCH_SCORE` of the [baseline](baseline.md). The baseline's
  off-topic query scores 0.095 at best with Potion 2M.
- µSEM-500K-en scores the off-topic query 0.337 against the sample corpus,
  above the 0.20 minimum. Firmware that must refuse such questions needs a
  higher minimum, and its own test with questions from its users.
- 0.15 makes the classifier ask on close calls. It asks on the baseline's two
  labeled ties, which lead by 0.122 and 0.048, and on the two ranking questions
  Potion 2M gets wrong, which lead by 0.098 and 0.016. It also asks on one
  question the model ranks right, which leads by 0.041, and matches the other
  four, which lead by at least 0.16.
- 0.5 requires at least half of all tokens emitted by WordPiece to be known.
  Each known piece and each unknown token counts once. The classifier rejects
  queries with no tokens or no known tokens before checking this ratio.

Build a policy with the setters, which are `const`:

```rust
use esp_agent::classifier::MatchPolicy;

const LOOKUP: MatchPolicy = MatchPolicy::DEFAULT.min_margin(0.08);
```

Use separate policies for different risks. A read-only lookup can accept a
nearer label with a smaller margin, while a command that switches hardware
should keep the stricter default and ask when in doubt.

## Vectors computed elsewhere

`add_prototype(label, saved_fingerprint, &vector)` stores a vector you
embedded ahead of time as one example of a label, so the firmware does not
embed the phrase. When you save a vector, store the embedding model's
`fingerprint()` in the same record. When you restore the vector, read
`saved_fingerprint` from that record, not from the currently loaded model.
The [fingerprint](reference/model-image.md#fingerprint) covers only the model,
so embed with the same `EmbedderConfig` as the classifier. The classifier
refuses a vector that cannot be compared:

| Error               | Cause                                                      |
| ------------------- | ---------------------------------------------------------- |
| `ModelMismatch`     | The vector was embedded by another model.                  |
| `DimensionMismatch` | The vector length differs from the model's embedding size. |
| `NonFiniteVector`   | The vector holds a `NaN` or an infinity.                   |

## Limits and memory

`ClassifierLimits` bound a classifier. `SemanticClassifier::new(&embedder)` uses the
default of 16 labels and 64 examples in total. `SemanticClassifier::with_limits` takes
`&embedder` and your own limits:

| Error             | Cause                                                  |
| ----------------- | ------------------------------------------------------ |
| `TooManyLabels`   | A new label would exceed `max_labels`.                 |
| `TooManyExamples` | The examples would take the total past `max_examples`. |

An addition that would exceed a limit stores nothing, not even the examples of
a batch that would have fit. The results are never longer than the number of
labels.

The cached payload of each example consists of its embedding and two `usize`
values: the label that owns it and its position among the examples of that label.

| Item                            | Payload on 32-bit chips                        |
| ------------------------------- | ---------------------------------------------- |
| One empty classifier            | 184 bytes, 64 of them its copy of the embedder |
| One example                     | `dim * 4 + 8` bytes                            |
| One example with a 64-dim model | 264 bytes                                      |
| The 64 default examples         | 16,896 bytes, about 16.5 KiB                   |

The copy of the embedder holds settings and references, and every classifier of
one model shares the same table in flash.

Budget separately for the labels, each with a `usize` example count (4 bytes on
these chips) and any alignment padding, as well as spare vector capacity and
allocator overhead.
A classifier built with `with_lexical_index` also holds the postings of the
example texts, which `LexicalIndex::heap_size` reports.
With stored labels and at least one requested hit, allow space for the query
embedding and tokenizer workspace. Semantic classification and decisions scan
the examples and keep one winner per eligible label. Their ranking workspace
grows with the number of labels. Lexical and hybrid rankings use a workspace
that grows with the number of examples, including scratch for the postings.
Classification returns up to `min(top_k, label_count)` results. A decision
returns at most one result per label. Each result includes a cloned label,
its score, and the winning example's evidence.
