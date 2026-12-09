# Quality and Resource Baseline

The baseline is a frozen, labeled workload plus the measurements of one release
on it. It gives firmware authors a reference for the cost and behavior of
`esp-agent`, and each feature milestone reuses the same protocol to show what it
adds. Only the configuration below is qualified:

| Setting             | Reference value                                                                  |
| ------------------- | -------------------------------------------------------------------------------- |
| Board               | ESP32-S3-WROOM-1-N16R8 development board                                         |
| CPU clock           | `CpuClock::max()`, 240 MHz                                                       |
| PSRAM               | present on the module, not enabled                                               |
| Toolchain           | espup `esp` toolchain 1.100.0.0                                                  |
| Profile             | release: `opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`                   |
| Features            | `esp-agent/turns`, `example-common/measure`                                      |
| Model               | potion-base-2M, Hugging Face revision `389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da` |
| `model.safetensors` | SHA-256 `f95ffde02ad06f63ae38eb9d400038cd5ccaf8411ec3cb650c6025113f96cbb8`       |
| `tokenizer.json`    | SHA-256 `e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50`       |
| Embedder            | `EmbedderConfig::default()`: `max_length` 512, `normalize` true                  |
| Corpus              | the eight sentences of `examples/common/src/corpus.rs`, top 3 hits               |
| Home                | the two lamps of `examples/home-assistant`                                       |

The results do not qualify other chips, other models, a build with PSRAM
enabled, or other settings. Each of those needs its own run of the commands in
[Reproduce the baseline](#reproduce-the-baseline).

## Workloads

Two workloads run on the host and on the board. Each case has a label, a kind
(ranking, command, ambiguous, or unsupported), and an expected outcome. The
labels are the human truth: a failing case is a result, and the expected
outcome is never edited to make it pass.

The search cases query the corpus. Indexes refer to the corpus order.

```rust
{{#include ../../examples/common/src/baseline.rs:search_cases}}
```

The turn cases each run in a fresh conversation with a fresh home, and the last
line of a case decides it.

```rust
{{#include ../../examples/common/src/baseline.rs:turn_cases}}
```

A case passes under these rules:

- `Top(i)`: the text at index `i` ranks first, whatever its score.
- `NoMatch`: no hit, or a best score under 0.20. Text with no known tokens,
  such as an empty line or runes, embeds to the zero vector, and a search then
  still returns hits with score 0.0, which counts as no match.
- `Tie(a, b)`: texts `a` and `b` rank first and second, in either order.
- A turn case passes when the last reply equals the expected reply exactly.

## Budgets

These are the budgets a release must meet on the reference board.

| Measure                   | Budget                                   |
| ------------------------- | ---------------------------------------- |
| Flash image               | at most 9 MiB                            |
| Peak heap                 | at most 90% of the 73,744-byte heap      |
| Stack high-water          | at most 75% of the main stack            |
| Warm search latency       | at most 50 ms per query                  |
| Warm turn latency         | at most 100 ms per line                  |
| Cold latency              | at most 500 ms                           |
| Warmed search allocations | 0                                        |
| Board quality             | same pass count as the host per workload |

## Host quality and timing

The host report shows quality and allocations, which do not depend on the
machine beyond floating-point rounding, and timings from criterion. Host timing
tracks trends only: it does not predict chip latency.

Machine: Linux 6.1.190+ x86_64\
Compiler: rustc 1.100.1 (20ddd0171 2026-11-25)

### Configuration

| Setting                   | Value                                                            |
| ------------------------- | ---------------------------------------------------------------- |
| Target                    | x86_64-linux                                                     |
| Profile                   | release                                                          |
| Model revision            | 389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da                         |
| model.safetensors SHA-256 | f95ffde02ad06f63ae38eb9d400038cd5ccaf8411ec3cb650c6025113f96cbb8 |
| tokenizer.json SHA-256    | e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50 |
| max_length                | 512                                                              |
| normalize                 | true                                                             |
| Dimensions                | 64                                                               |
| Vocabulary size           | 29528                                                            |
| Corpus size               | 8                                                                |
| Hits per search           | 3                                                                |

### Quality

| Kind        | Passed | Total |
| ----------- | -----: | ----: |
| ranking     |      7 |     7 |
| command     |      6 |     6 |
| ambiguous   |      5 |     5 |
| unsupported |      6 |     6 |
| all         |     24 |    24 |

| Case                | Kind        | Result | Detail                                               |
| ------------------- | ----------- | ------ | ---------------------------------------------------- |
| capital-of-france   | ranking     | pass   | 5 (0.763), 6 (0.123), 2 (0.017)                      |
| exact-auburn-fox    | ranking     | pass   | 1 (1.000), 0 (0.556), 2 (0.086)                      |
| boiling-water       | ranking     | pass   | 6 (0.611), 7 (0.113), 3 (0.099)                      |
| wifi-chip           | ranking     | pass   | 4 (0.687), 1 (0.305), 0 (0.253)                      |
| revenue-growth      | ranking     | pass   | 2 (0.659), 3 (0.107), 0 (0.095)                      |
| vector-engine       | ranking     | pass   | 3 (0.717), 7 (0.208), 4 (0.206)                      |
| memory-safety       | ranking     | pass   | 7 (0.789), 3 (0.121), 4 (0.104)                      |
| empty               | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| unknown-runes       | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| off-topic           | unsupported | pass   | 4 (0.054), 2 (0.051), 5 (0.035)                      |
| two-foxes           | ambiguous   | pass   | 0 (0.538), 1 (0.409), 5 (0.046)                      |
| two-rust-texts      | ambiguous   | pass   | 3 (0.554), 7 (0.419), 4 (0.145)                      |
| typo-turn-on-desk   | command     | pass   | The desk lamp is on.                                 |
| paraphrase-put-on   | command     | pass   | The desk lamp is on.                                 |
| typo-turn-off-floor | command     | pass   | The floor lamp is off.                               |
| dim-desk-30         | command     | pass   | The desk lamp is at 30 percent.                      |
| set-floor-40        | command     | pass   | The floor lamp is at 40 percent.                     |
| group-on            | command     | pass   | The living room lights are on.                       |
| which-lamp          | ambiguous   | pass   | Which lamp, the desk lamp or the floor lamp?         |
| on-or-off           | ambiguous   | pass   | Sorry, I did not understand. Try "Turn on the lamp". |
| clarified-dim       | ambiguous   | pass   | The desk lamp is at 37 percent.                      |
| weather             | unsupported | pass   | Sorry, I did not understand. Try "Turn on the lamp". |
| unknown-lamp        | unsupported | pass   | Please give the full command and name a lamp.        |
| out-of-range        | unsupported | pass   | Sorry, I did not understand. Try "Turn on the lamp". |

### Allocations

| Path                                    | First use | Warmed |
| --------------------------------------- | --------: | -----: |
| Embedder::embed_with (SENTENCE)         |         7 |      0 |
| Agent::search_with (8 texts, top 3)     |         8 |      0 |
| Home::respond ("turn on the desk lamp") |        10 |      9 |

### Timing

| Benchmark                         |      Mean |           95% interval |
| --------------------------------- | --------: | ---------------------: |
| embed/embed/paragraph             | 316.89 µs | 315.28 µs to 319.36 µs |
| embed/embed/sentence              |   5.27 µs |     5.16 µs to 5.40 µs |
| embed/embed_into/sentence         |   5.24 µs |     5.13 µs to 5.42 µs |
| embed/pool/512_ids                |  14.40 µs |   14.12 µs to 14.73 µs |
| search/agent_search/1024          | 130.41 µs | 128.64 µs to 132.78 µs |
| search/agent_search/4096          | 497.45 µs | 495.63 µs to 499.87 µs |
| search/agent_search/8             |   6.08 µs |     6.03 µs to 6.16 µs |
| search/agent_search_with/1024     | 129.74 µs | 128.32 µs to 131.42 µs |
| search/agent_search_with/4096     | 516.09 µs | 503.94 µs to 531.73 µs |
| search/agent_search_with/8        |   5.91 µs |     5.86 µs to 5.97 µs |
| search/cosine_similarity/dim64    |  95.58 ns |   94.40 ns to 97.15 ns |
| search/index_search/1024          | 123.15 µs | 122.42 µs to 124.00 µs |
| search/index_search/4096          | 488.80 µs | 485.95 µs to 492.46 µs |
| search/index_search/8             |   1.03 µs |     1.02 µs to 1.03 µs |
| search/insert/1024                |   7.45 ms |     7.44 ms to 7.46 ms |
| search/insert/8                   |  55.97 µs |   55.84 µs to 56.13 µs |
| tokenize/encode/paragraph         | 308.03 µs | 303.64 µs to 313.88 µs |
| tokenize/encode/sentence          |   4.59 µs |     4.52 µs to 4.66 µs |
| tokenize/encode/unknown_words     |   2.54 ms |     2.54 ms to 2.55 ms |
| tokenize/encode_with_unk/sentence |   4.51 µs |     4.44 µs to 4.60 µs |
| tokenize/normalize/accented       |   2.68 µs |     2.68 µs to 2.69 µs |
| tokenize/normalize/ascii          |   2.39 µs |     2.38 µs to 2.40 µs |
| tokenize/normalize/cjk            |   3.08 µs |     3.01 µs to 3.17 µs |

## Board measurements

The `baseline` firmware runs the same cases once at boot and prints a Markdown
report. The measures mean:

- **Flash image**: the size of the image that `espflash save-image` writes.
- **Peak heap**: the highest number of heap bytes in use at once since boot,
  from the heap statistics of `esp-alloc`.
- **Index bytes**: the heap that building the knowledge store takes.
- **Scratch bytes**: the heap that the first pass of the search workload adds
  for its scratch buffers and hit list.
- **Stack used**: the high-water mark of the main stack. The firmware paints
  the free stack after board setup and scans for the first changed word.
- **Cold latency**: the first query or line after boot, with empty scratch
  buffers and after the knowledge store was built.
- **Warm latency**: the mean over 16 passes of the workload after two warm-up
  passes.
- **Allocations, first use**: heap allocations of the first pass.
- **Allocations, warmed**: heap allocations of the second pass, which reuses the
  buffers the first pass sized.
- **Energy**: unmeasured. This baseline does not use an instrument.

A turn case starts a fresh conversation, so its warmed allocations equal its
first-use allocations: the pass never reuses a conversation. Only the search
workload reuses its buffers between passes.

### Reference results

The maintainer ran `just baseline_s3` on the reference board. The toolchain and
the flash image below come from the same recipe run in an Amp orb with the same
pinned toolchain, because the board run did not capture those lines.

```text
rustc 1.100.0-nightly (860c29730 2026-11-16) (1.100.0.0)
LLVM version: 23.1.2
espflash 4.7.0
Flash image: 8234640 bytes
```

The firmware prints the Debug name of the clock, `_240MHz`, which is
`CpuClock::max()`.

### Board configuration

| Setting        | Value                                             |
| -------------- | ------------------------------------------------- |
| Chip           | ESP32-S3                                          |
| CPU clock      | _240MHz                                           |
| PSRAM          | not enabled                                       |
| Profile        | release                                           |
| Features       | ESP32-S3, esp-agent/turns, example-common/measure |
| Model revision | 389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da          |
| max_length     | 512                                               |
| normalize      | true                                              |

### Board measurements

| Measure                       | Value                |
| ----------------------------- | -------------------- |
| Heap size                     | 73744 bytes          |
| Peak heap                     | 3848 bytes           |
| Index bytes                   | 2540 bytes           |
| Scratch bytes                 | 420 bytes            |
| Stack used                    | 4112 of 322684 bytes |
| Search cold latency           | 1024 us              |
| Search warm latency           | 586 us per query     |
| Turn cold latency             | 2000 us              |
| Turn warm latency             | 2943 us per line     |
| Search allocations, first use | 8                    |
| Search allocations, warmed    | 0                    |
| Turn allocations, first use   | 1399                 |
| Turn allocations, warmed      | 1399                 |
| Search quality                | 12 of 12 passed      |
| Turn quality                  | 12 of 12 passed      |
| Energy                        | unmeasured           |

### Failing cases

none

### Budget check

Every budget holds. The board passes the same number of cases as the host in
both workloads.

| Measure                   | Budget                              | Result                       |
| ------------------------- | ----------------------------------- | ---------------------------- |
| Flash image               | at most 9 MiB                       | 8,234,640 bytes, 87%         |
| Peak heap                 | at most 90% of the 73,744-byte heap | 3,848 bytes, 5%              |
| Stack high-water          | at most 75% of the main stack       | 4,112 of 322,684 bytes, 1.3% |
| Warm search latency       | at most 50 ms per query             | 0.59 ms                      |
| Warm turn latency         | at most 100 ms per line             | 2.94 ms                      |
| Cold latency              | at most 500 ms                      | 1.0 ms search, 2.0 ms turn   |
| Warmed search allocations | 0                                   | 0                            |
| Board quality             | same pass count as the host         | 12 of 12 and 12 of 12, equal |

## Reproduce the baseline

From the repository root, with the espup toolchain and the standard Rust
toolchain 1.100 installed:

```sh
just download_test_model
just baseline_host
just baseline_s3
```

`just download_test_model` fetches the pinned model and checks its checksums.
`just baseline_host` runs every benchmark and prints the host report after the
`Machine:` and `Compiler:` lines. `just baseline_report` prints the report again
from the last benchmark run. `just baseline_s3` prints the compiler and
`espflash` versions, builds the `baseline` firmware, prints the flash image
size, flashes the board, and opens the monitor, where the firmware prints its
report.

CI appends the host report to the summary of each benchmark run.
