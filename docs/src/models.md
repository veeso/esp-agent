# Available Models

`esp-agent` ships no model. Your firmware chooses which static embedding models
it needs and embeds them with `model!`. The examples use `usem-500k-en`.

## Choose a model

All models use BERT WordPiece and a static embedding table. The µSEM models store
that table as INT8 rows, and the other models store it as F32. The sizes cover
the weights and compiled vocabulary. Budget separately for the rest of your
firmware. The [baseline](baseline.md#models) measures the speed, memory use, and
flash image size of the English models on the same workload.

### Embedded devices

Start here for smart homes, industrial maintenance, robotics, edge diagnostics,
IoT, and other embedded devices.

| Model                    | Languages          | Model data in flash | Parameters | Hugging Face                                                 |
| ------------------------ | ------------------ | ------------------: | ---------: | ------------------------------------------------------------ |
| `usem-500k-en`           | English            |            0.64 MiB |    512,000 | [veeso](https://huggingface.co/veeso/usem-500k-en)           |
| `usem-1m-en`             | English            |            1.27 MiB |  1,024,000 | [veeso](https://huggingface.co/veeso/usem-1m-en)             |
| `usem-500k-it`           | Italian            |            0.63 MiB |    512,000 | [veeso](https://huggingface.co/veeso/usem-500k-it)           |
| `usem-1m-it`             | Italian            |            1.27 MiB |  1,024,000 | [veeso](https://huggingface.co/veeso/usem-1m-it)             |
| `usem-500k-fr`           | French             |            0.63 MiB |    512,000 | [veeso](https://huggingface.co/veeso/usem-500k-fr)           |
| `usem-1m-fr`             | French             |            1.27 MiB |  1,024,000 | [veeso](https://huggingface.co/veeso/usem-1m-fr)             |
| `usem-500k-de`           | German             |            0.63 MiB |    512,000 | [veeso](https://huggingface.co/veeso/usem-500k-de)           |
| `usem-1m-de`             | German             |            1.27 MiB |  1,024,000 | [veeso](https://huggingface.co/veeso/usem-1m-de)             |
| `usem-500k-zh`           | Simplified Chinese |            0.62 MiB |    512,000 | [veeso](https://huggingface.co/veeso/usem-500k-zh)           |
| `usem-1m-zh`             | Simplified Chinese |            1.26 MiB |  1,024,000 | [veeso](https://huggingface.co/veeso/usem-1m-zh)             |
| `usem-500k-es`           | Spanish            |            0.63 MiB |    512,000 | [veeso](https://huggingface.co/veeso/usem-500k-es)           |
| `usem-1m-es`             | Spanish            |            1.27 MiB |  1,024,000 | [veeso](https://huggingface.co/veeso/usem-1m-es)             |
| `usem-500k-multilingual` | all six            |            2.12 MiB |  1,709,696 | [veeso](https://huggingface.co/veeso/usem-500k-multilingual) |
| `usem-1m-multilingual`   | all six            |            3.46 MiB |  2,781,184 | [veeso](https://huggingface.co/veeso/usem-1m-multilingual)   |

`usem-500k-en` is the default and needs about 0.64 MiB. Pick `usem-1m-en` when
you can spare 1.27 MiB, because it scores higher and refuses the off-topic
baseline question. Pick one language edition per device language, and a
multilingual model only when one device serves several languages. These models
are not for general text. The [µSEM family](usem/index.md) page lists the
pinned revisions and the board results of every model.

### General purpose

Use these for English text outside the embedded areas, on boards with 16 MiB of
flash.

| Model            | Languages | Model data in flash | Parameters | Hugging Face            |
| ---------------- | --------- | ------------------: | ---------: | ----------------------- |
| `potion-base-2M` | English   |            7.64 MiB |  1,889,792 | [Minish Lab][potion-2m] |
| `potion-base-4M` | English   |           14.85 MiB |  3,779,584 | [Minish Lab][potion-4m] |

Start with `potion-base-2M` for general English search. If your application
partition has room, `potion-base-4M` scores higher on Minish Lab's
[retrieval benchmarks][potion-4m].

### Medical

| Model                           | Languages | Model data in flash | Parameters | Hugging Face           |
| ------------------------------- | --------- | ------------------: | ---------: | ---------------------- |
| `pubmedbert-base-embeddings-2M` | English   |            7.90 MiB |  1,953,408 | [NeuML][pubmedbert-2m] |

For biomedical English text, try `pubmedbert-base-embeddings-2M`, which NeuML
evaluated on [PubMed datasets][pubmedbert-2m]. It needs a board with 16 MiB of
flash.

## Download a model

Download `tokenizer.json` and `model.safetensors` from the same revision.
Run this from your firmware crate to fetch the `usem-500k-en` revision used by
the examples and tests.

```sh
base=https://huggingface.co/veeso/usem-500k-en/resolve/5f7084f9c9dbd1a129d7f086108503982c73e395
mkdir -p model &&
  curl --fail --location "$base/tokenizer.json" -o model/tokenizer.json &&
  curl --fail --location "$base/model.safetensors" -o model/model.safetensors
```

## Embed it

With `Model` and `model` imported from `esp_agent`, embed the directory and
rebuild your firmware. The path is relative to your firmware crate.

```rust
static USEM: Model = model!("model", encoding = "int8-row");
```

The µSEM models need that encoding and the `int8` feature of the crate:
`esp-agent = { version = "0.10", features = ["int8"] }`. Without the encoding the
table takes four times the flash. The general-purpose and medical models use
plain `model!("model")`.

Create an `Embedder` from the model and embed text with it. You can call `model!`
multiple times with different directories and create an `Embedder` for each model.

```rust
use esp_agent::Embedder;

let embedder = Embedder::new(USEM);
let vector = embedder.embed("Replace the pump bearing when vibration rises above 7 millimeters per second.");
```

The embedder gives access to the scratch buffers, the tokenizer, and the pooling.
The corpora, classifiers, and conversations of the firmware each take it as their
constructor argument. See [Building an agent](building-an-agent.md).

## What the build checks

`model!` compiles `tokenizer.json` into a sorted binary vocabulary and reads the
embedding table in `model.safetensors`. The build fails if the source table uses a
data type other than F32, contains non-finite weights, or its size disagrees with
its shape.

## Switching models

Check that the rebuilt firmware fits the application partition before flashing,
or keep the model in its own partition as [this guide](partitions.md) shows.
Potion 4M alone occupies 14.85 MiB, so check the partition size even on a board
with 16 MiB of flash. Rebuild the embeddings in your store when you switch
models. A `Corpus` embeds its texts and its queries with one `Embedder`, so create a
new corpus from an embedder of the model you switch to.

[potion-2m]: https://huggingface.co/minishlab/potion-base-2M
[pubmedbert-2m]: https://huggingface.co/NeuML/pubmedbert-base-embeddings-2M
[potion-4m]: https://huggingface.co/minishlab/potion-base-4M
