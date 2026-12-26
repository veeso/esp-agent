# AGENTS.md: esp-agent-turns-macros

Guidance for coding agents working in `crates/esp-agent-turns-macros`.

## Scope

The proc macros of the turn layer:

- `src/catalog.rs`: `compile_targets!`, behind `targets!`.
- `src/target.rs`: `compile_target!`, behind `target!`.
- `src/vocabulary.rs`: `compile_vocabulary!`, behind `vocabulary!`.
- `src/commands.rs`: `#[derive(TurnCommands)]`.
- `src/drafts.rs`: the field enum and `DraftCommands` of `#[commands(drafts)]`.

## Not here

- The `macro_rules!` wrappers and the `_private` items the expansions name:
  `esp-agent-turns`.
- Pattern parsing and validation shared with run-time vocabularies:
  `esp-agent-patterns`.
- `esp-agent-model` defines `model!` and `esp-agent-model-macros` implements
  its `compile_model!` helper.

## Dependencies

- Allowed: `esp-agent-patterns`, `proc-macro-crate`, `proc-macro2`, `quote`,
  and `syn`.
- Never: `esp-agent-turns` or any crate above it, which would form a cycle.

## `no_std`

This is a `proc-macro` crate that runs on the build machine with `std`.

## API rules

- `targets!` passes `$crate` and the catalog declarations to `compile_targets!`. The
  expansion names `RawCatalog`, `RawDevice`, and `RawSelector` through `$crate::_private`,
  which re-exports them from `esp-agent-entity-resolution`. A device ID is any
  constant expression. Integer literals are compared by value; other expressions by token text.
- `target!` passes `$crate::_private::Entity` to `compile_target!`, and
  `vocabulary!` passes `$crate` to `compile_vocabulary!`.
- The derive finds its library with `library_path()`: `esp-agent-turns` when the
  crate being compiled depends on it, otherwise the `esp-agent` facade. Keep
  both paths working.
- Refer to built-in items through absolute paths, and report every problem as a
  compile error that spans the declaration.

## Tests

Unit tests in each module check diagnostics. End-to-end coverage lives in
`esp-agent-turns/tests/` and, for the facade path, in
`crates/esp-agent/tests/diagnostic.rs`.

## Checks

```sh
just test
just clippy "-- -D warnings"
just doc
```

Everything else: see the root `AGENTS.md`.
