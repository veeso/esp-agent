# AGENTS.md: esp-agent-pack

Guidance for coding agents working in `crates/esp-agent-pack`.

## Scope

The `std` model compiler and the `esp-agent-pack` command.

- `src/compile.rs`: validates a model folder and compiles its vocabulary, for
  `esp-agent-model-macros` and for the command.
- `src/image.rs`: packs a compiled model into one image.
- `src/main.rs`: the `esp-agent-pack <MODEL_DIR> <OUTPUT>` command.
- `src/test_util.rs`: model folders for tests, behind the `test-util` feature.

## Not here

- Reading an image on the chip (`Model::from_bytes`): `esp-agent-model`.
- `esp-agent-model` defines the public `model!` macro. It calls the
  `compile_model!` proc macro defined in `esp-agent-model-macros`.

## Dependencies

- Allowed: `serde`, `serde_json`, and `tempfile` (optional, for `test-util`).
- Never: any `esp-agent` crate that depends on it.

## `no_std`

This crate uses `std`: it runs on the build machine. The chip Clippy recipes
exclude it; `just clippy_pack` lints it on the host.

## API rules

- The compiler items are internal and `#[doc(hidden)]`; only the command is
  user-facing.
- The image format must stay in step with `Model::from_bytes` in
  `esp-agent-model`: change both together.

## Tests

Unit tests next to their module, and `tests/cli.rs` for the command. The
command test packs the `tiny-2d` fixture of `esp-agent-model`.

## Checks

```sh
just test
just clippy_pack "-- -D warnings"
just pack_model
```

Everything else: see the root `AGENTS.md`.
