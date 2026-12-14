# Model in a Flash Partition

`model!` embeds the model in the firmware image. This page shows how to keep
the model in its own flash partition instead and load it when the firmware
starts.

## When you need it

- The firmware image would pass the 16 MB limit of the application partition.
- You want to update the model without reflashing the firmware.

## Pack the model

The `esp-agent-pack` command turns a model folder into one file that holds a
72-byte header, the vocabulary, the scales of an 8-bit table, and the embedding
table. The [Model Image Format](reference/model-image.md) describes the layout.

```sh
cargo install esp-agent-pack
esp-agent-pack path/to/model model.bin
```

The folder holds `tokenizer.json` and `model.safetensors`, as for `model!`. In
this repository, `just pack_model` packs the `usem-500k-en` example model with
`int8-row` weights into `target/usem-500k-en.bin`.

The table keeps its `f32` weights unless you choose a smaller encoding with
`--encoding`:

```sh
esp-agent-pack --encoding int8-row path/to/model model.bin
```

| `--encoding` | Table in the image                | Firmware feature |
| ------------ | --------------------------------- | ---------------- |
| `f32`        | 4 bytes per weight (default)      |                  |
| `f16`        | 2 bytes per weight                | `f16`            |
| `int8-table` | 1 byte per weight, one scale      | `int8`           |
| `int8-row`   | 1 byte per weight, per-row scales | `int8`           |

Packing reports an error if a weight rounds to infinity in `f16` or if an
8-bit scale is too large to decode to finite weights.

The header names the encoding, so the firmware loads every image the same way.
It only needs the matching [feature](crates.md#table-encodings):

```toml
[dependencies]
esp-agent = { version = "0.8", features = ["int8"] }
```

## Add a partition

Give the model a data partition next to the application. This is the table of
the demo for an ESP32-S3 with 16 MB of flash:

```csv
{{#include ../../examples/partition-model/partitions.csv}}
```

The `model` row starts at a multiple of 64 KiB, so the firmware can map the
partition into the address space and read it in place.

## Flash it

Write the packed model at the offset of the partition, then flash the firmware
with the same partition table.

```sh
espflash write-bin --chip esp32s3 0x310000 model.bin
espflash flash --chip esp32s3 --flash-size 16mb --partition-table partitions.csv firmware
```

## Load it in firmware

Read the partition table to find the partition by its label:

```rust
{{#include ../../examples/partition-model/src/main.rs:partition_find}}
```

Then give its bytes to `Model::from_bytes`:

```rust
{{#include ../../examples/partition-model/src/main.rs:partition_load}}
```

`from_bytes` needs a `&'static [u8]` and reads it in place, with no alignment
requirement. The example maps the partition into the data bus of the ESP32-S3
with `map_flash` from the `src/flash_map.rs` of the `partition-model` example,
so reading the model copies nothing to RAM. Another way is to read the partition into a buffer in PSRAM and leak it
for the rest of the program. The buffer can sit at any address.

The result is a normal `Model`. Use it with `Embedder`, `Knowledge`, and `Agent`
as you would a model from `model!`.

## Errors

`Model::from_bytes` validates the image structure and checks the model content
against the fingerprint in the header. It returns a `ModelError` on failure.

| Error                          | Usual cause                                                             |
| ------------------------------ | ----------------------------------------------------------------------- |
| `Truncated`                    | The partition is smaller than the packed image                          |
| `NotAModelImage`               | The partition was never flashed, so it is erased                        |
| `UnsupportedVersion { found }` | The image was packed by an `esp-agent-pack` with another format version |
| `InvalidShape`                 | The header is damaged                                                   |
| `InvalidVocabulary`            | The vocabulary is damaged                                               |
| `UnsupportedEncoding { .. }`   | The header is damaged                                                   |
| `EncodingDisabled { .. }`      | The firmware lacks the `f16` or `int8` feature                          |
| `InvalidScales`                | The scales are damaged                                                  |
| `FingerprintMismatch`          | The model content does not match the stored fingerprint                 |

The demo prints how to flash the model when it gets one of these errors.

## Things to know

- A model loaded with `from_bytes` and a `model!` model of the same folder are
  different models for `Agent::new`. A `Knowledge` store embedded with one is
  refused by an agent built with the other, with `AgentError::ModelMismatch`.
- The loader hashes the model content, excluding alignment padding and reserved
  header bytes. Loading takes longer for a larger model. See the
  [model image format](reference/model-image.md#fingerprint) for what the hash covers.
- Bytes after the end of the image, such as erased flash, are ignored.

## Try it

On an ESP32-S3 with 16 MB of flash, pack and flash the model, then run the
demo:

```sh
just lock # Generate Cargo.lock once after cloning.
just flash_model_s3
just run_s3_partition
```

Once the model is on the board, you can rerun `just run_s3_partition` without
the local model files.

Running `just run_s3_partition` before `just flash_model_s3` prints how to flash
the model.
