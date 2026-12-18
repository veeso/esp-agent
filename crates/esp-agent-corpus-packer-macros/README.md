# esp-agent-corpus-packer-macros

A support crate for the `pack_corpus!` macro of
[`esp-agent`](https://crates.io/crates/esp-agent). It splits documents into
passages, embeds them, and builds the corpus artifact while the firmware
compiles, then expands to the expression that loads it with `PackedCorpus`.

Firmware should not depend on this crate. Depend on `esp-agent` with its
`corpus-packer` feature instead, and call the macro through its `search`
module. Read the [documentation website](https://esp-agent.veeso.dev) for
guides.

## Usage

```rust
use esp_agent::search::pack_corpus;

let corpus = pack_corpus!(
    embedder,
    model = "model",
    sources = ["manual.md"],
)?;
```

## License

Licensed under the [Apache License 2.0](LICENSE).
