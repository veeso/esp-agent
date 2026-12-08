# AGENTS.md: esp-agent-model-macros

Guidance for coding agents working in `crates/esp-agent-model-macros`.

## Scope

The proc macro `compile_model!`, which `esp-agent-model`'s `model!` calls to
turn a model folder into a `RawModel` expression while the firmware compiles.

- `src/lib.rs`: the `compile_model` entry point.
- `src/expand.rs`: the expansion into a constant `RawModel` expression.

## Not here

- Parsing and validating the model folder: `esp-agent-pack`, shared with the
  `esp-agent-pack` command.
- The public `model!` macro and `RawModel`: `esp-agent-model`.
- Turn macros (`targets!`, `target!`, `vocabulary!`, `TurnCommands`):
  `esp-agent-turns-macros`.

## Dependencies

- Allowed: `esp-agent-pack`, `proc-macro2`, `quote`, and `syn`.
- Never: `esp-agent-model` or any crate above it, which would form a cycle.

## `no_std`

This is a `proc-macro` crate that runs on the build machine with `std`.

## API rules

- The expansion names `RawModel` unqualified: `model!` imports it from
  `$crate::_private` before calling the macro. Keep the expansion's field list
  in step with `esp_agent_model::_private::RawModel`.
- Refer to built-in items through absolute paths (`::core::...`) so firmware
  that shadows them still compiles.
- Report every problem as a `compile_error!` that spans the string literal.

## Tests

Unit tests in `src/expand.rs` use `esp-agent-pack`'s `test-util` feature to
write model folders. End-to-end coverage lives in `esp-agent-model/tests/`.

## Checks

```sh
just test
just clippy "-- -D warnings"
just doc
```

Everything else: see the root `AGENTS.md`.
