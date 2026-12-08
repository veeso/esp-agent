# AGENTS.md: esp-agent-patterns

Guidance for coding agents working in `crates/esp-agent-patterns`.

## Scope

The rules of command patterns: parsing literals and `{name}` captures,
normalization, and validation. Both `esp-agent-turns` (run-time vocabularies) and
`esp-agent-turns-macros` (compile-time declarations) use them, so a pattern is
checked the same way wherever it comes from.

## Not here

- Matching patterns against input, ranking, and vocabularies:
  `esp-agent-turns`.
- Expanding declarations into code: `esp-agent-turns-macros`.

## Dependencies

- Allowed: `core` and `alloc` only.
- Never: any other `esp-agent` crate, which would form a cycle with the macros.

## `no_std`

`#![no_std]` with `alloc`. Every allocation is a fallible reservation, so text
from the network yields an error instead of an abort.

## API rules

- The crate is internal: every item is `#[doc(hidden)]` and can change in any
  release. Document items anyway, for maintainers.
- A change to a rule changes both compile-time and run-time behavior: update
  the tests of both callers.

## Tests

Unit tests in `src/lib.rs`. Behavior through the macros and run-time
vocabularies is covered in `esp-agent-turns/tests/`.

## Checks

```sh
just test
just clippy "-- -D warnings"
just doc
```

Everything else: see the root `AGENTS.md`.
