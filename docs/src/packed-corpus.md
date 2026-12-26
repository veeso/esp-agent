# Packed Knowledge

To build an in-memory index, firmware uses a [`Chunker`](chunker.md) to split
documents before inserting their passages into a [`Corpus`](search.md), which
embeds and indexes them in RAM. Packing does that work on the build machine
instead. The build writes one read-only artifact with the passages, their vectors,
and the lexical index, and the firmware searches it in place in flash.

## What packing moves off the device

| Step                               | `Corpus`          | `PackedCorpus`  |
| ---------------------------------- | ----------------- | --------------- |
| Split the documents into passages  | Firmware, at boot | Build machine   |
| Embed every passage                | Firmware, at boot | Build machine   |
| Build the lexical index            | Firmware, at boot | Build machine   |
| Hold the vectors, texts, and index | Heap              | Flash, in place |
| Embed the query and score the rows | Firmware          | Firmware        |

On the device, `PackedCorpus::from_bytes` validates the artifact once and loads
the document and passage metadata into RAM. A search scores the rows in the
artifact. The artifact must fit in flash, and the metadata, query scratch, and
hits must fit in RAM. See [Memory](#memory) for what to budget.

Packing is behind the `corpus-packer` [feature flag](crates.md#feature-flags) of
`esp-agent`, which enables `search`. Enable `int8` for the µSEM model used below.

```toml
[dependencies]
esp-agent = { version = "0.10", features = ["corpus-packer", "int8"] }
```

## Pack documents with `pack_corpus!`

`pack_corpus!` runs while the firmware compiles. It reads the model and the
documents, splits each document with the [chunker](chunker.md), embeds every
passage, builds the lexical index, and writes the artifact into the firmware
image. Its first argument is the `Embedder` that the firmware uses at run time.
The macro evaluates to a `Result<PackedCorpus<'static>, PackedCorpusError>`.

The `packed-corpus` firmware wraps `pack_corpus!` to use the same settings in its
host tests. The model and source paths are relative to the calling crate's manifest.

```rust
use esp_agent::{Embedder, Model, model};

{{#include ../../examples/packed-corpus/src/main.rs:embedder}}

{{#include ../../examples/packed-corpus/src/manuals.rs:pack_settings}}

{{#include ../../examples/packed-corpus/src/main.rs:pack}}
```

`EMBEDDER` is a `static` next to the model, so the corpus and the rest of the
firmware share one embedder. After its embedder argument, `pack_corpus!` takes
these keys in any order, each at most once:

| Key        | Value                                                             | Default                                                                             |
| ---------- | ----------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| `model`    | The path of the model folder. Required                            | none                                                                                |
| `sources`  | One path, or a list of at least one path. Required                | none                                                                                |
| `encoding` | `"f32"`, `"f16"`, `"int8-table"`, or `"int8-row"`                 | `"f32"`                                                                             |
| `embedder` | `{ max_length: <usize>, normalize: <bool> }`, each field optional | `EmbedderConfig::default()`                                                         |
| `chunker`  | `recursive { .. }` or `semantic { .. }`, every field required     | Recursive, preferred minimum 32 tokens, maximum 128 tokens, up to 16 overlap tokens |
| `lexical`  | `true`, `false`, or `{ candidates: <usize> }`                     | `true`, with the default `LexicalConfig`                                            |

- Relative paths resolve against the folder of the `Cargo.toml` of the crate
  being compiled, as they do for `model!`.
- Pass the same `encoding` as the `model!` of the firmware. The artifact records
  the fingerprint of the model, which covers its encoding.
- The macro cannot read the first argument at build time. If the firmware builds
  its embedder with `Embedder::with_config`, give the same `max_length` and
  `normalize` to the `embedder` key.
- `chunker = recursive { min_tokens, max_tokens, overlap_tokens, separators }`
  cuts at the separators you list, and the default separators are `"\n\n"`,
  `"\n"`, and `" "`. `chunker = semantic { min_tokens, max_tokens,
  overlap_tokens, threshold }` cuts where the topic changes. Both are described in
  [Splitting Documents](chunker.md).
- `lexical = false` leaves the lexical index out and makes the artifact smaller. A
  lexical or hybrid search then returns `SearchError::MissingLexicalIndex`.
  `lexical = { candidates: 8 }` sets the size of the lexical candidate pool.
- The build tracks the model files and every source, so changing one packs the
  corpus again on the next build. A source that is not valid UTF-8, a missing
  file, or an invalid argument is a compile error at the argument.

## Several documents

`sources` takes a list. Each document keeps its identifier, which is its position
in the list, and its name, which is the path as written in `sources`. Passages
never cross documents. `PackedCorpus::documents()` returns the `PackedDocument`s
in order, each with its `name` and `text`.

Every hit carries a `PackedPassage` payload with the `document` identifier and
the byte range `start..end` of the passage in the text of that document. Add
`evidence` to your `esp-agent` features to use the rendering and extraction
examples below. The renderer turns the identifier into a name and prints the
source bytes of each evidence span:

```rust
{{#include ../../examples/packed-corpus/src/answer.rs:render}}
```

## Search a packed corpus

`PackedCorpus::search` and `search_into` take the same `Query` as a `Corpus`, with
the same rankings, filters, and hints. `search` returns `TextHit`s that work with
the [evidence extractor](evidence.md). `search_into` writes `Hit`s into your
reusable buffer; pass each hit's index to [`PackedCorpus::text`] to read its text.
The example searches with a hybrid ranking, extracts one span per question, and
prints it with its manual:

[`PackedCorpus::text`]: https://docs.rs/esp-agent-retrieval/latest/esp_agent_retrieval/struct.PackedCorpus.html#method.text

```rust
{{#include ../../examples/packed-corpus/src/main.rs:answer}}
```

A filter reads the `PackedPassage` payload. This one keeps the passages of the
first document:

```rust
use esp_agent::Query;
use esp_agent::search::PackedPassage;

let query = Query::new("What does error E42 mean?")
    .filter(|passage: &PackedPassage| passage.document == 0);
let hits = corpus.search(query, 3)?;
```

`corpus` is the corpus from above. A packed corpus without a lexical index
answers semantic searches only. `has_lexical_index()` tells which one you have.
`search_into` takes the same reusable buffers as `Corpus::search_into`, and with
warm buffers it does not allocate.

A packed corpus returns the same passages, in the same order, with the same texts
and payloads as a `Corpus` built from the same passages with the same model and
settings. The scores agree within `PackedCorpus::SCORE_TOLERANCE`, which is `1e-5`.

## Load an artifact from bytes

`pack_corpus!` is `PackedCorpus::from_bytes` applied to bytes that the macro
generated. Load an artifact that was packed earlier, such as a file in the
firmware image or in a flash partition, with the same call:

```rust
{{#include ../../crates/esp-agent/tests/packed_corpus.rs:from_bytes}}
```

The slice may sit at any alignment and may be longer than the artifact. A flash
partition is larger than what was written to it, and the loader stops at the
length that the header declares and ignores the erased bytes after it.
`PackedCorpus::as_bytes()` returns the artifact exactly. The
[partition guide](partitions.md#keep-a-corpus-in-a-partition) shows how to map a
partition.

## Pack on the host with a library

Programs that pack on the host, such as a build script or a command, use the
`esp-agent-corpus-packer` crate. It is a host crate that never enters the firmware.

```toml
[build-dependencies]
esp-agent-corpus-packer = "0.10"
```

`pack_corpus(model_dir, &documents, &config)` takes the model folder, the
`SourceDocument`s (a name and a text each), and a `CorpusPackerConfig`. Packing
releases the model image when it returns, even on error. The config has the same
four settings as the macro keys, and its default is the default of the table above:

| Field      | Type                    | Default                               |
| ---------- | ----------------------- | ------------------------------------- |
| `encoding` | `Encoding`              | `Encoding::F32`                       |
| `embedder` | `EmbedderConfig`        | `EmbedderConfig::default()`           |
| `chunker`  | `ChunkConfig`           | `CorpusPackerConfig::DEFAULT_CHUNKER` |
| `lexical`  | `Option<LexicalConfig>` | `Some(LexicalConfig::default())`      |

`CorpusPackerConfig` implements `Default` even when the chunker's separators
borrow from local data.

A `build.rs` packs one manual and writes the artifact next to the other generated
files:

```rust
use std::path::Path;

use esp_agent_corpus_packer::{CorpusPackerConfig, Encoding, SourceDocument, pack_corpus};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=manual.md");
    println!("cargo::rerun-if-changed=model/model.safetensors");
    println!("cargo::rerun-if-changed=model/tokenizer.json");
    let text = std::fs::read_to_string("manual.md")?;
    let documents = [SourceDocument {
        name: "manual.md",
        text: &text,
    }];
    let config = CorpusPackerConfig {
        encoding: Encoding::Int8PerRow,
        ..CorpusPackerConfig::default()
    };
    let bytes = pack_corpus(Path::new("model"), &documents, &config)?;
    std::fs::write(
        Path::new(&std::env::var("OUT_DIR")?).join("manual.espcorpus"),
        bytes,
    )?;
    Ok(())
}
```

The firmware includes the file and loads it with the embedder it uses everywhere
else:

```rust
use esp_agent::search::PackedCorpus;
use esp_agent::{Embedder, Model, model};

static USEM: Model = model!("model", encoding = "int8-row");
static EMBEDDER: Embedder = Embedder::new(USEM);

let corpus = PackedCorpus::from_bytes(
    EMBEDDER,
    include_bytes!(concat!(env!("OUT_DIR"), "/manual.espcorpus")),
)?;
```

`pack_corpus` returns a `CorpusPackError` when the model folder cannot be packed,
when the chunker rejects its configuration or a document, or when a count or an
offset does not fit the 32-bit fields of the artifact.

## Compatibility errors

The table lists the errors `PackedCorpus::from_bytes` can return. See the format
reference for the [order of the loading checks](reference/corpus-format.md#loading-checks).
The loader reads every number and every range with checked arithmetic, so a
damaged artifact gets an error and never a panic.

| Error                         | Usual cause                                                                       |
| ----------------------------- | --------------------------------------------------------------------------------- |
| `Truncated`                   | The bytes end before the header or before the length that the header declares     |
| `NotAPackedCorpus`            | The bytes are not a corpus artifact, such as an erased partition or a model image |
| `UnsupportedVersion { .. }`   | The artifact was packed with another format version                               |
| `ChecksumMismatch`            | The artifact is damaged                                                           |
| `UnsupportedEncoding { .. }`  | The artifact stores its vectors in an encoding that this loader does not read     |
| `ModelMismatch { .. }`        | The embedder uses another model, or the same model in another encoding            |
| `ConfigMismatch`              | The embedder uses another `max_length` or `normalize` than the packer did         |
| `InvalidLayout`               | The header or the sections are inconsistent, or the model has another dimension   |
| `InsufficientMemory`          | The document or passage metadata table could not be allocated                     |
| `InvalidDocument { index }`   | A document entry points outside the text section or holds invalid UTF-8           |
| `InvalidPassage { index }`    | A passage names no document, is empty or out of order, or ends inside a character |
| `NonFiniteVector { passage }` | A vector holds a value that is not finite                                         |
| `InvalidLexicalIndex`         | The lexical section is malformed or does not hold one entry per passage           |

`ModelMismatch` carries the fingerprint of the embedder and the fingerprint of the
artifact, so a log line tells which side changed. The checksum detects damage. It
does not authenticate the artifact: integrity is not authenticity, so firmware
owns the signing of partitions, the authentication of what it flashes, and the
updates. The [artifact format](reference/corpus-format.md) describes every check.

## Memory

A `PackedCorpus` holds two tables on the heap: one `PackedPassage` of 12 bytes per
passage and one `PackedDocument` per document, which holds the name and the text
of the document as two string slices. `heap_size()` reports their capacity:

```text
heap_size = passages * size_of::<PackedPassage>() + documents * size_of::<PackedDocument>()
```

The vectors, the source text, and the lexical index stay in the artifact. The
loader reads them where they are, at any alignment, so there is no copy and no
fallback that copies when the bytes are misaligned. The loader returns
`InsufficientMemory` if it cannot reserve either metadata table.

Budget additional heap for the query buffers and hits. Semantic and hybrid
searches need `Scratch` for normalized text, token IDs, and an embedding of
`dim` floats. Lexical and hybrid searches need `LexicalScratch` for one score per
passage, one bit per indexed term, and room for two candidate
pools. Each pool holds the larger of `top_k` and the configured candidate count,
capped at the passage count. Allow space for up to `top_k` hits. `search`
allocates fresh buffers; `search_into` reuses yours and allocates only when they
need to grow.

The artifact stores the vectors as `f32`, whatever the encoding of the model, so
it takes `4 * dim` bytes per passage, plus 12 bytes of passage entry, the source
texts and names, and the lexical section. Check the size of the file against the
application partition or the partition that holds the corpus.

## Run the example

The `packed-corpus` example packs two synthetic manuals, one for a pump
controller and one for an actuator, and answers questions about them from the
serial console. From the repository root, run it on an ESP32-S3:

```sh
just run_packed_corpus
```

The banner lists the prompts to try:

- `What does error E42 mean?`
- `When should the impeller seal be replaced?`
- `How long is the valve stroke?`
- `How do I calibrate the actuator end stops?`
- `What does the controller cost?`

Each answer is an excerpt with its manual and its source bytes. The last question
asks for something the manuals do not say, so the console reports that it found no
evidence. `just run_packed_corpus` is `just run_s3 packed-corpus`, and the
`run_<chip>` recipes of the other chips take the same scenario, such as
`just run_c6 packed-corpus`.

## Measured costs

The `compare` build requires an ESP32-S3. Run it with `just bench_packed_corpus_s3`.
It times the first packed load after board initialization and reuses
that corpus for the query measurements. It also times the first in-memory build,
which chunks, embeds, and indexes both manuals. It logs setup time, heap, flash,
query latency, and the largest score difference between the two corpora.

The recorded figures below are from runs that timed a packed reload after the
same artifact had already been loaded and validated. The first packed load was
not timed. The in-memory figure measures its first build.

| Measure                  | In-memory `Corpus` | `PackedCorpus`         |
| ------------------------ | ------------------ | ---------------------- |
| Board                    | ESP32-S3 rev v0.2  | ESP32-S3 rev v0.2      |
| Passages                 | 127                | 127                    |
| Setup time               | 593 ms (build)     | 14 ms (reload)         |
| Heap                     | 109,664 B          | 1,556 B                |
| Flash                    | 15,858 B           | 73,234 B               |
| Semantic query           | 2,077 µs           | 3,107 µs               |
| Hybrid query             | 4,255 µs           | 5,582 µs               |
| Largest score difference | reference          | 0 (same top 3 indices) |

The maintainer ran `just bench_packed_corpus_s3` twice on 2026-12-18 on an ESP32-S3
(revision v0.2, 16 MB of flash) with the release profile. Both runs logged
identical figures. Each latency is the mean over the five prompts above
repeated 10 times after one warm-up pass, with the top 3 hits. Heap is the growth of
the allocated heap bytes over each setup. Flash is the artifact for the packed
corpus and the text of the two manuals for the in-memory corpus. Neither counts
the model. The score difference is the largest absolute difference between the
scores of the two corpora over the prompts and both rankings, and the top 3
indices were the same for every prompt. The firmware logs the passage count of the
packed corpus, and the host test of the example checks that the in-memory corpus holds
the same number.

The `compare` build enables the `large-heap` feature of `example-common`, which
gives the ESP32-S3 a heap of 204,800 bytes (200 KiB) in place of the 73,744 bytes
of the other builds. The in-memory corpus does not fit the default heap. With that
heap, the same firmware panicked with `memory allocation of 6144 bytes failed`
while inserting passages. A temporary log of the heap bytes in use showed
between 43,284 and 45,868 bytes before the first insert, depending on how the
passages were held, and 59,508 bytes after 16 of the 127 passages. The packed
corpus holds 1,556 bytes of heap and works with the default heap.
