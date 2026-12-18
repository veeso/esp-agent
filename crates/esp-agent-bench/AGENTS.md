# AGENTS.md: esp-agent-bench

Guidance for coding agents working in `crates/esp-agent-bench`.

## Scope

Unpublished criterion benchmarks that run on regular computers.

- `src/lib.rs`: `MODELS`, one `BenchModel` per supported model (the order of
  `MODELS` in `examples/common/src/baseline.rs`), and the shared inputs.
- `benches/`: one file per group (`tokenize`, `embed`, `ranking`, `search`, `chunker`).
- `src/report.rs` and `src/bin/bench_report.rs`: render the criterion results
  as Markdown.
- `tests/encodings.rs`: checks every table encoding against the µSEM host
  fixtures and a potion-4M round trip, and that the released English µSEM models
  pack to their published images, since only this crate downloads models.
- `tests/potion.rs`: the tests that depend on the vocabulary and the scores of
  potion-2M, which the default model does not reproduce.
- `src/evidence.rs`: the pump manual, its expected spans, and `PumpFixture`, which ingests the
  manual through the chunker and answers the cases by search alone or by extraction, so the
  report compares quality, size, latency, and peak heap.
- `src/exact_terms.rs`: the exact-term corpus and cases that compare the search
  strategies.
- `src/shared_ranking.rs`: the classifier and lamp fixtures that every ranking
  answers, which `benches/ranking.rs` times and `baseline_report` scores.
- `src/quality.rs` and `src/bin/baseline_report.rs`: score the frozen baseline
  cases of `examples/common/src/baseline.rs` and print the host baseline. The
  crate includes that file, `corpus.rs`, `console.rs`, and the home of
  `examples/home-assistant` by path.

## Not here

- Library code or tests of library behavior that need no downloaded model: the
  layer crates.

## Dependencies

- Allowed: `esp-agent` (with its `chunker`, `classifier`, `evidence`, `turns`, `f16`, and `int8`
  features), `criterion`, `serde`, and `serde_json`, plus `esp-agent-pack` and `half` for
  the tests.
- The crate is `publish = false`; never publish it.

## `no_std`

This crate uses `std`. The chip Clippy recipes exclude it.

## API rules

- Benchmark the public API only, through the `esp-agent` facade.
- Add a new group as a new file in `benches/` with its `[[bench]]` entry.
- Benchmarks loop over every model in `MODELS`, with ids of the form
  `<group>/<model>/<benchmark>`. A new benchmark must do the same.
  The reports group results by the model in the second segment.

## Tests

`just test_bench` tests the report renderer, the baseline pass rules, and the
table encodings. `just bench_smoke` runs every benchmark once.

## Checks

```sh
just clippy_bench "-- -D warnings"
just test_bench
just bench_smoke
just bench_all
just bench <group>
just baseline_report
```

Everything else: see the root `AGENTS.md`.
