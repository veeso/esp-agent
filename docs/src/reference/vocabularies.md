# Vocabularies

A vocabulary is the parser for one language of an action enum `T`: a
`Vocabulary<T>` compiled into the firmware, or a `RuntimeVocabulary<T>` built
while it runs. A `CommandHandler` parses with one vocabulary at a time, and
firmware replaces it with `set_vocabulary` while a conversation is running. The
[Switching languages](../languages.md) guide shows it in use.

## vocabulary!

`vocabulary!` evaluates to a `Vocabulary<T>`. Each entry names an enum variant
and one or two clauses. Separate entries with semicolons; the final semicolon
is optional.

```text
BODY := ITEM [; ITEM ..]
ITEM := ENTRY | cancel ["phrase", ..]
ENTRY := Enum::Variant [ { field: Type, .. } ] => CLAUSE [, CLAUSE]
CLAUSE := explicit ["pattern", ..] | previous ["phrase", ..]
```

```rust
{{#include ../../../crates/esp-agent-turns/tests/support/italian_vocabulary.rs:italian}}
```

| Clause     | Needs                | Selector                   |
| ---------- | -------------------- | -------------------------- |
| `explicit` | A `{target}` capture | `TargetSelector::Explicit` |
| `previous` | No `{target}`        | `TargetSelector::Previous` |

An entry holds each clause at most once, in either order, and each list needs at
least one string. A variant with fields lists them with their types, so a
`{field}` capture can be converted with the type's `core::str::FromStr`. Every
field appears exactly once in each pattern. A `previous` phrase can consist
solely of a typed capture, such as `"{level}"`.

The expansion is a constant expression. It can initialize a `static`, or be passed
straight to `set_vocabulary`. Spell the enum path identically in every entry:
don't mix `Action::On` with `crate::Action::Off`. Put generic arguments on the
enum, as in `Dim::<u8>::Set`, not on the variant. In a generic function the
arguments can use the function's parameters, as in `Dim::<T>::Set`.

If a nested macro in an enum path or field type emits an unqualified name that
conflicts with the generated parser's input binding, define a type alias outside
`vocabulary!` and use that alias in the declaration. For example, define
`type Selected = Action<{ setting!() }>;` and then write `Selected::Off`.

A vocabulary has no previous word like `#[commands(previous = "it")]`. The text
that `{target}` captures is always an explicit name, so “accendi lo” selects a
target called “lo”. Write follow-ups as `previous` phrases instead.

A body holds at most one `cancel` clause, with the phrases that cancel a pending
question. It still needs at least one entry. See [Cancel phrases](#cancel-phrases).

## Matching

- The whole input must match after trimming leading whitespace and any run of
  trailing whitespace, `.`, `!`, and `?`. The declared phrases are trimmed the
  same way. “ SPEGNILA! ? ” therefore matches `"spegnila"`.
- Literals fold ASCII case only. “Basta così” matches `"basta così"`, but “BASTA
  COSÌ” does not, because `Ì` is not the ASCII upper case of `ì`. Declare a
  phrase once for each spelling that users type.
- `{field}` captures are converted with `FromStr`, and a rejected value means the
  input is not that command.
- Input that two patterns accept is declined instead of guessed. With `explicit
  ["metti {target}"]` and `explicit ["metti {target} via"]`, “metti Luna via”
  matches both and is not a command.
- The generated matcher borrows the input without allocating. Field types'
  `FromStr` implementations and custom parsers passed to `Vocabulary::new`
  can allocate.

## Cancel phrases

A cancel phrase is plain text, with no captures and no braces. It matches the
whole input with the same trimming and ASCII case folding as other phrases, so
“ NEVER MIND!? ” matches `"never mind"`. The conversation asks for a cancel before it
parses, so a cancel phrase wins over a command phrase with the same text. The
[Turns](../turns.md#cancel-phrases) guide describes what a cancel does.

## Build-time checks

The macro fails the build, pointing at the declaration, for each problem in this
table. It shares the [derive's capture and pattern checks](turn-macros.md#build-time-checks-1),
such as rejecting unknown captures, missing field captures, and duplicate
patterns. The `{target}` rule depends on the clause: `explicit` requires it,
and `previous` forbids it.

| Problem                                           | Message contains                          |
| ------------------------------------------------- | ----------------------------------------- |
| A body without entries                            | `at least one entry`                      |
| A path with fewer than two segments               | `` `Enum::Variant` ``                     |
| Entries that spell the enum path differently      | `spell the enum path identically`         |
| Generic arguments on a variant                    | `put generic arguments on the enum`       |
| The same variant declared twice                   | `duplicate entry`                         |
| The same field declared twice in an entry         | `duplicate field`                         |
| An empty `explicit`, `previous`, or `cancel` list | `at least one phrase`                     |
| A clause repeated in one entry                    | `` repeated `explicit` `` (or `previous`) |
| A second `cancel` clause                          | ``repeated `cancel` clause``              |
| Any other clause keyword                          | `` expected `explicit` or `previous` ``   |
| An `explicit` pattern without `{target}`          | `needs a {target} capture`                |
| A `previous` phrase with `{target}`               | `cannot hold {target}`                    |
| A cancel phrase with a capture or a brace         | `cannot hold a capture`                   |
| An empty normalized `previous` or cancel phrase   | `empty phrase`                            |
| Two patterns equal ignoring ASCII case            | `duplicate pattern`                       |
| Two cancel phrases equal ignoring ASCII case      | `duplicate cancel phrase`                 |

## Runtime API

- `Vocabulary::new(parse)` wraps a parser function, and `Vocabulary::parse(input)`
  runs it. A vocabulary is `Copy`.
- `Vocabulary::with_cancel(phrases)` sets the cancel phrases of a vocabulary built
  with `new`. It does not normalize or check them as `vocabulary!` does.
- `Vocabulary::parse_turn(input, embedder, min_similarity, query, &targets)` is the
  parser of a turn. It returns the exact command with the score `1.0`, and
  otherwise ranks the phrases of a vocabulary made by `vocabulary!` or
  `derived()`. A vocabulary made with `new` has no phrases to rank, so it
  recognizes exact commands only and rejects `Ranking::word_overlap()`.
  `ActiveVocabulary` and `RuntimeVocabulary`
  have the same method. `query` is the `TurnQuery` of the turn, which carries the
  ranking, the filter, the hint, and the postings, and the method returns
  `Err(SearchError)` for a ranking that cannot run.
- `build_lexical_index(config)` builds the BM25 postings that the lexical and
  hybrid rankings read: one row for each command phrase, in phrase order, then
  one for each cancel phrase. It returns `VocabularyError::OutOfMemory` when a
  reservation fails. A handwritten `TurnHandler` hands it to its turns with
  `TurnQuery::with_lexical_index`, and builds it again after a phrase is added to a
  `RuntimeVocabulary`. The ranking returns `SearchError::MismatchedLexicalIndex`
  if the postings have different rows or a different row order. A `CommandHandler`
  builds and keeps its own postings: pass a `LexicalConfig` to
  `CommandHandler::with_lexical_index`.
- `cancels(input)`, on a `Vocabulary<T>` or an `ActiveVocabulary<T>`, tells
  whether the input is a cancel phrase.
- `Vocabulary::<Action>::derived()` wraps `Action::parse_command`, including any
  `#[commands(previous = "it")]` setting on a derived action, and
  `Action::CANCEL`.
- `CommandHandler::new(&CATALOG, vocabulary, callback)` starts with the vocabulary
  you pass in, whether derived, declared with `vocabulary!`, or handwritten.
- `CommandHandler::set_vocabulary(vocabulary)` replaces all command and exact
  cancel phrases from the next turn on. Wording from the old vocabulary can
  still qualify as a paraphrase of an active command at the chosen threshold.
- `CommandHandler::with_cancel(hook)` runs a `FnMut(Option<T>)` closure on each
  cancel, with the action of the dropped question. The conversation has already dropped
  its question, so the closure cleans up only state the firmware owns.
- `CommandHandler::new` and `CommandHandler::set_vocabulary` take
  `impl Into<ActiveVocabulary<T>>`, so they accept a `Vocabulary<T>` or a
  `RuntimeVocabulary<T>`.

The conversation keeps the remembered targets and any pending question across a switch,
because the memory belongs to the `Conversation` and not to the handler. A question
asked in English can be answered after the switch.

A handwritten `TurnHandler` can offer the same: store a `Vocabulary<T>`, or an
`ActiveVocabulary<T>` to hold either kind, and call its
`parse_turn` from `TurnHandler::parse`, passing the embedder and the minimum
that `parse` received, and its `cancels` from `TurnHandler::cancels`. Calling
`parse` instead recognizes exact commands only.

## Run-time vocabularies

A `RuntimeVocabulary<T>` owns phrases that the firmware received as strings. It
needs `T: NamedActions`, which `#[derive(TurnCommands)]` implements.

### Actions and fields

`NamedActions::ACTIONS` lists the actions that a run-time vocabulary can spell:
exactly the variants with at least one `#[command]`, in declaration order. Each
`ActionSpec` holds the variant name without `r#` and the names of its fields as
a pattern captures them. Names are compared case-sensitively, and they are the
contract with whatever sends the phrases: renaming a variant or a field breaks
the vocabularies written for the old name.

### Methods

- `RuntimeVocabulary::<Action>::new()` creates an empty vocabulary with the
  default limits.
- `RuntimeVocabulary::<Action>::with_limits(limits)` creates one with your
  `VocabularyLimits`.
- `insert_explicit(action, pattern)` adds a phrase that needs `{target}`.
- `insert_previous(action, phrase)` adds a phrase that refers to the previous
  target and has no `{target}`.
- `insert_cancel(phrase)` adds a [cancel phrase](#cancel-phrases).
- `parse(input)` extracts the command that spells all of the input.
- `parse_turn(input, embedder, min_similarity, query, &targets)` also ranks the phrases
  by meaning, as for a compiled vocabulary. Ranking allocates temporary buffers.
- `cancels(input)` tells whether the input is a cancel phrase.
- `len()`, `is_empty()`, `limits()`, and `bytes()` describe what it holds.
  Command phrases and cancel phrases are counted together.

An insertion that returns an error leaves the vocabulary unchanged. An empty
vocabulary is valid and recognizes nothing. `Clone` allocates like any other
collection and aborts when memory runs out, unlike insertion.

### Limits

`VocabularyLimits` holds `max_phrases` and `max_bytes`, which default to 256
phrases and 16 KiB (16,384 bytes). A phrase costs the byte length of the string
passed to the insertion, before normalization. Command phrases and cancel
phrases count against the same limits. The limits are checked first, so
an oversized phrase is refused without allocating. A phrase is read no further
than its ninth capture, where it is refused with `TooManyCaptures`.

`max_bytes` bounds phrase text, not heap use. Each stored phrase also costs
bookkeeping, and a short one can occupy a few hundred bytes, so `max_phrases` is
the limit that bounds the memory of a vocabulary.

### Errors

Insertion returns a `VocabularyError`, which implements `Display` and
`core::error::Error`.

| Variant            | Cause                                                         |
| ------------------ | ------------------------------------------------------------- |
| `UnknownAction`    | No action has this name                                       |
| `UnknownField`     | A `{name}` is neither a field of the action nor `{target}`    |
| `ReservedField`    | An action field is named `target` or `r#target`               |
| `DuplicateField`   | An action declares the same field name twice                  |
| `MissingField`     | A field of the action is not captured                         |
| `MissingTarget`    | An explicit phrase has no `{target}`                          |
| `TargetInPrevious` | A previous phrase has a `{target}`                            |
| `RepeatedCapture`  | A capture appears twice                                       |
| `AdjacentCaptures` | Two captures have no literal between them                     |
| `MalformedCapture` | A `{` has no matching `}`, or a capture is `{}`               |
| `UnmatchedBrace`   | A lone `}`; write `}}` for a literal brace                    |
| `EmptyPhrase`      | Nothing is left after normalization                           |
| `CaptureInCancel`  | A cancel phrase holds a capture or a brace                    |
| `TooManyCaptures`  | More than eight captures, or an action with over eight fields |
| `DuplicatePattern` | Equal to an earlier phrase ignoring ASCII case                |
| `TooLarge`         | The insertion would exceed a limit                            |
| `OutOfMemory`      | A memory reservation failed                                   |

The duplicate check spans every command phrase, across actions and clauses.
Cancel phrases are compared only with each other.

### Matching equivalence

A run-time vocabulary matches input like a `vocabulary!` vocabulary with the
same phrases: the same normalization, ASCII case folding, ambiguity refusal, and
`explicit` and `previous` selectors. Exact matching borrows the input. Field
conversion and handwritten action builders can allocate. Derived actions check typed
captures in pattern order and move the converted values into the first matching
action. Handwritten `NamedActions` implementations can override `accepts_field`
to reject an intermediate capture early. Its default accepts every capture and
leaves validation to `build`.
