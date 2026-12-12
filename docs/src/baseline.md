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

Machine: Darwin 27.2.0 arm64\
Compiler: rustc 1.100.1 (20ddd0171 2026-11-25)

### Host summary

| Model                         | Revision                                 | Dimensions | Vocabulary size | Search passed | Turns passed |
| ----------------------------- | ---------------------------------------- | ---------: | --------------: | ------------: | -----------: |
| potion-base-2M                | 389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da |         64 |           29528 |      10 of 12 |     12 of 12 |
| pubmedbert-base-embeddings-2M | 175c20e200ec8780103bb998e1018df0b704a64b |         64 |           30522 |       7 of 12 |     12 of 12 |
| potion-base-4M                | 9b3cff412d30be9ae8603fe10224c224f3401869 |        128 |           29528 |      12 of 12 |     12 of 12 |

### potion-base-2M

#### Configuration

| Setting                   | Value                                                            |
| ------------------------- | ---------------------------------------------------------------- |
| Target                    | aarch64-macos                                                    |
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

| Path                                           | First use | Warmed |
| ---------------------------------------------- | --------: | -----: |
| Embedder::embed_with (SENTENCE)                |         8 |      0 |
| Agent::search, reused buffers (8 texts, top 3) |         9 |      0 |
| Home::respond ("turn on the desk lamp")        |        10 |      9 |

#### Timing

| Benchmark                         |      Mean |           95% interval |
| --------------------------------- | --------: | ---------------------: |
| chunker/recursive                 |   5.97 ms |     5.94 ms to 6.03 ms |
| chunker/semantic                  |   7.06 ms |     7.01 ms to 7.12 ms |
| embed/embed/paragraph             | 154.52 µs | 153.53 µs to 155.88 µs |
| embed/embed/sentence              |   5.11 µs |     5.08 µs to 5.15 µs |
| embed/embed_into/sentence         |   5.07 µs |     5.04 µs to 5.11 µs |
| embed/pool/512_ids                |   8.58 µs |     8.52 µs to 8.66 µs |
| search/agent_search/1024          |  84.79 µs |   83.96 µs to 85.73 µs |
| search/agent_search/4096          | 316.17 µs | 312.60 µs to 320.02 µs |
| search/agent_search/8             |   5.74 µs |     5.71 µs to 5.80 µs |
| search/agent_search_reused/1024   |  84.16 µs |   83.39 µs to 84.97 µs |
| search/agent_search_reused/4096   | 307.13 µs | 304.03 µs to 310.72 µs |
| search/agent_search_reused/8      |   5.55 µs |     5.52 µs to 5.59 µs |
| search/cosine_similarity/dim64    |  57.53 ns |   57.14 ns to 58.07 ns |
| search/index_search/1024          |  78.11 µs |   77.23 µs to 79.09 µs |
| search/index_search/4096          | 304.35 µs | 301.29 µs to 307.79 µs |
| search/index_search/8             | 659.09 ns | 651.58 ns to 667.22 ns |
| search/insert/1024                |   5.27 ms |     5.23 ms to 5.34 ms |
| search/insert/8                   |  40.05 µs |   39.80 µs to 40.37 µs |
| tokenize/encode/paragraph         | 146.03 µs | 145.19 µs to 147.08 µs |
| tokenize/encode/sentence          |   4.71 µs |     4.68 µs to 4.75 µs |
| tokenize/encode/unknown_words     |   1.62 ms |     1.61 ms to 1.63 ms |
| tokenize/encode_with_unk/sentence |   4.71 µs |     4.68 µs to 4.75 µs |
| tokenize/normalize/accented       |   1.41 µs |     1.41 µs to 1.43 µs |
| tokenize/normalize/ascii          |   2.12 µs |     2.11 µs to 2.14 µs |
| tokenize/normalize/cjk            |   1.51 µs |     1.50 µs to 1.53 µs |

### pubmedbert-base-embeddings-2M

#### Configuration

| Setting                   | Value                                                            |
| ------------------------- | ---------------------------------------------------------------- |
| Target                    | aarch64-macos                                                    |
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

| Path                                           | First use | Warmed |
| ---------------------------------------------- | --------: | -----: |
| Embedder::embed_with (SENTENCE)                |         8 |      0 |
| Agent::search, reused buffers (8 texts, top 3) |         9 |      0 |
| Home::respond ("turn on the desk lamp")        |        10 |      9 |

#### Timing

| Benchmark                         |      Mean |           95% interval |
| --------------------------------- | --------: | ---------------------: |
| chunker/recursive                 |   6.01 ms |     5.98 ms to 6.06 ms |
| chunker/semantic                  |   6.65 ms |     6.61 ms to 6.72 ms |
| embed/embed/paragraph             | 145.51 µs | 144.65 µs to 146.65 µs |
| embed/embed/sentence              |   5.01 µs |     4.97 µs to 5.05 µs |
| embed/embed_into/sentence         |   4.99 µs |     4.95 µs to 5.03 µs |
| embed/pool/512_ids                |   8.56 µs |     8.51 µs to 8.65 µs |
| search/agent_search/1024          |  84.31 µs |   83.48 µs to 85.30 µs |
| search/agent_search/4096          | 318.24 µs | 314.38 µs to 322.36 µs |
| search/agent_search/8             |   5.70 µs |     5.66 µs to 5.75 µs |
| search/agent_search_reused/1024   |  81.56 µs |   80.85 µs to 82.35 µs |
| search/agent_search_reused/4096   | 315.21 µs | 311.99 µs to 318.35 µs |
| search/agent_search_reused/8      |   5.48 µs |     5.44 µs to 5.53 µs |
| search/cosine_similarity/dim64    |  57.35 ns |   56.93 ns to 57.90 ns |
| search/index_search/1024          |  77.92 µs |   77.02 µs to 78.93 µs |
| search/index_search/4096          | 314.67 µs | 311.09 µs to 318.50 µs |
| search/index_search/8             | 674.19 ns | 668.96 ns to 679.76 ns |
| search/insert/1024                |   5.37 ms |     5.34 ms to 5.42 ms |
| search/insert/8                   |  40.54 µs |   40.28 µs to 40.84 µs |
| tokenize/encode/paragraph         | 136.83 µs | 136.00 µs to 138.03 µs |
| tokenize/encode/sentence          |   4.60 µs |     4.57 µs to 4.64 µs |
| tokenize/encode/unknown_words     |   1.55 ms |     1.54 ms to 1.56 ms |
| tokenize/encode_with_unk/sentence |   4.59 µs |     4.56 µs to 4.62 µs |
| tokenize/normalize/accented       |   1.41 µs |     1.41 µs to 1.43 µs |
| tokenize/normalize/ascii          |   2.15 µs |     2.14 µs to 2.18 µs |
| tokenize/normalize/cjk            |   1.52 µs |     1.51 µs to 1.53 µs |

### potion-base-4M

#### Configuration

| Setting                   | Value                                                            |
| ------------------------- | ---------------------------------------------------------------- |
| Target                    | aarch64-macos                                                    |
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

| Path                                           | First use | Warmed |
| ---------------------------------------------- | --------: | -----: |
| Embedder::embed_with (SENTENCE)                |         8 |      0 |
| Agent::search, reused buffers (8 texts, top 3) |         9 |      0 |
| Home::respond ("turn on the desk lamp")        |        10 |      9 |

#### Timing

| Benchmark                         |      Mean |           95% interval |
| --------------------------------- | --------: | ---------------------: |
| chunker/recursive                 |   5.98 ms |     5.95 ms to 6.02 ms |
| chunker/semantic                  |   7.11 ms |     7.07 ms to 7.16 ms |
| embed/embed/paragraph             | 165.23 µs | 164.14 µs to 166.53 µs |
| embed/embed/sentence              |   5.56 µs |     5.52 µs to 5.61 µs |
| embed/embed_into/sentence         |   5.55 µs |     5.51 µs to 5.60 µs |
| embed/pool/512_ids                |  18.39 µs |   18.28 µs to 18.55 µs |
| search/agent_search/1024          | 161.04 µs | 159.72 µs to 162.71 µs |
| search/agent_search/4096          | 627.73 µs | 623.59 µs to 632.65 µs |
| search/agent_search/8             |   6.91 µs |     6.87 µs to 6.98 µs |
| search/agent_search_reused/1024   | 158.28 µs | 156.92 µs to 159.74 µs |
| search/agent_search_reused/4096   | 624.02 µs | 618.57 µs to 630.65 µs |
| search/agent_search_reused/8      |   6.64 µs |     6.59 µs to 6.70 µs |
| search/cosine_similarity/dim128   | 151.01 ns | 150.08 ns to 152.14 ns |
| search/index_search/1024          | 153.61 µs | 152.55 µs to 154.90 µs |
| search/index_search/4096          | 621.42 µs | 616.90 µs to 627.09 µs |
| search/index_search/8             |   1.26 µs |     1.26 µs to 1.28 µs |
| search/insert/1024                |   5.90 ms |     5.86 ms to 5.97 ms |
| search/insert/8                   |  44.53 µs |   44.29 µs to 44.83 µs |
| tokenize/encode/paragraph         | 146.37 µs | 145.42 µs to 147.67 µs |
| tokenize/encode/sentence          |   4.73 µs |     4.70 µs to 4.77 µs |
| tokenize/encode/unknown_words     |   1.62 ms |     1.61 ms to 1.63 ms |
| tokenize/encode_with_unk/sentence |   4.71 µs |     4.68 µs to 4.74 µs |
| tokenize/normalize/accented       |   1.41 µs |     1.40 µs to 1.43 µs |
| tokenize/normalize/ascii          |   2.14 µs |     2.13 µs to 2.16 µs |
| tokenize/normalize/cjk            |   1.52 µs |     1.51 µs to 1.53 µs |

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
| potion-base-2M                |  8236880 bytes |
| pubmedbert-base-embeddings-2M |  8555584 bytes |
| potion-base-4M                | 15830080 bytes |

### Results by model

The maintainer ran `just baseline_s3 <model>` on the reference board for each
model. The flash image sizes come from `just baseline_sizes_s3`, which builds
the same release images with the pinned toolchain. Only `potion-base-2M` is
checked against the budgets. The other rows are measurements without a verdict.

| Model                         |      Flash image |   Peak heap |             Stack used | Search cold |        Search warm | Turn cold |         Turn warm | Search quality | Turn quality |
| ----------------------------- | ---------------: | ----------: | ---------------------: | ----------: | -----------------: | --------: | ----------------: | -------------: | -----------: |
| potion-base-2M                |  8,236,880 bytes | 4,000 bytes | 4,112 of 322,668 bytes |    1,505 us |   613 us per query |  2,013 us | 3,031 us per line |       10 of 12 |     12 of 12 |
| pubmedbert-base-embeddings-2M |  8,555,584 bytes | 4,000 bytes | 4,112 of 322,668 bytes |    1,508 us |   702 us per query |  2,004 us | 3,045 us per line |        7 of 12 |     12 of 12 |
| potion-base-4M                | 15,830,080 bytes | 6,608 bytes | 4,112 of 322,668 bytes |    2,106 us | 1,007 us per query |  2,006 us | 3,417 us per line |       12 of 12 |     12 of 12 |

Failing cases by model, the same ones the host report fails:

- `potion-base-2M`: `motor-overheat` and `wire-display` (ranking). The watchdog
  sentence outranks the motor stop for the overheating question, and the motor
  stop outranks the display wiring for the screen question.
- `pubmedbert-base-embeddings-2M`: `motor-overheat`, `bearing-replace`, and
  `wire-display` (ranking), `off-topic` (unsupported), and `crash-diagnosis`
  (ambiguous). The thermostat or the core dump sentence ranks first for the
  three ranking questions, the off-topic query scores above the 0.20 minimum,
  and the bearing replacement outranks the watchdog reset for the crash query.
- `potion-base-4M`: none.

`potion-base-4M` boots and runs from its 15,830,080-byte image, which leaves
553,920 bytes free in the factory application partition.

### Reference results

The maintainer ran `just baseline_s3 potion-base-2M` on the reference board. The
run printed the toolchain and the flash image below.

```text
rustc 1.100.0-nightly (860c29730 2026-11-16) (1.100.0.0)
LLVM version: 23.1.2
espflash 4.7.0
Flash image: 8236880 bytes
```

The firmware prints the Debug name of the clock, `_240MHz`, which is
`CpuClock::max()`.

### Board configuration

| Setting        | Value                                                        |
| -------------- | ------------------------------------------------------------ |
| Chip           | ESP32-S3                                                     |
| CPU clock      | _240MHz                                                      |
| PSRAM          | not enabled                                                  |
| Profile        | release                                                      |
| Features       | ESP32-S3, esp-agent/turns, example-common/measure, potion-2m |
| Model          | potion-base-2M                                               |
| Model revision | 389b9f64be5aa4ae7a6bc6fe95ef20ce485ae5da                     |
| max_length     | 512                                                          |
| normalize      | true                                                         |

### Board measurements

| Measure                       | Value                |
| ----------------------------- | -------------------- |
| Heap size                     | 73744 bytes          |
| Peak heap                     | 4000 bytes           |
| Index bytes                   | 2692 bytes           |
| Scratch bytes                 | 420 bytes            |
| Stack used                    | 4112 of 322668 bytes |
| Search cold latency           | 1505 us              |
| Search warm latency           | 613 us per query     |
| Turn cold latency             | 2013 us              |
| Turn warm latency             | 3031 us per line     |
| Search allocations, first use | 8                    |
| Search allocations, warmed    | 0                    |
| Turn allocations, first use   | 1399                 |
| Turn allocations, warmed      | 1399                 |
| Search quality                | 10 of 12 passed      |
| Turn quality                  | 12 of 12 passed      |
| Energy                        | unmeasured           |

### Failing cases

- motor-overheat (ranking)
- wire-display (ranking)

### Budget check

Every budget holds. The board passes the same number of cases as the host in
both workloads.

| Measure                   | Budget                              | Result                       |
| ------------------------- | ----------------------------------- | ---------------------------- |
| Flash image               | at most 9 MiB                       | 8,236,880 bytes, 87%         |
| Peak heap                 | at most 90% of the 73,744-byte heap | 4,000 bytes, 5%              |
| Stack high-water          | at most 75% of the main stack       | 4,112 of 322,668 bytes, 1.3% |
| Warm search latency       | at most 50 ms per query             | 0.61 ms                      |
| Warm turn latency         | at most 100 ms per line             | 3.03 ms                      |
| Cold latency              | at most 500 ms                      | 1.5 ms search, 2.0 ms turn   |
| Warmed search allocations | 0                                   | 0                            |
| Board quality             | same pass count as the host         | 10 of 12 and 12 of 12, equal |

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
