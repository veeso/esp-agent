# AGENTS.md: esp-agent-turns

Guidance for coding agents working in `crates/esp-agent-turns`.

## Scope

The turn layer: everything a conversation needs to recognize and run commands.

- `src/conversation.rs`: `Conversation` and `ConversationBuilder`, which run a
  turn and keep its bounded memory.
- `src/context.rs`: the memory, `TurnQuery`, and the `TurnHandler` types of a turn.
- `src/drafts.rs`: the bounded recognition of complete and unfinished commands,
  `DraftCommands`, `CommandDraft`, and `DraftLimits`.
- `src/draft_conversation.rs`: `DraftConversation`, which completes drafts
  across turns.
- `src/commands.rs`: `TurnCommands`, `CommandHandler`, `Vocabulary`, and the
  exact matchers.
- `src/runtime_vocabulary.rs`: `RuntimeVocabulary`, built from strings at run
  time.
- `src/semantic.rs`: ranks the active phrases against a turn by meaning, and
  `CommandCandidate`, the phrase that a filter and a hint see.
- `src/spelling.rs`: corrects typing mistakes toward the handler's words.
- `src/lib.rs`: the `targets!`, `target!`, and `vocabulary!` macros and the
  `_private` items their expansions and the derive use.

## Not here

- Tokenizing, model loading, and embedding: `esp-agent-model`.
- Target catalogs (`TargetCatalog`, `EntityCatalog`), the `TargetLookup` trait, and entity
  resolution: `esp-agent-entity-resolution`.
- Rankings, queries, and BM25 postings: `esp-agent-ranking`.
- Stored-text search: `esp-agent-retrieval`.
- The proc macros themselves: `esp-agent-turns-macros`. Pattern rules shared
  with them: `esp-agent-patterns`.
- Re-exports and the crate-level guide of the whole stack: `esp-agent`.

## Dependencies

- Allowed: `esp-agent-entity-resolution`, `esp-agent-model`, `esp-agent-patterns`,
  `esp-agent-ranking`, and `esp-agent-turns-macros`.
- Never: `esp-agent-retrieval`, `esp-agent`, `esp-hal`, or any chip crate. A
  conversation needs no stored texts.

## `no_std`

`#![no_std]` with `alloc`. The crate must build for the host and for every
supported chip.

## API rules

- Every public item has canonical rustdoc.
- Generated code names the items in `_private` and the crate root, through
  `crate` inside this crate, `::esp_agent_turns` for dependents, or
  `::esp_agent::turns` for firmware that depends only on the facade, whose `turns`
  module re-exports `_private`. Keep `_private` `#[doc(hidden)]` and in step with the paths that
  `esp-agent-turns-macros` emits.
- `Embedder` is re-exported because handlers and generated code name it. `Query`, `Ranking`,
  and `SearchError` are not: firmware imports them from `esp_agent::ranking`.
- `Conversation::turn` calls `TurnHandler::check_ranking` before it corrects, cancels, or
  clears anything, and passes the same `TurnQuery` to every `parse` call of the turn.
- Keep exact matchers borrowing the input, and keep the allocation contracts in
  `tests/allocations.rs`.

## Tests

- Unit tests live next to their module.
- Integration tests live in `tests/` and embed the `tiny-2d` fixture of
  `esp-agent-model` by relative path. `tests/conversation.rs` covers
  `Conversation` and the derive without the facade.
- Tests that include example firmware code stay in `crates/esp-agent/tests/`.

## Checks

```sh
just test
just clippy "-- -D warnings"
just doc
```

Everything else: see the root `AGENTS.md`.
