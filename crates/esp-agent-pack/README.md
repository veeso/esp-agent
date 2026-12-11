# esp-agent-pack

Packs a static embedding model for
[`esp-agent`](https://crates.io/crates/esp-agent) into one image, so firmware
can keep the model in a flash partition of its own instead of the app image.
The crate also holds the model compiler that the `model!` macro of
`esp-agent-model` uses while the
firmware builds. Read the
[documentation website](https://esp-agent.veeso.dev/partitions.html) for the
partition guide.

## Usage

Install the command and pack a folder that holds `tokenizer.json` and
`model.safetensors`:

```sh
cargo install esp-agent-pack
esp-agent-pack model/ potion-2M.bin
```

`--encoding` stores the table in fewer bytes: `f16`, `int8-table` (one scale
for the table), or `int8-row` (one scale per row). The default is `f32`:

```sh
esp-agent-pack --encoding int8-row model/ potion-2M-int8.bin
```

Firmware loads an `f16` image with the `f16` feature of `esp-agent`, and an
8-bit image with its `int8` feature.

Write the image to a flash partition, map the partition in the firmware, and
load the bytes:

```rust
use esp_agent::model::Model;

let model = Model::from_bytes(partition_bytes).expect("the partition holds a model image");
```

## License

Licensed under the [Apache License 2.0](LICENSE).
