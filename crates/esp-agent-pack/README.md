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

Write the image to a flash partition, map the partition in the firmware, and
load the bytes:

```rust
use esp_agent::model::Model;

let model = Model::from_bytes(partition_bytes).expect("the partition holds a model image");
```

## License

Licensed under the [Apache License 2.0](LICENSE).
