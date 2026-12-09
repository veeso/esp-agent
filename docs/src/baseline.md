# Quality and Resource Baseline

The baseline is a frozen, labeled workload plus the measurements of one release
on it. It gives firmware authors a reference for the cost and behavior of
`esp-agent`, and each feature milestone reuses the same protocol to show what it
adds. Only the configuration below is qualified:

| Setting   | Reference value                                                    |
| --------- | ------------------------------------------------------------------ |
| Board     | ESP32-S3-WROOM-1-N16R8 development board                           |
| CPU clock | `CpuClock::max()`, 240 MHz                                         |
| PSRAM     | present on the module, not enabled                                 |
| Toolchain | espup `esp` toolchain 1.100.0.0                                    |
| Profile   | release: `opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`     |
| Features  | `esp-agent/turns`, `example-common/measure`                        |
| Models    | the three models of [Models](#models)                              |
| Embedder  | `EmbedderConfig::default()`: `max_length` 512, `normalize` true    |
| Corpus    | the eight sentences of `examples/common/src/corpus.rs`, top 3 hits |
| Home      | the two lamps of `examples/home-assistant`                         |

The results do not qualify other chips, a build with PSRAM enabled, or other
settings. Each of those needs its own run of the commands in
[Reproduce the baseline](#reproduce-the-baseline).

## Models

Every supported model runs the same workloads, so firmware authors can compare
speed, memory, and flash size. Each model is pinned to one Hugging Face
revision and checked by checksum. The tables record the revisions that the
results below were measured with.

| Model                           | Hugging Face repository               | Revision                                   | `model.safetensors` SHA-256                                        | `tokenizer.json` SHA-256                                           |
| ------------------------------- | ------------------------------------- | ------------------------------------------ | ------------------------------------------------------------------ | ------------------------------------------------------------------ |
| `potion-base-2M`                | `minishlab/potion-base-2M`            | `389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da` | `f95ffde02ad06f63ae38eb9d400038cd5ccaf8411ec3cb650c6025113f96cbb8` | `e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50` |
| `pubmedbert-base-embeddings-2M` | `NeuML/pubmedbert-base-embeddings-2M` | `175c20e200ec8780103bb998e1018df0b704a64b` | `0f5f1fd6dbb25e22edc1bd1cf8ffa5089690a33cb29ab49896eed80ef687d110` | `9355eae89d401cee6b1f7c9acaf4791191e3b22c918e5f616b6baea13b66e748` |
| `potion-base-4M`                | `minishlab/potion-base-4M`            | `9b3cff412d30be9ae8603fe10224c224f3401869` | `8a7140edd17ffab30ddcff1135eda127df57abfae856203dbd7b3d061295c31a` | `e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50` |

`potion-base-2M` is the reference model for the budgets below. The other
models are measured against the same workloads and reported without a pass or
fail verdict. A failing case is a result.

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

These are the budgets a release must meet on the reference board with
`potion-base-2M`.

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

### Host summary

| Model                         | Revision                                 | Dimensions | Vocabulary size | Search passed | Turns passed |
| ----------------------------- | ---------------------------------------- | ---------: | --------------: | ------------: | -----------: |
| potion-base-2M                | 389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da |         64 |           29528 |      12 of 12 |     12 of 12 |
| pubmedbert-base-embeddings-2M | 175c20e200ec8780103bb998e1018df0b704a64b |         64 |           30522 |      10 of 12 |     12 of 12 |
| potion-base-4M                | 9b3cff412d30be9ae8603fe10224c224f3401869 |        128 |           29528 |      12 of 12 |     12 of 12 |

### potion-base-2M

#### Configuration

| Setting                   | Value                                                            |
| ------------------------- | ---------------------------------------------------------------- |
| Target                    | x86_64-linux                                                     |
| Profile                   | release                                                          |
| Model                     | potion-base-2M                                                   |
| Hugging Face              | minishlab/potion-base-2M                                         |
| Model revision            | 389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da                         |
| model.safetensors SHA-256 | f95ffde02ad06f63ae38eb9d400038cd5ccaf8411ec3cb650c6025113f96cbb8 |
| tokenizer.json SHA-256    | e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50 |
| max_length                | 512                                                              |
| normalize                 | true                                                             |
| Dimensions                | 64                                                               |
| Vocabulary size           | 29528                                                            |
| Corpus size               | 8                                                                |
| Hits per search           | 3                                                                |

#### Quality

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

#### Allocations

| Path                                    | First use | Warmed |
| --------------------------------------- | --------: | -----: |
| Embedder::embed_with (SENTENCE)         |         7 |      0 |
| Agent::search_with (8 texts, top 3)     |         8 |      0 |
| Home::respond ("turn on the desk lamp") |        10 |      9 |

#### Timing

| Benchmark                         |      Mean |           95% interval |
| --------------------------------- | --------: | ---------------------: |
| embed/embed/paragraph             | 413.24 µs | 409.52 µs to 419.32 µs |
| embed/embed/sentence              |   6.76 µs |     6.69 µs to 6.85 µs |
| embed/embed_into/sentence         |   6.54 µs |     6.51 µs to 6.57 µs |
| embed/pool/512_ids                |  21.21 µs |   20.95 µs to 21.55 µs |
| search/agent_search/1024          | 206.27 µs | 203.46 µs to 209.61 µs |
| search/agent_search/4096          | 801.17 µs | 792.32 µs to 812.56 µs |
| search/agent_search/8             |   8.49 µs |     8.40 µs to 8.59 µs |
| search/agent_search_with/1024     | 204.10 µs | 199.02 µs to 210.61 µs |
| search/agent_search_with/4096     | 799.01 µs | 794.15 µs to 804.25 µs |
| search/agent_search_with/8        |   8.12 µs |     8.06 µs to 8.19 µs |
| search/cosine_similarity/dim64    | 161.61 ns | 160.67 ns to 162.67 ns |
| search/index_search/1024          | 191.29 µs | 190.54 µs to 192.16 µs |
| search/index_search/4096          | 767.30 µs | 764.78 µs to 770.40 µs |
| search/index_search/8             |   1.65 µs |     1.63 µs to 1.66 µs |
| search/insert/1024                |  10.60 ms |   10.33 ms to 10.93 ms |
| search/insert/8                   |  76.43 µs |   75.69 µs to 77.35 µs |
| tokenize/encode/paragraph         | 394.73 µs | 389.65 µs to 400.72 µs |
| tokenize/encode/sentence          |   5.91 µs |     5.74 µs to 6.11 µs |
| tokenize/encode/unknown_words     |   3.85 ms |     3.69 ms to 4.01 ms |
| tokenize/encode_with_unk/sentence |   5.81 µs |     5.73 µs to 5.90 µs |
| tokenize/normalize/accented       |   3.56 µs |     3.50 µs to 3.63 µs |
| tokenize/normalize/ascii          |   3.12 µs |     3.08 µs to 3.16 µs |
| tokenize/normalize/cjk            |   3.80 µs |     3.78 µs to 3.83 µs |

### pubmedbert-base-embeddings-2M

#### Configuration

| Setting                   | Value                                                            |
| ------------------------- | ---------------------------------------------------------------- |
| Target                    | x86_64-linux                                                     |
| Profile                   | release                                                          |
| Model                     | pubmedbert-base-embeddings-2M                                    |
| Hugging Face              | NeuML/pubmedbert-base-embeddings-2M                              |
| Model revision            | 175c20e200ec8780103bb998e1018df0b704a64b                         |
| model.safetensors SHA-256 | 0f5f1fd6dbb25e22edc1bd1cf8ffa5089690a33cb29ab49896eed80ef687d110 |
| tokenizer.json SHA-256    | 9355eae89d401cee6b1f7c9acaf4791191e3b22c918e5f616b6baea13b66e748 |
| max_length                | 512                                                              |
| normalize                 | true                                                             |
| Dimensions                | 64                                                               |
| Vocabulary size           | 30522                                                            |
| Corpus size               | 8                                                                |
| Hits per search           | 3                                                                |

#### Quality

| Kind        | Passed | Total |
| ----------- | -----: | ----: |
| ranking     |      7 |     7 |
| command     |      6 |     6 |
| ambiguous   |      4 |     5 |
| unsupported |      5 |     6 |
| all         |     22 |    24 |

| Case                | Kind        | Result | Detail                                               |
| ------------------- | ----------- | ------ | ---------------------------------------------------- |
| capital-of-france   | ranking     | pass   | 5 (0.589), 2 (0.289), 7 (0.131)                      |
| exact-auburn-fox    | ranking     | pass   | 1 (1.000), 0 (0.505), 4 (0.200)                      |
| boiling-water       | ranking     | pass   | 6 (0.350), 0 (0.130), 1 (0.094)                      |
| wifi-chip           | ranking     | pass   | 4 (0.520), 1 (0.235), 2 (0.200)                      |
| revenue-growth      | ranking     | pass   | 2 (0.613), 5 (-0.007), 7 (-0.026)                    |
| vector-engine       | ranking     | pass   | 3 (0.381), 7 (0.151), 0 (0.035)                      |
| memory-safety       | ranking     | pass   | 7 (0.459), 6 (0.212), 1 (0.160)                      |
| empty               | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| unknown-runes       | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| off-topic           | unsupported | fail   | 2 (0.273), 4 (0.197), 0 (0.169)                      |
| two-foxes           | ambiguous   | pass   | 1 (0.568), 0 (0.451), 4 (0.139)                      |
| two-rust-texts      | ambiguous   | fail   | 5 (0.444), 3 (0.333), 7 (0.204)                      |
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

#### Allocations

| Path                                    | First use | Warmed |
| --------------------------------------- | --------: | -----: |
| Embedder::embed_with (SENTENCE)         |         7 |      0 |
| Agent::search_with (8 texts, top 3)     |         8 |      0 |
| Home::respond ("turn on the desk lamp") |        10 |      9 |

#### Timing

| Benchmark                         |      Mean |           95% interval |
| --------------------------------- | --------: | ---------------------: |
| embed/embed/paragraph             | 426.01 µs | 421.91 µs to 430.65 µs |
| embed/embed/sentence              |   7.35 µs |     7.28 µs to 7.42 µs |
| embed/embed_into/sentence         |   7.41 µs |     7.30 µs to 7.53 µs |
| embed/pool/512_ids                |  22.09 µs |   21.51 µs to 22.81 µs |
| search/agent_search/1024          | 199.46 µs | 197.87 µs to 201.69 µs |
| search/agent_search/4096          | 796.55 µs | 789.28 µs to 805.21 µs |
| search/agent_search/8             |  10.12 µs |    9.74 µs to 10.53 µs |
| search/agent_search_with/1024     | 197.05 µs | 196.12 µs to 198.48 µs |
| search/agent_search_with/4096     | 798.21 µs | 794.08 µs to 803.44 µs |
| search/agent_search_with/8        |   9.25 µs |     8.95 µs to 9.59 µs |
| search/cosine_similarity/dim64    | 159.34 ns | 158.19 ns to 160.76 ns |
| search/index_search/1024          | 189.94 µs | 189.56 µs to 190.36 µs |
| search/index_search/4096          | 785.20 µs | 769.49 µs to 805.77 µs |
| search/index_search/8             |   1.65 µs |     1.64 µs to 1.66 µs |
| search/insert/1024                |  11.03 ms |   10.95 ms to 11.11 ms |
| search/insert/8                   |  81.17 µs |   80.59 µs to 81.85 µs |
| tokenize/encode/paragraph         | 429.00 µs | 415.47 µs to 444.76 µs |
| tokenize/encode/sentence          |   6.49 µs |     6.30 µs to 6.75 µs |
| tokenize/encode/unknown_words     |   3.29 ms |     3.23 ms to 3.36 ms |
| tokenize/encode_with_unk/sentence |   6.27 µs |     6.16 µs to 6.41 µs |
| tokenize/normalize/accented       |   3.51 µs |     3.48 µs to 3.55 µs |
| tokenize/normalize/ascii          |   3.15 µs |     3.11 µs to 3.20 µs |
| tokenize/normalize/cjk            |   3.97 µs |     3.88 µs to 4.08 µs |

### potion-base-4M

#### Configuration

| Setting                   | Value                                                            |
| ------------------------- | ---------------------------------------------------------------- |
| Target                    | x86_64-linux                                                     |
| Profile                   | release                                                          |
| Model                     | potion-base-4M                                                   |
| Hugging Face              | minishlab/potion-base-4M                                         |
| Model revision            | 9b3cff412d30be9ae8603fe10224c224f3401869                         |
| model.safetensors SHA-256 | 8a7140edd17ffab30ddcff1135eda127df57abfae856203dbd7b3d061295c31a |
| tokenizer.json SHA-256    | e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50 |
| max_length                | 512                                                              |
| normalize                 | true                                                             |
| Dimensions                | 128                                                              |
| Vocabulary size           | 29528                                                            |
| Corpus size               | 8                                                                |
| Hits per search           | 3                                                                |

#### Quality

| Kind        | Passed | Total |
| ----------- | -----: | ----: |
| ranking     |      7 |     7 |
| command     |      6 |     6 |
| ambiguous   |      5 |     5 |
| unsupported |      6 |     6 |
| all         |     24 |    24 |

| Case                | Kind        | Result | Detail                                               |
| ------------------- | ----------- | ------ | ---------------------------------------------------- |
| capital-of-france   | ranking     | pass   | 5 (0.762), 2 (0.120), 6 (0.060)                      |
| exact-auburn-fox    | ranking     | pass   | 1 (1.000), 0 (0.563), 2 (0.084)                      |
| boiling-water       | ranking     | pass   | 6 (0.595), 4 (0.120), 3 (0.089)                      |
| wifi-chip           | ranking     | pass   | 4 (0.653), 1 (0.231), 0 (0.217)                      |
| revenue-growth      | ranking     | pass   | 2 (0.660), 6 (0.081), 5 (0.033)                      |
| vector-engine       | ranking     | pass   | 3 (0.674), 4 (0.120), 6 (0.094)                      |
| memory-safety       | ranking     | pass   | 7 (0.795), 3 (0.122), 4 (0.082)                      |
| empty               | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| unknown-runes       | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| off-topic           | unsupported | pass   | 2 (0.108), 1 (0.056), 0 (0.039)                      |
| two-foxes           | ambiguous   | pass   | 0 (0.505), 1 (0.423), 5 (0.087)                      |
| two-rust-texts      | ambiguous   | pass   | 3 (0.488), 7 (0.410), 6 (0.091)                      |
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

#### Allocations

| Path                                    | First use | Warmed |
| --------------------------------------- | --------: | -----: |
| Embedder::embed_with (SENTENCE)         |         7 |      0 |
| Agent::search_with (8 texts, top 3)     |         8 |      0 |
| Home::respond ("turn on the desk lamp") |        10 |      9 |

#### Timing

| Benchmark                         |      Mean |           95% interval |
| --------------------------------- | --------: | ---------------------: |
| embed/embed/paragraph             | 431.46 µs | 429.91 µs to 433.23 µs |
| embed/embed/sentence              |   7.88 µs |     7.65 µs to 8.17 µs |
| embed/embed_into/sentence         |   7.66 µs |     7.55 µs to 7.78 µs |
| embed/pool/512_ids                |  43.63 µs |   42.40 µs to 45.38 µs |
| search/agent_search/1024          | 369.95 µs | 366.13 µs to 374.57 µs |
| search/agent_search/4096          |   1.50 ms |     1.49 ms to 1.51 ms |
| search/agent_search/8             |  10.84 µs |   10.63 µs to 11.09 µs |
| search/agent_search_with/1024     | 366.27 µs | 363.21 µs to 370.39 µs |
| search/agent_search_with/4096     |   1.59 ms |     1.54 ms to 1.66 ms |
| search/agent_search_with/8        |  10.34 µs |   10.18 µs to 10.51 µs |
| search/cosine_similarity/dim128   | 350.96 ns | 348.20 ns to 353.92 ns |
| search/index_search/1024          | 365.76 µs | 358.81 µs to 374.77 µs |
| search/index_search/4096          |   1.45 ms |     1.44 ms to 1.46 ms |
| search/index_search/8             |   3.00 µs |     2.99 µs to 3.02 µs |
| search/insert/1024                |  11.11 ms |   11.08 ms to 11.14 ms |
| search/insert/8                   |  87.72 µs |   87.36 µs to 88.13 µs |
| tokenize/encode/paragraph         | 411.47 µs | 404.49 µs to 419.60 µs |
| tokenize/encode/sentence          |   5.95 µs |     5.86 µs to 6.07 µs |
| tokenize/encode/unknown_words     |   3.43 ms |     3.41 ms to 3.45 ms |
| tokenize/encode_with_unk/sentence |   5.72 µs |     5.67 µs to 5.79 µs |
| tokenize/normalize/accented       |   3.45 µs |     3.43 µs to 3.47 µs |
| tokenize/normalize/ascii          |   3.19 µs |     3.14 µs to 3.25 µs |
| tokenize/normalize/cjk            |   4.04 µs |     3.97 µs to 4.13 µs |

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

### Firmware image size

`just baseline_sizes_s3` builds the release `baseline` firmware once per model
with the pinned toolchain and prints the size of each flash image in bytes. The
default factory application partition on the 16 MiB board holds 16,384,000
bytes with espflash 4.7.0.

| Model                         |    Flash image |
| ----------------------------- | -------------: |
| potion-base-2M                |  8235536 bytes |
| pubmedbert-base-embeddings-2M |  8554560 bytes |
| potion-base-4M                | 15829056 bytes |

### Results by model

The maintainer ran `just baseline_s3 <model>` on the reference board for each
model. The flash image sizes come from `just baseline_sizes_s3`, which builds
the same release images with the pinned toolchain. Only `potion-base-2M` is
checked against the budgets. The other rows are measurements without a verdict.

| Model                         |      Flash image |   Peak heap |             Stack used | Search cold |      Search warm | Turn cold |         Turn warm | Search quality | Turn quality |
| ----------------------------- | ---------------: | ----------: | ---------------------: | ----------: | ---------------: | --------: | ----------------: | -------------: | -----------: |
| potion-base-2M                |  8,235,536 bytes | 3,848 bytes | 4,112 of 322,676 bytes |    1,029 us | 585 us per query |  2,023 us | 2,929 us per line |       12 of 12 |     12 of 12 |
| pubmedbert-base-embeddings-2M |  8,554,560 bytes | 3,848 bytes | 4,112 of 322,684 bytes |      980 us | 686 us per query |  2,010 us | 2,950 us per line |       10 of 12 |     12 of 12 |
| potion-base-4M                | 15,829,056 bytes | 6,456 bytes | 4,112 of 322,684 bytes |    1,492 us | 965 us per query |  2,023 us | 3,316 us per line |       12 of 12 |     12 of 12 |

Failing cases by model:

- `potion-base-2M`: none.
- `pubmedbert-base-embeddings-2M`: `off-topic` (unsupported) and
  `two-rust-texts` (ambiguous). The host report fails the same two cases. The
  model ranks an off-topic query above the 0.20 minimum score, and it ranks
  text 5 above the two Rust texts that the case expects.
- `potion-base-4M`: none.

`potion-base-4M` boots and runs from its 15,829,056-byte image, which leaves
554,944 bytes free in the factory application partition.

### Reference results

The maintainer ran `just baseline_s3 potion-base-2M` on the reference board.
The toolchain and the flash image below come from the same recipe run in an Amp
orb with the same pinned toolchain, because the board run did not capture those
lines. The archived image was 8,235,440 bytes. The release image for the
current benchmark comparison is 8,235,536 bytes.

```text
rustc 1.100.0-nightly (860c29730 2026-11-16) (1.100.0.0)
LLVM version: 23.1.2
espflash 4.7.0
Flash image: 8235440 bytes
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
| Model          | potion-base-2M                                    |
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
| Stack used                    | 4112 of 322676 bytes |
| Search cold latency           | 1029 us              |
| Search warm latency           | 585 us per query     |
| Turn cold latency             | 2023 us              |
| Turn warm latency             | 2929 us per line     |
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
| Flash image               | at most 9 MiB                       | 8,235,536 bytes, 87%         |
| Peak heap                 | at most 90% of the 73,744-byte heap | 3,848 bytes, 5%              |
| Stack high-water          | at most 75% of the main stack       | 4,112 of 322,676 bytes, 1.3% |
| Warm search latency       | at most 50 ms per query             | 0.59 ms                      |
| Warm turn latency         | at most 100 ms per line             | 2.93 ms                      |
| Cold latency              | at most 500 ms                      | 1.0 ms search, 2.0 ms turn   |
| Warmed search allocations | 0                                   | 0                            |
| Board quality             | same pass count as the host         | 12 of 12 and 12 of 12, equal |

## Reproduce the baseline

From the repository root, with the espup toolchain and the standard Rust
toolchain 1.100 installed:

```sh
just download_bench_models
just baseline_host
just baseline_sizes_s3
just baseline_s3 potion-base-2M
just baseline_s3 pubmedbert-base-embeddings-2M
just baseline_s3 potion-base-4M
```

`just download_bench_models` fetches the pinned models and checks their
checksums. `just baseline_host` runs every benchmark for every model and prints
the host report after the `Machine:` and `Compiler:` lines. `just
baseline_report` prints the report again from the last benchmark run. `just
baseline_sizes_s3` prints the release flash image size of every model.
`just baseline_s3 <model>` prints the compiler and `espflash` versions, builds
the `baseline` firmware for that model, prints the flash image size, flashes the
board, and opens the monitor, where the firmware prints its report. An optional
second argument passes Cargo options to both the size build and the run, for
example `just baseline_s3 potion-base-2M '--offline'`. Pass runner options after
`--` in the same argument. The model name selects the firmware's model.

`just test_baseline_s3` checks the board recipe on a computer. It compares the
sized image with the one handed to the runner under a custom build profile and
checks that conflicting model features fail before flashing.

Each benchmark run publishes host results and ESP32-S3 firmware image sizes
in the GitHub Actions job summaries.
