# Diagnosing from a Manual

An operator at a pump controller types "What does error E42 mean?". The firmware should answer with
the sentence from the manual that explains it, say where in the manual it comes from, or say that
no evidence was returned. This guide builds that console from the pieces of `esp-agent`:
the [chunker](chunker.md) splits the manual, [search](search.md) finds the passages, the
[classifier](classification.md) keeps device actions away from the manual, and the
[evidence extractor](evidence.md) returns the sentences that answer the question.

The complete firmware is the `evidence` example. Every excerpt below comes from it, so the code on
this page is the code that runs on the board.

Enable the features of the four capabilities. `evidence` enables `search`, and `int8` is for the
µSEM model.

```toml
[dependencies]
esp-agent = { version = "0.10", default-features = false, features = ["chunker", "classifier", "evidence", "int8"] }
```

## The manual

The example embeds the manual of a pump controller in flash. It has seven paragraphs, one per
topic: the housing, installation, motor protection, water protection, maintenance, the firmware
update, and the warranty. It is built to be hard in the ways real manuals are:

- Two procedures differ only in their thresholds and error codes. The motor stops at 85°C and
  shows `E42`. The water sensor stops at 45°C and shows `E43`.
- A step has a prerequisite: "Before opening the housing, disconnect the mains supply and wait 5
  minutes." The seal replacement that follows is only safe after it.
- A procedure has a prohibition: "Do not update the firmware while the pump is running."
- Numbers carry units (`85°C`, `2000 operating hours`), and identifiers carry digits (`E42`, `X1`).
- Some questions have no answer: the manual does not mention a price or Bluetooth.

## Split the manual

Give the chunker the sections that you already know, one per paragraph, each with a tag. A passage
never crosses a section, and its `Metadata` keeps the byte range in the manual. Create the chunker
from the embedder of the firmware:

```rust
{{#include ../../examples/evidence/src/manual.rs:chunk}}
```

Index a section only if it fits in one passage. This keeps each procedure and its conditions
together. A fragment could contain an instruction with no visible clue that a prerequisite was
split off. Store the passage's `Metadata` as the payload to trace answers back to the manual:

```rust
{{#include ../../examples/evidence/src/manual.rs:index}}
```

## Keep device actions out of the manual

A console that serves both questions and commands must not search the manual for "turn off the
pump". A classifier with two labels, built from a few example phrases each, decides. Only a clear
match with the device-action label is held back. Everything else, including a line the classifier
is unsure about, goes to the manual, where the extractor can still abstain.

```rust
{{#include ../../examples/evidence/src/routes.rs:routes}}
```

The firmware owns what an action does. The example only prints that the line is a device action.
See [Classification and Routing](classification.md) for deciding between more routes.

## Search, then extract evidence

For each question, search the corpus for the best passages, then pass the hits to the extractor.
The search is where filters, hints, and a [hybrid ranking](search.md) belong. The extractor reads
only the hits:

```rust
{{#include ../../examples/evidence/src/main.rs:route}}
```

```rust
{{#include ../../examples/evidence/src/main.rs:answer}}
```

Each span is a verbatim sentence, or a sentence with the context it depends on. `source_range`
turns its range into bytes of the manual, so the console prints the section and the bytes next to
the text. The console allows one span per question. In the pump manual, it returns:

| Question                                        | What the console returns                                                                                                                                                        |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| At what motor temperature does the pump stop?   | `The controller stops the pump when the motor temperature exceeds 85°C. Then error E42 is shown on the display. The pump restarts only after the temperature falls below 60°C.` |
| What does error E42 mean?                       | `The controller stops the pump when the motor temperature exceeds 85°C. Then error E42 is shown on the display. The pump restarts only after the temperature falls below 60°C.` |
| How often should the impeller seal be replaced? | `Before opening the housing, disconnect the mains supply and wait 5 minutes.` together with the seal sentence                                                                   |
| How do I start a firmware update?               | The whole firmware paragraph, so the prohibition and the order of the steps stay together                                                                                       |
| What does the controller cost?                  | No evidence was returned.                                                                                                                                                       |

The third row is the reason for the context rules. The seal sentence alone tells the operator to
open the housing for a part, and the sentence before it says what must happen first. The extractor
can keep them together because they were indexed as one passage. It cannot detect an omitted
prerequisite if the instruction still looks complete. See
[Extracting Evidence](evidence.md#keep-prerequisites-and-negations).

## Handle what the manual does not say

The extraction result lets firmware check for abstention and truncation separately:

1. **Abstention.** `evidence.is_abstention()` is `true` when no span was returned. Report that
   outcome without claiming the manual lacks an answer.
2. **Truncation.** `evidence.is_truncated()` is `true` when a limit left evidence out. The example
   prints `evidence.omitted` even when it abstains. Raise `EvidenceLimits` or `ExtractorLimits`
   if the operator needs more, since a span is never cut to fit.

Below-threshold candidates have no score or distinct near-miss status in the result. In a
calibration run with `usem-500k-en`, an unanswerable question about the price scores 0.61 against
a sentence that names the controller, and the answerable "How long is the warranty?" scores 0.47.
Neither returns evidence at the default threshold of 0.64. If your firmware prefers an answer
over silence, lower `EvidencePolicy::min_similarity` with `EvidenceExtractor::with_settings`.
A lower threshold can also bring back unrelated excerpts, so measure the threshold on your own
manual and questions, as the [baseline](baseline.md#evidence-extraction) does.

The example console applies a separate display cutoff: it prints only returned spans that score
at least `0.66` (`MIN_CONFIDENCE` in `examples/evidence/src/answer.rs`). If none meet that cutoff,
it prints "No evidence was returned." even when `evidence.is_abstention()` is `false`. To show
the warranty excerpt scoring `0.47` in this example, lower both the extractor threshold and the
console cutoff. The console reports omissions separately:

```rust
{{#include ../../examples/evidence/src/answer.rs:render}}
```

## Check the evidence on your computer

The host tests answer every prompt of the example and check that each span matches its source bytes
exactly:

```sh
just test_crate esp-agent "--features chunker,classifier,evidence --test evidence_example"
```

To score your own manual, copy the approach of the fixture in `crates/esp-agent-bench/src/evidence.rs`:
write the expected spans before you run the extraction, include questions with no answer, and compare
the result with returning the top passage.

## Run it on a board

Flash the console to an ESP32-S3 and open the serial monitor from the repository root:

```sh
just run_evidence
```

For another [supported board](boards.md), use its run recipe, for example `just run_c6 evidence`.
Type the prompts of the banner, in this order: the motor threshold, `E42`, the seal, the firmware
update, the price, and `Turn off the pump`.
