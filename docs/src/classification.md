# Classification and Routing

A classifier ranks labels you define by how close their example phrases are in
meaning to a query. Use it to sort a message into a category, or to route a
request to diagnostics, a manual lookup, or device control. It needs no
document store, no conversation, and no training.

The result is a candidate, not a decision. A score says how close the query is
to a label's examples. Firmware still checks the request against its own policy
and device state before it acts.

Classification is behind the `classifier` [feature flag](crates.md#feature-flags)
of `esp-agent`. It is off by default and needs neither search nor turns:

```toml
[dependencies]
esp-agent = { path = "../esp-agent/crates/esp-agent", default-features = false, features = ["classifier"] }
```

## Classify a technical fault

In `faults.rs`, give each label a few example phrases. `add_examples` embeds them once and
keeps only their vectors. `classify` embeds the query and returns up to `top_k`
labels, best first, each with its score.

```rust
{{#include ../../examples/classification/src/faults.rs:faults}}
```

At startup, the firmware creates an embedder from its embedded model
(`POTION`) and passes it to the `faults` module to build the classifier.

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

## Vectors computed elsewhere

`add_prototype(label, &vector)` stores a vector you embedded ahead of time as
one example of a label, so the firmware does not embed the phrase. Embed it
with the same model and `EmbedderConfig`, or the scores mean nothing. The
classifier refuses a vector that cannot be compared:

| Error               | Cause                                                      |
| ------------------- | ---------------------------------------------------------- |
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

| Item                                | Payload on 32-bit chips      |
| ----------------------------------- | ---------------------------- |
| One example                         | `dim * 4 + 4` bytes          |
| One example with potion-2M (64 dim) | 260 bytes                    |
| The 64 default examples             | 16,640 bytes, about 16.3 KiB |

Budget separately for the labels, spare vector capacity, and allocator overhead.
With stored labels and at least one requested hit, allow space for the query
embedding and tokenizer workspace. Ranking uses one `f32` score and one
`usize` index per stored label (8 bytes per label on these chips), even for a
single hit. Stable sorting can require temporary storage. The returned vector
holds up to `min(top_k, label_count)` results, each with a cloned label and
its score.
