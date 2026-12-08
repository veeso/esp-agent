# AGENTS.md: esp-agent-bench

Guidance for coding agents working in `crates/esp-agent-bench`.

## Scope

Unpublished criterion benchmarks that run on regular computers.

- `src/lib.rs`: the shared model and inputs.
- `benches/`: one file per group (`tokenize`, `embed`, `search`).
- `src/report.rs` and `src/bin/bench_report.rs`: render the criterion results
  as Markdown.

## Not here

- Library code or tests of library behavior: the layer crates.

## Dependencies

- Allowed: `esp-agent`, `criterion`, `serde`, and `serde_json`.
- The crate is `publish = false`; never publish it.

## `no_std`

This crate uses `std`. The chip Clippy recipes exclude it.

## API rules

- Benchmark the public API only, through the `esp-agent` facade.
- Add a new group as a new file in `benches/` with its `[[bench]]` entry.

## Tests

`just test_bench` tests the report renderer. `just bench_smoke` runs every
benchmark once.

## Checks

```sh
just clippy_bench "-- -D warnings"
just test_bench
just bench_smoke
just bench_all
just bench <group>
```

Everything else: see the root `AGENTS.md`.
