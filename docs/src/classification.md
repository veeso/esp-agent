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
esp-agent = { version = "0.8", default-features = false, features = ["classifier", "int8"] }
```

## Classify a technical fault

In `faults.rs`, give each label a few example phrases. `add_examples` embeds them once and
keeps only their vectors. `classify` embeds the query and returns up to `top_k`
labels, best first, each with its score.

```rust
{{#include ../../examples/classification/src/faults.rs:faults}}
```

At startup, the firmware creates an embedder from its embedded model
(`USEM`) and passes it to the `faults` module to build the classifier.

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

Use `classify(&report, 1)` to request only the best match. Read its `label` to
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

At startup, the firmware creates an embedder from its embedded model
(`USEM`) and passes it to the `routes` module to build the classifier.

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

## How labels are ranked

- A label scores as its best example, so adding phrases never lowers its score.
- Each label appears once in the results.
- Results come back by descending cosine similarity. Labels with equal scores
  keep the order in which they were first added.
- `top_k` larger than the number of labels returns every label, and `top_k` of
  zero returns none.
- A classifier with no labels returns no results. `add_examples` with an empty
  slice adds nothing, so it never creates a label.
- A query with no known words scores every label `0.0`, so the labels come back
  in the order they were added.

`similarity(a, b)` compares two texts with the same embedder and returns their
cosine similarity, for example to check how close a phrase is to a known one.

## How a decision is made

`decide` takes the query and a `MatchPolicy` and follows these steps. The first
step that applies decides.

1. It checks the policy. A threshold that is not finite or lies outside
   `0.0..=1.0` returns a `PolicyError`, even when the query would have been
   rejected anyway.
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
choose thresholds.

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

`ClassifierLimits` bound a classifier. `SemanticClassifier::new` uses the
default of 16 labels and 64 examples in total, and `with_limits` takes your own:

| Error             | Cause                                                  |
| ----------------- | ------------------------------------------------------ |
| `TooManyLabels`   | A new label would exceed `max_labels`.                 |
| `TooManyExamples` | The examples would take the total past `max_examples`. |

An addition that would exceed a limit stores nothing, not even the examples of
a batch that would have fit. The results are never longer than the number of
labels.

The cached payload of each example consists of its embedding and one `usize`
index identifying its label:

| Item                            | Payload on 32-bit chips      |
| ------------------------------- | ---------------------------- |
| One example                     | `dim * 4 + 4` bytes          |
| One example with a 64-dim model | 260 bytes                    |
| The 64 default examples         | 16,640 bytes, about 16.3 KiB |

Budget separately for the labels, spare vector capacity, and allocator overhead.
With stored labels and at least one requested hit, allow space for the query
embedding and tokenizer workspace. Ranking uses one `f32` score and one
`usize` index per stored label (8 bytes per label on these chips), even for a
single hit. Stable sorting can require temporary storage. The returned vector
holds up to `min(top_k, label_count)` results, each with a cloned label and
its score. A decision allocates the query embedding, one score per label, and at
most one result per label.
