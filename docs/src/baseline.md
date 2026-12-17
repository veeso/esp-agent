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
| Features  | `esp-agent/int8`, `esp-agent/turns`, `example-common/measure`      |
| Models    | the five models of [Models](#models)                               |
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
| `usem-500k-en`                  | `veeso/usem-500k-en`                  | `5f7084f9c9dbd1a129d7f086108503982c73e395` | `79e843496690c9266f675bdf59809e07b0615fb1fed72c4170a781f52c498312` | `8bfe89452fb3571bb8735c1ea2e211e947aa1908c6d28b348d881998a0da40f6` |
| `usem-1m-en`                    | `veeso/usem-1m-en`                    | `ede5906bed07b15e93e86f1744109de7b9b4cb7c` | `dc4dfcabc402d0170af9f3bee66481e0c39543f922626e96be6f90d57b4bb767` | `6c89a74edc7fa1777ca0f839a9531c6442e1c3a5ebe8080b27b9d49d21f31416` |
| `potion-base-2M`                | `minishlab/potion-base-2M`            | `389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da` | `f95ffde02ad06f63ae38eb9d400038cd5ccaf8411ec3cb650c6025113f96cbb8` | `e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50` |
| `pubmedbert-base-embeddings-2M` | `NeuML/pubmedbert-base-embeddings-2M` | `175c20e200ec8780103bb998e1018df0b704a64b` | `0f5f1fd6dbb25e22edc1bd1cf8ffa5089690a33cb29ab49896eed80ef687d110` | `9355eae89d401cee6b1f7c9acaf4791191e3b22c918e5f616b6baea13b66e748` |
| `potion-base-4M`                | `minishlab/potion-base-4M`            | `9b3cff412d30be9ae8603fe10224c224f3401869` | `8a7140edd17ffab30ddcff1135eda127df57abfae856203dbd7b3d061295c31a` | `e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50` |

`usem-500k-en` is the reference model for the budgets below. The other models
are measured against the same workloads and reported without a pass or fail
verdict. A failing case is a result. The workloads are in English, so the
benchmark covers the English models. The other µSEM editions publish their own
board results on the [µSEM family](usem/index.md) page.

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
`usem-500k-en`.

| Measure                   | Budget                                   |
| ------------------------- | ---------------------------------------- |
| Flash image               | at most 1 MiB                            |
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

Machine: Darwin 27.2.0 arm64\
Compiler: rustc 1.100.1 (20ddd0171 2026-11-25)

### Host summary

| Model                         | Revision                                 | Dimensions | Vocabulary size | Search passed | Turns passed |
| ----------------------------- | ---------------------------------------- | ---------: | --------------: | ------------: | -----------: |
| usem-500k-en                  | 5f7084f9c9dbd1a129d7f086108503982c73e395 |         64 |            8000 |      10 of 12 |     12 of 12 |
| usem-1m-en                    | ede5906bed07b15e93e86f1744109de7b9b4cb7c |         64 |           16000 |      11 of 12 |     12 of 12 |
| potion-base-2M                | 389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da |         64 |           29528 |      10 of 12 |     12 of 12 |
| pubmedbert-base-embeddings-2M | 175c20e200ec8780103bb998e1018df0b704a64b |         64 |           30522 |       7 of 12 |     12 of 12 |
| potion-base-4M                | 9b3cff412d30be9ae8603fe10224c224f3401869 |        128 |           29528 |      12 of 12 |     12 of 12 |

### usem-500k-en

#### Configuration

| Setting                   | Value                                                            |
| ------------------------- | ---------------------------------------------------------------- |
| Target                    | aarch64-macos                                                    |
| Profile                   | release                                                          |
| Model                     | usem-500k-en                                                     |
| Hugging Face              | veeso/usem-500k-en                                               |
| Model revision            | 5f7084f9c9dbd1a129d7f086108503982c73e395                         |
| Model encoding            | int8-row                                                         |
| model.safetensors SHA-256 | 79e843496690c9266f675bdf59809e07b0615fb1fed72c4170a781f52c498312 |
| tokenizer.json SHA-256    | 8bfe89452fb3571bb8735c1ea2e211e947aa1908c6d28b348d881998a0da40f6 |
| max_length                | 512                                                              |
| normalize                 | true                                                             |
| Dimensions                | 64                                                               |
| Vocabulary size           | 8000                                                             |
| Corpus size               | 8                                                                |
| Hits per search           | 3                                                                |

#### Quality

| Kind        | Passed | Total |
| ----------- | -----: | ----: |
| ranking     |      6 |     7 |
| command     |      6 |     6 |
| ambiguous   |      5 |     5 |
| unsupported |      5 |     6 |
| all         |     22 |    24 |

| Case                | Kind        | Result | Detail                                               |
| ------------------- | ----------- | ------ | ---------------------------------------------------- |
| motor-overheat      | ranking     | fail   | 6 (0.597), 0 (0.476), 5 (0.470)                      |
| bearing-replace     | ranking     | pass   | 1 (0.431), 0 (0.390), 6 (0.317)                      |
| night-heating       | ranking     | pass   | 2 (0.504), 0 (0.161), 5 (0.128)                      |
| wire-display        | ranking     | pass   | 3 (0.371), 0 (0.284), 4 (0.244)                      |
| wifi-password       | ranking     | pass   | 4 (0.853), 3 (0.168), 7 (0.122)                      |
| arm-after-stop      | ranking     | pass   | 5 (0.744), 6 (0.623), 0 (0.216)                      |
| watchdog-meaning    | ranking     | pass   | 6 (0.741), 5 (0.332), 1 (0.202)                      |
| empty               | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| unknown-runes       | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| off-topic           | unsupported | fail   | 7 (0.337), 0 (0.124), 2 (0.093)                      |
| pump-bearing        | ambiguous   | pass   | 1 (0.691), 0 (0.570), 5 (0.285)                      |
| crash-diagnosis     | ambiguous   | pass   | 7 (0.534), 6 (0.450), 5 (0.361)                      |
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

| Path                                                 | First use | Warmed |
| ---------------------------------------------------- | --------: | -----: |
| Embedder::embed_with (SENTENCE)                      |         8 |      0 |
| Corpus::search_into, reused buffers (8 texts, top 3) |         9 |      0 |
| Home::respond ("turn on the desk lamp")              |        10 |      9 |

#### Timing

| Benchmark                         |      Mean |           95% interval |
| --------------------------------- | --------: | ---------------------: |
| chunker/recursive                 |   5.55 ms |     5.48 ms to 5.65 ms |
| chunker/semantic                  |   6.43 ms |     6.37 ms to 6.53 ms |
| embed/embed/paragraph             | 143.11 µs | 141.85 µs to 144.82 µs |
| embed/embed/sentence              |   4.77 µs |     4.73 µs to 4.84 µs |
| embed/embed_into/sentence         |   4.75 µs |     4.71 µs to 4.80 µs |
| embed/pool/512_ids                |   9.24 µs |     9.19 µs to 9.31 µs |
| search/agent_search/1024          |  81.94 µs |   81.02 µs to 83.17 µs |
| search/agent_search/4096          | 311.69 µs | 307.29 µs to 316.69 µs |
| search/agent_search/8             |   5.41 µs |     5.37 µs to 5.47 µs |
| search/agent_search_reused/1024   |  79.87 µs |   79.21 µs to 80.82 µs |
| search/agent_search_reused/4096   | 324.07 µs | 319.23 µs to 328.96 µs |
| search/agent_search_reused/8      |   5.17 µs |     5.13 µs to 5.24 µs |
| search/cosine_similarity/dim64    |  55.48 ns |   54.98 ns to 56.34 ns |
| search/index_search/1024          |  74.45 µs |   73.50 µs to 75.88 µs |
| search/index_search/4096          | 318.21 µs | 313.88 µs to 322.56 µs |
| search/index_search/8             | 642.57 ns | 635.77 ns to 650.67 ns |
| search/insert/1024                |   4.83 ms |     4.79 ms to 4.90 ms |
| search/insert/8                   |  36.49 µs |   36.12 µs to 36.96 µs |
| tokenize/encode/paragraph         | 135.31 µs | 133.96 µs to 137.38 µs |
| tokenize/encode/sentence          |   4.39 µs |     4.34 µs to 4.46 µs |
| tokenize/encode/unknown_words     |   1.45 ms |     1.44 ms to 1.47 ms |
| tokenize/encode_with_unk/sentence |   4.50 µs |     4.44 µs to 4.57 µs |
| tokenize/normalize/accented       |   1.39 µs |     1.38 µs to 1.40 µs |
| tokenize/normalize/ascii          |   2.14 µs |     2.11 µs to 2.18 µs |
| tokenize/normalize/cjk            |   1.48 µs |     1.47 µs to 1.50 µs |

### usem-1m-en

#### Configuration

| Setting                   | Value                                                            |
| ------------------------- | ---------------------------------------------------------------- |
| Target                    | aarch64-macos                                                    |
| Profile                   | release                                                          |
| Model                     | usem-1m-en                                                       |
| Hugging Face              | veeso/usem-1m-en                                                 |
| Model revision            | ede5906bed07b15e93e86f1744109de7b9b4cb7c                         |
| Model encoding            | int8-row                                                         |
| model.safetensors SHA-256 | dc4dfcabc402d0170af9f3bee66481e0c39543f922626e96be6f90d57b4bb767 |
| tokenizer.json SHA-256    | 6c89a74edc7fa1777ca0f839a9531c6442e1c3a5ebe8080b27b9d49d21f31416 |
| max_length                | 512                                                              |
| normalize                 | true                                                             |
| Dimensions                | 64                                                               |
| Vocabulary size           | 16000                                                            |
| Corpus size               | 8                                                                |
| Hits per search           | 3                                                                |

#### Quality

| Kind        | Passed | Total |
| ----------- | -----: | ----: |
| ranking     |      6 |     7 |
| command     |      6 |     6 |
| ambiguous   |      5 |     5 |
| unsupported |      6 |     6 |
| all         |     23 |    24 |

| Case                | Kind        | Result | Detail                                               |
| ------------------- | ----------- | ------ | ---------------------------------------------------- |
| motor-overheat      | ranking     | fail   | 6 (0.597), 0 (0.476), 5 (0.470)                      |
| bearing-replace     | ranking     | pass   | 1 (0.431), 0 (0.390), 6 (0.317)                      |
| night-heating       | ranking     | pass   | 2 (0.504), 0 (0.161), 5 (0.128)                      |
| wire-display        | ranking     | pass   | 3 (0.371), 0 (0.284), 4 (0.244)                      |
| wifi-password       | ranking     | pass   | 4 (0.853), 3 (0.168), 7 (0.122)                      |
| arm-after-stop      | ranking     | pass   | 5 (0.744), 6 (0.623), 0 (0.216)                      |
| watchdog-meaning    | ranking     | pass   | 6 (0.741), 5 (0.332), 1 (0.202)                      |
| empty               | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| unknown-runes       | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| off-topic           | unsupported | pass   | 7 (0.108), 5 (0.018), 2 (-0.001)                     |
| pump-bearing        | ambiguous   | pass   | 1 (0.691), 0 (0.570), 5 (0.285)                      |
| crash-diagnosis     | ambiguous   | pass   | 7 (0.534), 6 (0.450), 5 (0.361)                      |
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

| Path                                                 | First use | Warmed |
| ---------------------------------------------------- | --------: | -----: |
| Embedder::embed_with (SENTENCE)                      |         8 |      0 |
| Corpus::search_into, reused buffers (8 texts, top 3) |         9 |      0 |
| Home::respond ("turn on the desk lamp")              |        10 |      9 |

#### Timing

| Benchmark                         |      Mean |           95% interval |
| --------------------------------- | --------: | ---------------------: |
| chunker/recursive                 |   5.59 ms |     5.54 ms to 5.66 ms |
| chunker/semantic                  |   6.63 ms |     6.57 ms to 6.71 ms |
| embed/embed/paragraph             | 146.54 µs | 145.31 µs to 148.30 µs |
| embed/embed/sentence              |   4.93 µs |     4.88 µs to 4.99 µs |
| embed/embed_into/sentence         |   4.91 µs |     4.87 µs to 4.98 µs |
| embed/pool/512_ids                |   9.27 µs |     9.21 µs to 9.35 µs |
| search/agent_search/1024          |  81.21 µs |   80.43 µs to 82.15 µs |
| search/agent_search/4096          | 317.69 µs | 313.87 µs to 321.94 µs |
| search/agent_search/8             |   5.60 µs |     5.55 µs to 5.68 µs |
| search/agent_search_reused/1024   |  82.07 µs |   81.16 µs to 83.15 µs |
| search/agent_search_reused/4096   | 305.96 µs | 302.61 µs to 310.13 µs |
| search/agent_search_reused/8      |   5.36 µs |     5.32 µs to 5.42 µs |
| search/cosine_similarity/dim64    |  61.25 ns |   60.70 ns to 61.86 ns |
| search/index_search/1024          |  73.33 µs |   72.76 µs to 74.07 µs |
| search/index_search/4096          | 303.76 µs | 299.83 µs to 308.32 µs |
| search/index_search/8             | 651.74 ns | 643.87 ns to 661.84 ns |
| search/insert/1024                |   5.12 ms |     5.08 ms to 5.16 ms |
| search/insert/8                   |  39.01 µs |   38.62 µs to 39.44 µs |
| tokenize/encode/paragraph         | 137.34 µs | 136.31 µs to 138.91 µs |
| tokenize/encode/sentence          |   4.50 µs |     4.47 µs to 4.55 µs |
| tokenize/encode/unknown_words     |   1.44 ms |     1.43 ms to 1.46 ms |
| tokenize/encode_with_unk/sentence |   4.55 µs |     4.51 µs to 4.61 µs |
| tokenize/normalize/accented       |   1.37 µs |     1.36 µs to 1.39 µs |
| tokenize/normalize/ascii          |   2.15 µs |     2.12 µs to 2.18 µs |
| tokenize/normalize/cjk            |   1.47 µs |     1.46 µs to 1.49 µs |

### potion-base-2M

#### Configuration

| Setting                   | Value                                                            |
| ------------------------- | ---------------------------------------------------------------- |
| Target                    | aarch64-macos                                                    |
| Profile                   | release                                                          |
| Model                     | potion-base-2M                                                   |
| Hugging Face              | minishlab/potion-base-2M                                         |
| Model revision            | 389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da                         |
| Model encoding            | f32                                                              |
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
| ranking     |      5 |     7 |
| command     |      6 |     6 |
| ambiguous   |      5 |     5 |
| unsupported |      6 |     6 |
| all         |     22 |    24 |

| Case                | Kind        | Result | Detail                                               |
| ------------------- | ----------- | ------ | ---------------------------------------------------- |
| motor-overheat      | ranking     | fail   | 6 (0.571), 0 (0.473), 5 (0.470)                      |
| bearing-replace     | ranking     | pass   | 1 (0.429), 0 (0.388), 6 (0.308)                      |
| night-heating       | ranking     | pass   | 2 (0.499), 0 (0.156), 5 (0.128)                      |
| wire-display        | ranking     | fail   | 0 (0.280), 3 (0.264), 4 (0.213)                      |
| wifi-password       | ranking     | pass   | 4 (0.810), 3 (0.172), 7 (0.131)                      |
| arm-after-stop      | ranking     | pass   | 5 (0.743), 6 (0.581), 0 (0.215)                      |
| watchdog-meaning    | ranking     | pass   | 6 (0.801), 5 (0.316), 1 (0.198)                      |
| empty               | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| unknown-runes       | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| off-topic           | unsupported | pass   | 2 (0.095), 3 (-0.009), 7 (-0.018)                    |
| pump-bearing        | ambiguous   | pass   | 1 (0.690), 0 (0.568), 5 (0.283)                      |
| crash-diagnosis     | ambiguous   | pass   | 7 (0.509), 6 (0.461), 5 (0.363)                      |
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

| Path                                                 | First use | Warmed |
| ---------------------------------------------------- | --------: | -----: |
| Embedder::embed_with (SENTENCE)                      |         8 |      0 |
| Corpus::search_into, reused buffers (8 texts, top 3) |         9 |      0 |
| Home::respond ("turn on the desk lamp")              |        10 |      9 |

#### Timing

| Benchmark                         |      Mean |           95% interval |
| --------------------------------- | --------: | ---------------------: |
| chunker/recursive                 |   5.81 ms |     5.76 ms to 5.88 ms |
| chunker/semantic                  |   6.87 ms |     6.81 ms to 6.97 ms |
| embed/embed/paragraph             | 148.72 µs | 147.59 µs to 150.27 µs |
| embed/embed/sentence              |   4.95 µs |     4.91 µs to 5.02 µs |
| embed/embed_into/sentence         |   4.91 µs |     4.87 µs to 4.97 µs |
| embed/pool/512_ids                |   8.37 µs |     8.31 µs to 8.45 µs |
| search/agent_search/1024          |  82.37 µs |   81.33 µs to 83.69 µs |
| search/agent_search/4096          | 310.78 µs | 306.84 µs to 316.31 µs |
| search/agent_search/8             |   5.61 µs |     5.57 µs to 5.67 µs |
| search/agent_search_reused/1024   |  82.17 µs |   81.29 µs to 83.28 µs |
| search/agent_search_reused/4096   | 305.10 µs | 302.27 µs to 308.84 µs |
| search/agent_search_reused/8      |   5.35 µs |     5.31 µs to 5.40 µs |
| search/agent_search_with/1024     |  84.05 µs |   83.59 µs to 84.62 µs |
| search/agent_search_with/4096     | 322.58 µs | 320.52 µs to 325.51 µs |
| search/agent_search_with/8        |   5.60 µs |     5.56 µs to 5.66 µs |
| search/cosine_similarity/dim64    |  55.51 ns |   55.03 ns to 56.33 ns |
| search/index_search/1024          |  73.41 µs |   72.81 µs to 74.33 µs |
| search/index_search/4096          | 293.57 µs | 291.44 µs to 296.18 µs |
| search/index_search/8             | 651.20 ns | 644.52 ns to 659.57 ns |
| search/insert/1024                |   5.11 ms |     5.06 ms to 5.19 ms |
| search/insert/8                   |  38.40 µs |   38.12 µs to 38.87 µs |
| tokenize/encode/paragraph         | 140.11 µs | 138.98 µs to 141.91 µs |
| tokenize/encode/sentence          |   4.57 µs |     4.53 µs to 4.63 µs |
| tokenize/encode/unknown_words     |   1.58 ms |     1.57 ms to 1.60 ms |
| tokenize/encode_with_unk/sentence |   4.54 µs |     4.50 µs to 4.58 µs |
| tokenize/normalize/accented       |   1.37 µs |     1.36 µs to 1.39 µs |
| tokenize/normalize/ascii          |   2.09 µs |     2.07 µs to 2.12 µs |
| tokenize/normalize/cjk            |   1.47 µs |     1.46 µs to 1.49 µs |

### pubmedbert-base-embeddings-2M

#### Configuration

| Setting                   | Value                                                            |
| ------------------------- | ---------------------------------------------------------------- |
| Target                    | aarch64-macos                                                    |
| Profile                   | release                                                          |
| Model                     | pubmedbert-base-embeddings-2M                                    |
| Hugging Face              | NeuML/pubmedbert-base-embeddings-2M                              |
| Model revision            | 175c20e200ec8780103bb998e1018df0b704a64b                         |
| Model encoding            | f32                                                              |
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
| ranking     |      4 |     7 |
| command     |      6 |     6 |
| ambiguous   |      4 |     5 |
| unsupported |      5 |     6 |
| all         |     19 |    24 |

| Case                | Kind        | Result | Detail                                               |
| ------------------- | ----------- | ------ | ---------------------------------------------------- |
| motor-overheat      | ranking     | fail   | 2 (0.443), 7 (0.301), 5 (0.243)                      |
| bearing-replace     | ranking     | fail   | 7 (0.289), 5 (0.170), 2 (0.087)                      |
| night-heating       | ranking     | pass   | 2 (0.425), 5 (0.325), 6 (0.277)                      |
| wire-display        | ranking     | fail   | 7 (0.281), 1 (0.109), 5 (0.099)                      |
| wifi-password       | ranking     | pass   | 4 (0.811), 0 (0.049), 5 (0.048)                      |
| arm-after-stop      | ranking     | pass   | 5 (0.614), 7 (0.423), 6 (0.342)                      |
| watchdog-meaning    | ranking     | pass   | 6 (0.687), 5 (0.199), 1 (0.152)                      |
| empty               | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| unknown-runes       | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| off-topic           | unsupported | fail   | 7 (0.391), 4 (0.233), 0 (0.165)                      |
| pump-bearing        | ambiguous   | pass   | 1 (0.511), 0 (0.459), 7 (0.195)                      |
| crash-diagnosis     | ambiguous   | fail   | 7 (0.636), 1 (0.323), 5 (0.254)                      |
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

| Path                                                 | First use | Warmed |
| ---------------------------------------------------- | --------: | -----: |
| Embedder::embed_with (SENTENCE)                      |         8 |      0 |
| Corpus::search_into, reused buffers (8 texts, top 3) |         9 |      0 |
| Home::respond ("turn on the desk lamp")              |        10 |      9 |

#### Timing

| Benchmark                         |      Mean |           95% interval |
| --------------------------------- | --------: | ---------------------: |
| chunker/recursive                 |   5.85 ms |     5.78 ms to 5.94 ms |
| chunker/semantic                  |   6.47 ms |     6.41 ms to 6.57 ms |
| embed/embed/paragraph             | 142.68 µs | 141.17 µs to 144.68 µs |
| embed/embed/sentence              |   4.86 µs |     4.82 µs to 4.93 µs |
| embed/embed_into/sentence         |   4.85 µs |     4.81 µs to 4.91 µs |
| embed/pool/512_ids                |   8.38 µs |     8.31 µs to 8.46 µs |
| search/agent_search/1024          |  81.38 µs |   80.55 µs to 82.46 µs |
| search/agent_search/4096          | 324.65 µs | 321.62 µs to 328.09 µs |
| search/agent_search/8             |   5.49 µs |     5.45 µs to 5.56 µs |
| search/agent_search_reused/1024   |  82.30 µs |   81.35 µs to 83.40 µs |
| search/agent_search_reused/4096   | 307.71 µs | 305.13 µs to 311.21 µs |
| search/agent_search_reused/8      |   5.27 µs |     5.23 µs to 5.33 µs |
| search/agent_search_with/1024     |  83.96 µs |   83.43 µs to 84.66 µs |
| search/agent_search_with/4096     | 319.01 µs | 316.75 µs to 321.31 µs |
| search/agent_search_with/8        |   5.48 µs |     5.45 µs to 5.54 µs |
| search/cosine_similarity/dim64    |  55.52 ns |   55.06 ns to 56.30 ns |
| search/index_search/1024          |  75.26 µs |   74.20 µs to 76.52 µs |
| search/index_search/4096          | 298.57 µs | 295.40 µs to 302.61 µs |
| search/index_search/8             | 663.36 ns | 656.46 ns to 672.09 ns |
| search/insert/1024                |   5.15 ms |     5.10 ms to 5.23 ms |
| search/insert/8                   |  38.95 µs |   38.69 µs to 39.38 µs |
| tokenize/encode/paragraph         | 134.31 µs | 133.26 µs to 136.07 µs |
| tokenize/encode/sentence          |   4.60 µs |     4.55 µs to 4.66 µs |
| tokenize/encode/unknown_words     |   1.51 ms |     1.50 ms to 1.53 ms |
| tokenize/encode_with_unk/sentence |   4.51 µs |     4.47 µs to 4.56 µs |
| tokenize/normalize/accented       |   1.37 µs |     1.36 µs to 1.39 µs |
| tokenize/normalize/ascii          |   2.06 µs |     2.04 µs to 2.09 µs |
| tokenize/normalize/cjk            |   1.48 µs |     1.47 µs to 1.49 µs |

### potion-base-4M

#### Configuration

| Setting                   | Value                                                            |
| ------------------------- | ---------------------------------------------------------------- |
| Target                    | aarch64-macos                                                    |
| Profile                   | release                                                          |
| Model                     | potion-base-4M                                                   |
| Hugging Face              | minishlab/potion-base-4M                                         |
| Model revision            | 9b3cff412d30be9ae8603fe10224c224f3401869                         |
| Model encoding            | f32                                                              |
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
| motor-overheat      | ranking     | pass   | 0 (0.479), 6 (0.454), 5 (0.396)                      |
| bearing-replace     | ranking     | pass   | 1 (0.449), 0 (0.296), 6 (0.151)                      |
| night-heating       | ranking     | pass   | 2 (0.525), 0 (0.206), 5 (0.197)                      |
| wire-display        | ranking     | pass   | 3 (0.266), 4 (0.217), 6 (0.199)                      |
| wifi-password       | ranking     | pass   | 4 (0.806), 3 (0.218), 7 (0.132)                      |
| arm-after-stop      | ranking     | pass   | 5 (0.710), 6 (0.459), 0 (0.242)                      |
| watchdog-meaning    | ranking     | pass   | 6 (0.791), 5 (0.287), 3 (0.141)                      |
| empty               | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| unknown-runes       | unsupported | pass   | 0 (0.000), 1 (0.000), 2 (0.000)                      |
| off-topic           | unsupported | pass   | 2 (0.169), 6 (0.029), 7 (0.011)                      |
| pump-bearing        | ambiguous   | pass   | 1 (0.669), 0 (0.505), 5 (0.215)                      |
| crash-diagnosis     | ambiguous   | pass   | 7 (0.481), 6 (0.387), 5 (0.336)                      |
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

| Path                                                 | First use | Warmed |
| ---------------------------------------------------- | --------: | -----: |
| Embedder::embed_with (SENTENCE)                      |         8 |      0 |
| Corpus::search_into, reused buffers (8 texts, top 3) |         9 |      0 |
| Home::respond ("turn on the desk lamp")              |        10 |      9 |

#### Timing

| Benchmark                         |      Mean |           95% interval |
| --------------------------------- | --------: | ---------------------: |
| chunker/recursive                 |   5.84 ms |     5.78 ms to 5.93 ms |
| chunker/semantic                  |   6.96 ms |     6.89 ms to 7.06 ms |
| embed/embed/paragraph             | 158.97 µs | 157.55 µs to 160.86 µs |
| embed/embed/sentence              |   5.45 µs |     5.40 µs to 5.51 µs |
| embed/embed_into/sentence         |   5.37 µs |     5.32 µs to 5.43 µs |
| embed/pool/512_ids                |  17.83 µs |   17.69 µs to 18.02 µs |
| search/agent_search/1024          | 156.04 µs | 154.21 µs to 158.44 µs |
| search/agent_search/4096          | 643.15 µs | 636.09 µs to 650.52 µs |
| search/agent_search/8             |   6.64 µs |     6.59 µs to 6.72 µs |
| search/agent_search_reused/1024   | 159.68 µs | 157.83 µs to 162.00 µs |
| search/agent_search_reused/4096   | 622.09 µs | 614.14 µs to 631.12 µs |
| search/agent_search_reused/8      |   6.41 µs |     6.35 µs to 6.50 µs |
| search/agent_search_with/1024     | 161.15 µs | 160.30 µs to 162.53 µs |
| search/agent_search_with/4096     | 626.47 µs | 622.32 µs to 632.52 µs |
| search/agent_search_with/8        |   6.64 µs |     6.60 µs to 6.70 µs |
| search/cosine_similarity/dim128   | 145.73 ns | 144.51 ns to 147.45 ns |
| search/index_search/1024          | 152.66 µs | 150.87 µs to 154.72 µs |
| search/index_search/4096          | 636.40 µs | 628.14 µs to 645.90 µs |
| search/index_search/8             |   1.30 µs |     1.28 µs to 1.32 µs |
| search/insert/1024                |   5.72 ms |     5.66 ms to 5.79 ms |
| search/insert/8                   |  42.96 µs |   42.62 µs to 43.49 µs |
| tokenize/encode/paragraph         | 142.65 µs | 141.55 µs to 144.41 µs |
| tokenize/encode/sentence          |   4.59 µs |     4.56 µs to 4.64 µs |
| tokenize/encode/unknown_words     |   1.62 ms |     1.61 ms to 1.64 ms |
| tokenize/encode_with_unk/sentence |   4.71 µs |     4.66 µs to 4.76 µs |
| tokenize/normalize/accented       |   1.39 µs |     1.38 µs to 1.41 µs |
| tokenize/normalize/ascii          |   2.12 µs |     2.10 µs to 2.14 µs |
| tokenize/normalize/cjk            |   1.49 µs |     1.47 µs to 1.50 µs |

## Hybrid search

Hybrid search combines the BM25 lexical index with semantic ranking. The
lexical index is optional and `Semantic` stays the default strategy. The quality,
RAM and latency results below come from an Apple M4 Max running macOS
(arm64) with Rust 1.100. Measure latency on your chip for firmware budgets.

### Quality

Each strategy runs the twelve baseline search cases and four exact-term cases
from `crates/esp-agent-bench/src/exact_terms.rs`. The exact-term corpus holds
three error codes with conflicting causes, two pins that differ by one digit, and
a vibration limit in mm/s. Its cases query by code, by pin, and by a paraphrase
("The engine is getting too hot").

For `NoMatch`, lexical search passes only when it returns no hits. Both hybrid
strategies pass when there are no hits or the leading hit's cosine similarity
is below 0.20. A missing semantic component counts as zero. The threshold
applies to cosine similarity because even the highest possible reciprocal
rank score with `k = 60` is only 2/61.

| Model                           | Strategy            | Baseline passed | Exact terms passed |
| ------------------------------- | ------------------- | --------------: | -----------------: |
| `usem-500k-en`                  | semantic            |        10 of 12 |             3 of 4 |
| `usem-500k-en`                  | lexical             |         9 of 12 |             3 of 4 |
| `usem-500k-en`                  | hybrid-weighted-0.7 |        11 of 12 |             4 of 4 |
| `usem-500k-en`                  | hybrid-rrf-60       |         8 of 12 |             3 of 4 |
| `usem-1m-en`                    | semantic            |        11 of 12 |             3 of 4 |
| `usem-1m-en`                    | lexical             |         9 of 12 |             3 of 4 |
| `usem-1m-en`                    | hybrid-weighted-0.7 |        12 of 12 |             4 of 4 |
| `usem-1m-en`                    | hybrid-rrf-60       |         9 of 12 |             3 of 4 |
| `potion-base-2M`                | semantic            |        10 of 12 |             3 of 4 |
| `potion-base-2M`                | lexical             |         9 of 12 |             3 of 4 |
| `potion-base-2M`                | hybrid-weighted-0.7 |        11 of 12 |             4 of 4 |
| `potion-base-2M`                | hybrid-rrf-60       |         9 of 12 |             3 of 4 |
| `pubmedbert-base-embeddings-2M` | semantic            |         7 of 12 |             0 of 4 |
| `pubmedbert-base-embeddings-2M` | lexical             |         9 of 12 |             3 of 4 |
| `pubmedbert-base-embeddings-2M` | hybrid-weighted-0.7 |         8 of 12 |             3 of 4 |
| `pubmedbert-base-embeddings-2M` | hybrid-rrf-60       |         7 of 12 |             2 of 4 |
| `potion-base-4M`                | semantic            |        12 of 12 |             3 of 4 |
| `potion-base-4M`                | lexical             |         9 of 12 |             3 of 4 |
| `potion-base-4M`                | hybrid-weighted-0.7 |        12 of 12 |             4 of 4 |
| `potion-base-4M`                | hybrid-rrf-60       |         9 of 12 |             2 of 4 |

Weighted fusion with a semantic weight of 0.7 passes every exact-term case with
four of the five models. Reciprocal rank fusion with `k = 60` passes fewer cases
than semantic search on the baseline, because the ranks of a small corpus
carry little information. Lexical search alone misses the paraphrase, as expected.
The pubmedbert model, which ranks the exact-term cases worst on its own,
gains from 0 to 3 of 4 with weighted fusion.

### Flash

See the [shared ranking flash measurements](#esp32-s3-flash) for the ESP32-S3
`semantic-search` image sizes and the command to reproduce them.

### RAM

The lexical index lives on the heap next to the vectors and grows with the store.
`LexicalIndex::heap_size` reports it, here for `usem-500k-en` (64 dimensions):

| Texts | Terms | Lexical index (bytes) | Vectors (bytes) | Lexical scratch (bytes) |
| ----: | ----: | --------------------: | --------------: | ----------------------: |
|     8 |    73 |                  7897 |            2048 |                     490 |
|  1024 |  1092 |                220282 |          262144 |                    6025 |
|  4096 |  4164 |                883834 |         1048576 |                   18697 |

The corpus builder reuses most words. Manuals with more distinct terms cost
more per text. The last column estimates [lexical scratch](search.md#size-the-lexical-index)
for the default 32 candidates and top 3 hits. It counts four bytes per entry,
one bit per term rounded up to whole bytes, and two pools of 28 bytes per slot
with at most one slot per entry in each pool. It excludes spare capacity,
allocator overhead, embedding scratch and the hit list.

### Latency

Each column shows the mean time per search with warm buffers, top 3 hits,
`usem-500k-en` and the default candidate limit. Weighted fusion uses a semantic
weight of 0.7 and reciprocal rank fusion (RRF) uses `k = 60`.

| Texts |  Semantic |  Lexical |  Weighted |       RRF |
| ----: | --------: | -------: | --------: | --------: |
|     8 |   5.28 µs |  1.02 µs |   6.55 µs |   6.43 µs |
|  1024 |  86.16 µs |  6.47 µs |  95.60 µs |  95.08 µs |
|  4096 | 321.26 µs | 19.55 µs | 339.94 µs | 344.19 µs |

Lexical search skips embedding. Weighted fusion took about 6% and reciprocal rank
fusion about 7% longer than semantic search at 4096 texts on this host. To reproduce
the results, run the benchmarks and read the means for `corpus_search_reused`,
`corpus_search_lexical`, `corpus_search_hybrid` and `corpus_search_rrf` in order.

```sh
just bench search
just baseline_report
```

## Evidence extraction

[Extracting evidence](evidence.md) turns the hits of a search into short, verbatim
spans. This section compares it with answering by the whole top passage. The workload
is the manual of a pump controller from `crates/esp-agent-bench/src/evidence.rs`: seven
paragraphs on the housing, installation, motor and water protection, maintenance,
firmware update, and warranty. The chunker splits it into one passage per paragraph,
and each question retrieves the top three. Two procedures differ only in their
thresholds and error codes, the maintenance step has a prerequisite, the firmware
update has a negation, and two questions have no answer in the manual. The expected
spans are written before the extraction runs: the span must hold a given text and
none of the texts of the neighboring procedures, every span must match its source
range, and the output must stay within one span and 256 bytes. A question without an
answer passes only when the extractor returns nothing.

The results come from the same Apple M4 Max running macOS (arm64) with Rust 1.100 as
the sections above.

### Quality

| Model                           | Search only | Sentences | Sentences with identifiers |
| ------------------------------- | ----------: | --------: | -------------------------: |
| `usem-500k-en`                  |      5 of 9 |    7 of 9 |                     7 of 9 |
| `usem-1m-en`                    |      5 of 9 |    7 of 9 |                     7 of 9 |
| `potion-base-2M`                |      5 of 9 |    7 of 9 |                     7 of 9 |
| `pubmedbert-base-embeddings-2M` |      3 of 9 |    5 of 9 |                     5 of 9 |
| `potion-base-4M`                |      5 of 9 |    6 of 9 |                     6 of 9 |

Search alone returns the whole top passage, so it never abstains and fails the two
unanswerable questions. It also fails the questions whose answer is one sentence of a
longer paragraph. Extraction returns the sentence, with the prerequisite or the negation
it depends on. For the motor shutdown question, it follows the error-code continuation to
the `60°C` restart condition. The fixture disallows that extra threshold even though the
span contains the correct `85°C` shutdown threshold.

With `usem-500k-en` no threshold passes all nine cases. "What does the controller cost?"
reaches 0.61 against the first sentence of the manual, which names the controller, and
"How long is the warranty?" reaches 0.47 against its answer. The default threshold of
0.64 abstains on both questions.

The identifier boost, with a weight of 0.3, passes the same cases as plain sentence
similarity with every model: the error codes `E42` and `E43` already rank correctly
without it. The default weight stays 0.0 until a workload shows a gain.

### Cost

The table shows results for `usem-500k-en`. Latency is the median of 20 runs over all nine
questions, including search and, when enabled, extraction. Peak heap is the largest
additional live heap across the nine questions for each mode. Each question is measured
independently, after the corpus and extractor are built.

| Mode                      | Cases passed | Bytes returned | Median latency (µs) | Peak heap (bytes) |
| ------------------------- | -----------: | -------------: | ------------------: | ----------------: |
| search-only               |       5 of 9 |           1480 |                  30 |               672 |
| sentences                 |       7 of 9 |            793 |                 344 |              1480 |
| sentences+identifiers-0.3 |       7 of 9 |            793 |                 342 |              1544 |

Extraction returns about 54% of the bytes of the whole passages and passes two more
cases. It takes over eleven times as long as search alone because it embeds every sentence
of the three hits. Plain extraction adds 808 bytes to the peak heap of search alone, and
identifier boosting adds another 64 bytes. Measure the latency on your chip. To reproduce
the table, run the report and read the `Evidence extraction` table for each model:

```sh
just baseline_report
```

## Shared ranking

One `Query` ranks stored texts, classifier labels and turn commands. This section
compares the rankings on a classifier fixture and a lamp fixture from
`crates/esp-agent-bench/src/shared_ranking.rs`. It comes from the same Apple M4 Max
running macOS (arm64) with Rust 1.100 as the hybrid section, and it has no board
measurements: the `baseline` firmware does not run it.

### Quality and memory

The classifier fixture holds three labels, two error codes and a manual that the
query filters out, and asks four queries that name a code. The lamp fixture asks eight
lines of a two-command lamp, including two with punctuation on the cue and two that
must be declined. Each answer counts as correct, wrong (a command the case did not
expect) or abstained (no command where one was expected). The filter reads the "on"
and "off" cues of the line. Word overlap ranks turns only.

For `usem-500k-en` (64 dimensions):

| Ranking      | Classifier top-1 | Lamp (correct / wrong / abstained) | Lamp with filter | Classifier postings (bytes) | Handler postings (bytes) | Classify peak (bytes) | Filtered turn peak (bytes) |
| ------------ | ---------------: | ---------------------------------: | ---------------: | --------------------------: | -----------------------: | --------------------: | -------------------------: |
| semantic     |           3 of 4 |                          2 / 6 / 0 |        8 / 0 / 0 |                           - |                        - |                   595 |                        742 |
| lexical      |           3 of 4 |                          3 / 1 / 4 |        8 / 0 / 0 |                         594 |                      319 |                   564 |                        881 |
| hybrid-0.7   |           4 of 4 |                          2 / 6 / 0 |        8 / 0 / 0 |                         594 |                      319 |                   820 |                        889 |
| rrf-60       |           3 of 4 |                          2 / 6 / 0 |        8 / 0 / 0 |                         594 |                      319 |                   820 |                        889 |
| word-overlap |                - |                          2 / 6 / 0 |        8 / 0 / 0 |                           - |                        - |                     - |                        742 |

Each call peak is the highest additional live heap over the corresponding fixture,
including scratch buffers and results. The classifier, handler, and conversation
were built before the measurements. The peak additional heap of `try_set_vocabulary`
is 507 bytes, measured with the replacement vocabulary already built.

`usem-1m-en` and `potion-base-2M` answer 4 of 4 classifier queries with semantic
and hybrid ranking and 3 of 4 with the other two. `potion-base-4M` answers like
`usem-500k-en`. `pubmedbert-base-embeddings-2M` answers 2 of 4 with semantic and
hybrid ranking and 3 of 4 with the other two. Run `just baseline_report` for every
model.

The filter removes every wrong action on the lamp fixture. With it, `usem-500k-en`,
`usem-1m-en`, `potion-base-2M` and `potion-base-4M` answer all eight lines correctly,
and `pubmedbert-base-embeddings-2M` answers four correctly and declines four.

### Latency

The mean time of one filtered call on `usem-500k-en`, using the first query of each
fixture. The benchmark reuses the classifier, handler, and conversation. Each call
allocates its own ranking scratch and candidate buffers. The ids are
`ranking/usem-500k-en/classify_<ranking>` and `ranking/usem-500k-en/turn_<ranking>`.

| Ranking      |  Classify |    Turn |
| ------------ | --------: | ------: |
| semantic     |   1.48 µs | 5.87 µs |
| lexical      | 242.81 ns | 5.43 µs |
| hybrid-0.7   |   1.56 µs | 6.16 µs |
| rrf-60       |   1.59 µs | 6.19 µs |
| word-overlap |         - | 6.03 µs |

```sh
just bench ranking
just baseline_report
```

### ESP32-S3 flash

On the ESP32-S3, the `hybrid` feature adds **13,344 bytes** to the `semantic-search`
image.

| Image                     |   Bytes |
| ------------------------- | ------: |
| `semantic-search`         | 859,136 |
| with the `hybrid` feature | 872,480 |
| difference                |  13,344 |

Reproduce it with `just size_hybrid_s3`.

## Board measurements

The `baseline` firmware runs the same cases once at boot and prints a Markdown
report. The measures mean:

- **Flash image**: the size of the image that `espflash save-image` writes.
- **Peak heap**: the highest number of heap bytes in use at once since boot,
  from the heap statistics of `esp-alloc`.
- **Index bytes**: the heap that building the corpus takes.
- **Scratch bytes**: the heap that the first pass of the search workload adds
  for its scratch buffers and hit list.
- **Stack used**: the high-water mark of the main stack. The firmware paints
  the free stack after board setup and scans for the first changed word.
- **Cold latency**: the first query or line after boot, with empty scratch
  buffers and after the corpus was built.
- **Warm latency**: the mean over 16 passes of the workload after two warm-up
  passes.
- **Allocations, first use**: heap allocations of the first pass.
- **Allocations, warmed**: heap allocations of the second pass, which reuses the
  buffers the first pass sized.
- **Energy**: unmeasured. This baseline does not use an instrument.

A turn case starts a fresh conversation, so its warmed allocations equal its
first-use allocations: the pass never reuses a conversation. Only the search
workload reuses its buffers between passes.

The µSEM research builds also time mean pooling over eight fixed token IDs.
Each build warms the rows and output buffer, then prints the elapsed microseconds
for each of three batches of 256 pools. Divide a batch time by 256 for the cost
of one eight-row pool. The timer includes row lookup, decoding, and averaging.
Tokenization, L2 normalization, and search are outside this measurement.

### Firmware image size

`just baseline_sizes_s3` builds the release `baseline` firmware once per model
with the pinned toolchain and prints the size of each flash image in bytes. The
default factory application partition on the 16 MiB board holds 16,384,000
bytes with espflash 4.7.0.

| Model                         |    Flash image |
| ----------------------------- | -------------: |
| usem-500k-en                  |   889824 bytes |
| usem-1m-en                    |  1610240 bytes |
| potion-base-2M                |  8238720 bytes |
| pubmedbert-base-embeddings-2M |  8557056 bytes |
| potion-base-4M                | 15831552 bytes |

### Results by model

The maintainer ran `just baseline_s3 <model>` on the reference board for each
model. The flash image sizes below are those of the images used for those runs. Only
`usem-500k-en` is checked against the budgets. The other rows are measurements
without a verdict.

| Model                         |      Flash image |   Peak heap |             Stack used | Search cold |        Search warm | Turn cold |         Turn warm | Search quality | Turn quality |
| ----------------------------- | ---------------: | ----------: | ---------------------: | ----------: | -----------------: | --------: | ----------------: | -------------: | -----------: |
| usem-500k-en                  |    889,776 bytes | 4,000 bytes | 4,176 of 322,636 bytes |    1,058 us |   520 us per query |  2,053 us | 3,044 us per line |       10 of 12 |     12 of 12 |
| usem-1m-en                    |  1,610,288 bytes | 4,000 bytes | 4,176 of 322,636 bytes |    1,135 us |   529 us per query |  2,049 us | 3,045 us per line |       11 of 12 |     12 of 12 |
| potion-base-2M                |  8,238,672 bytes | 4,000 bytes | 4,176 of 322,636 bytes |    1,576 us |   625 us per query |  2,025 us | 3,041 us per line |       10 of 12 |     12 of 12 |
| pubmedbert-base-embeddings-2M |  8,557,104 bytes | 4,000 bytes | 4,176 of 322,636 bytes |    1,518 us |   699 us per query |  2,026 us | 3,069 us per line |        7 of 12 |     12 of 12 |
| potion-base-4M                | 15,831,600 bytes | 6,608 bytes | 4,176 of 322,636 bytes |    2,199 us | 1,021 us per query |  2,043 us | 3,451 us per line |       12 of 12 |     12 of 12 |

Failing cases by model, the same ones the host report fails:

- `usem-500k-en`: `motor-overheat` (ranking) and `off-topic` (unsupported). The
  watchdog sentence outranks the motor stop for the overheating question, and
  the off-topic query scores 0.337, above the 0.20 minimum.
- `usem-1m-en`: `motor-overheat` (ranking). The watchdog sentence outranks the
  motor stop for the overheating question.
- `potion-base-2M`: `motor-overheat` and `wire-display` (ranking). The watchdog
  sentence outranks the motor stop for the overheating question, and the motor
  stop outranks the display wiring for the screen question.
- `pubmedbert-base-embeddings-2M`: `motor-overheat`, `bearing-replace`, and
  `wire-display` (ranking), `off-topic` (unsupported), and `crash-diagnosis`
  (ambiguous). The thermostat or the core dump sentence ranks first for the
  three ranking questions, the off-topic query scores above the 0.20 minimum,
  and the bearing replacement outranks the watchdog reset for the crash query.
- `potion-base-4M`: none.

`potion-base-4M` boots and runs from its 15,831,600-byte image, which leaves
552,400 bytes free in the factory application partition.

### Reference results

The maintainer ran `just baseline_s3 usem-500k-en` on the reference board. The
run printed the toolchain and the flash image below.

```text
rustc 1.100.0-nightly (860c29730 2026-11-16) (1.100.0.0)
LLVM version: 23.1.2
espflash 4.7.0
Flash image: 889776 bytes
```

The firmware prints the Debug name of the clock, `_240MHz`, which is
`CpuClock::max()`.

### Board configuration

| Setting        | Value                                                           |
| -------------- | --------------------------------------------------------------- |
| Chip           | ESP32-S3                                                        |
| CPU clock      | _240MHz                                                         |
| PSRAM          | not enabled                                                     |
| Profile        | release                                                         |
| Features       | ESP32-S3, esp-agent/turns, example-common/measure, usem-500k-en |
| Model          | usem-500k-en                                                    |
| Model revision | 5f7084f9c9dbd1a129d7f086108503982c73e395                        |
| Model encoding | int8-row                                                        |
| max_length     | 512                                                             |
| normalize      | true                                                            |

### Board measurements

| Measure                       | Value                |
| ----------------------------- | -------------------- |
| Heap size                     | 73744 bytes          |
| Peak heap                     | 4000 bytes           |
| Index bytes                   | 2692 bytes           |
| Scratch bytes                 | 420 bytes            |
| Stack used                    | 4176 of 322636 bytes |
| Search cold latency           | 1058 us              |
| Search warm latency           | 520 us per query     |
| Turn cold latency             | 2053 us              |
| Turn warm latency             | 3044 us per line     |
| Search allocations, first use | 8                    |
| Search allocations, warmed    | 0                    |
| Turn allocations, first use   | 1399                 |
| Turn allocations, warmed      | 1399                 |
| Search quality                | 10 of 12 passed      |
| Turn quality                  | 12 of 12 passed      |
| Energy                        | unmeasured           |

### Failing cases

- motor-overheat (ranking)
- off-topic (unsupported)

### Budget check

Every budget holds. The board passes the same number of cases as the host in
both workloads.

| Measure                   | Budget                              | Result                       |
| ------------------------- | ----------------------------------- | ---------------------------- |
| Flash image               | at most 1 MiB                       | 889,776 bytes, 85%           |
| Peak heap                 | at most 90% of the 73,744-byte heap | 4,000 bytes, 5%              |
| Stack high-water          | at most 75% of the main stack       | 4,176 of 322,636 bytes, 1.3% |
| Warm search latency       | at most 50 ms per query             | 0.52 ms                      |
| Warm turn latency         | at most 100 ms per line             | 3.04 ms                      |
| Cold latency              | at most 500 ms                      | 1.1 ms search, 2.1 ms turn   |
| Warmed search allocations | 0                                   | 0                            |
| Board quality             | same pass count as the host         | 10 of 12 and 12 of 12, equal |

## Reproduce the baseline

From the repository root, with the espup toolchain and the standard Rust
toolchain 1.100 installed:

```sh
just download_bench_models
just baseline_host
just baseline_sizes_s3
just baseline_s3 usem-500k-en
just baseline_s3 usem-1m-en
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
example `just baseline_s3 usem-500k-en '--offline'`. Pass runner options after
`--` in the same argument. The model name selects the firmware's model.

`just test_baseline_s3` checks the board recipe on a computer. It compares the
sized image with the one handed to the runner under a custom build profile and
checks that conflicting model features fail before flashing. It also checks
that a generic baseline run provisions the selected model. The test intercepts
the partition-model flash commands to verify the pinned model image, the model
partition offset, and the firmware's partition table and INT8 support.

Each benchmark run publishes host results and ESP32-S3 firmware image sizes
in the GitHub Actions job summaries.

### Dedicated µSEM language editions

Select an [edition](usem/index.md#released-models) by model size and language
code (`de`, `es`, `fr`, `it`, or `zh`).

```sh
just baseline_report_edition usem-500k-it
just baseline_s3 usem-500k-it
```

Both recipes verify the edition's pinned INT8 model image and translated
`baseline.json` before using them. The host command reports search and turn
quality. The board command also measures the firmware. Both reports include
the model revision and the search fixture URL. The translated corpus and
queries keep the English search expectations. The simulated lamp turns stay
in English. The standard benchmark runs continue to use English search cases.
