# Turns

A turn handles one line of conversation and can run a command. Call
`Conversation::turn` with the line and a `TurnHandler` supplied by your firmware.

Turns are behind the `turns` [feature flag](crates.md#feature-flags) of
`esp-agent`. Enable `int8` for the µSEM model used below.

```toml
[dependencies]
esp-agent = { version = "0.9", features = ["int8", "turns"] }
```

A firmware that only recognizes commands, like the
[home assistant](#example-with-the-home-assistant), can leave search out:

```toml
[dependencies]
esp-agent = { version = "0.9", default-features = false, features = ["int8", "turns"] }
```

## What it is good for

Use turns to control devices from serial text or from text produced by a
speech recognizer. The conversation can ask which device the user means and let them
say “it” in a follow-up. The command and its context are handled on the chip.

## Who decides what

The conversation handles the order of events in a turn and keeps its memory.
Your handler decides what the input means and how to act on it. The conversation
passes `parse` the original input, its embedder, the minimum similarity of
the turn, and the `TurnQuery` that carries the ranking of the turn. `parse` validates the original input, including every argument,
before returning a command. A conversation needs no stored texts: a turn
only ranks the phrases of the handler's vocabulary, and `Corpus::search`
searches stored texts separately.

## Matching by meaning

`Conversation::turn(Query::new(input), min_similarity, &mut handler)` takes the
text in a [`Query`](ranking.md) and the lowest similarity
at which a line is accepted as a command. It returns `Result<TurnOutcome, SearchError>`:
a ranking that cannot run is an error, and a dispatch error is still the
`TurnOutcome::Failed` outcome. The minimum is a cosine similarity
and it is inclusive. It must be finite and within `0.0..=1.0`. Any other value
recognizes no command, so the line is handled as the answer to a pending
question, or is `Unrecognized`.

- A line that one phrase spells whole scores `1.0` and is that command. A
  minimum of `1.0` requires a unique exact match. A line that two phrases spell
  is declined.
- Any other line is compared with the words of every declared phrase. The words
  of a target that your catalog knows are set aside first. The ranking of the
  query decides which phrase wins: `Ranking::semantic()` picks the phrase closest
  in meaning, and `Ranking::word_overlap()` picks the phrase that shares the most words with
  the line, with meaning deciding between phrases that share as many.
  A [lexical or hybrid](#rank-with-a-query) ranking adds the exact words of the
  phrases. A winner at or above the minimum reads
  its target and values from the original line. A device name can include punctuation.
  For example, “James'” selects the device with the apostrophe even when “James” is also in the catalog.
  A name in matching quotes or brackets selects the device inside them, unless the
  catalog contains the name as written. A line such as `Luna or “Sole”` names two
  devices and is declined.
- A winner whose target or values are missing, invalid, or ambiguous does not
  dispatch. A weaker phrase is never tried instead. “Set the floor lamp to
  150%” is not a command for a `Percent` that stops at 100, and a line with two
  percentages is declined. The wording outside the target and values must also meet
  the similarity threshold for a winning phrase. Between a value and the next capture or the end of
  the phrase, write all literal words in their declared order, including connecting words.
  For example, `dim {level} percent on {target}` accepts “dim 75 percent on Luna”.
  Add `dim {level} percent for {target}` as an alias to accept “dim 75 percent for Luna” too.
  A different unit, such as “75 volts”, or an extra
  value, as in “75% or 1e2%”, declines the command. This includes conflicting values on
  opposite sides of a device name and malformed percentages such as “invalid%! or 75%”.
  Numbers written in the
  phrase itself, such as the 2 in “preset 2 {target}”, must be present. A pattern such as
  `{low}-{high}` reads both values from “10-20”, and `{target}:{level}%`
  reads a device and level from “Luna:75%”. A field prefix starts a word unless
  it joins two captures. For example, `${amount}` accepts “$75” for an unsigned
  amount and declines “-$75”. Command words attached to a
  capture still count when ranking, as in “please hello:Luna” for `hello:{target}`.
- Phrases of one action, such as “turn on {target}” and “turn {target} on”,
  agree. Once an action wins, any of its phrases can read the values, so
  “dim {target} to {level}%” can read a line that “dim {target} to {level} percent”
  cannot. If any alias admits conflicting values, the turn is declined.
  Phrases of different actions that share the best score decline the
  line, and so does a cancel phrase that scores best, such as “cancel it”.
- While a clarification is pending, only a line that spells a command whole can
  replace it. Anything else is a reply, so “no, the floor lamp” repeats the
  question instead of running a command.
- Spelling checks apply to command wording. A captured name such as “Bill”
  keeps its spelling even when the vocabulary contains “bell” and “ball”.
  A word in a command or cancel phrase keeps its spelling. A word typed with
  one wrong, missing, extra or swapped letter is corrected if it matches
  exactly one word from eligible phrases after that edit. Both the whole input token
  and the vocabulary word must consist of at least four ASCII letters. For
  example, “hellp” can match “hello”, while the comma in “hellp,” prevents correction.
- Before ranking, a line that the conversation does not understand is corrected with the
  fewest changed letters that make it a command, a cancel phrase, or the answer to
  a pending question. “Tuna no the lamp” is “turn on the lamp”, “turn ti off” is
  “turn it off”, and “flour lamp” answers “Which lamp?”. Words are corrected only
  toward the words of your vocabulary and device names. Words with a digit and
  words that the vocabulary knows stay as written.
- Nothing is corrected when two readings need as many changes, as in “turn of the
  lamp”, when the line has more than one mistake for every three letters, or when
  the minimum is `1.0`.

```rust
{{#include ../../crates/esp-agent/tests/home_assistant.rs:paraphrases}}
```

The right minimum depends on your model, your language, and how many commands
compete. A higher minimum rejects more prompts that are not commands, such as
“what is the weather”, and also more paraphrases. Try the lines your users say,
and the lines that must not run anything, with your embedding model. The example
firmware uses `0.20` with µSEM-500K-en. Phrases that mean nearly the same, such as
“turn on” and “turn off”, score close to each other, so declare both commands
and let the winner decide instead of raising the minimum.

What meaning matching cannot do:

- “Don't turn on the desk lamp” and “is the desk lamp off?” can score close to
  “turn on the desk lamp”. A similarity threshold cannot reliably detect negation
  or questions. For actions that must never run by mistake, pass `1.0` for that
  turn to require exact matching, or ask the user to confirm.
- A minimum of `0.0` admits any nonnegative score. The line still needs a
  winning command with a valid target and values.
- A word that the model does not know carries no meaning, but a word that it
  knows carries some, even when the user meant something else.
- Values are read in the order the phrase writes them, and a name or a text
  value is read only when the line has one reading of it. Ranking considers lines
  of up to 32 words and values of up to six words. To bound work on the device,
  the target scan keeps up to 64 starts and 64 ends, including declared separators
  inside words. If the separators exceed that limit and the query has a filter,
  the parser tries spans at word boundaries and declared separators one at a time.
  It checks the filter against the cleaned intent before an attached span reaches
  the catalog. This scan accepts up to 4,096 input bytes, considers up to 4,096
  span hypotheses, and makes up to 4,096 catalog lookups. The parser declines a
  turn when the target is ambiguous, the target search exceeds its limits, or
  value binding reaches 1,024 candidate ranges across the winning action’s phrases.
- When a turn qualifies for ranking, the parser embeds each eligible phrase on
  demand. Semantic ranking and word overlap keep only the current best phrases
  and their ties during scoring. Lexical and hybrid ranking retain row scores,
  using working memory that grows with the number of phrases.

## Rank with a query

The `Query` of a turn picks how phrases compete. The default ranks by meaning.
To let exact words count too, build the postings of the vocabulary once with
`CommandHandler::with_lexical_index`, then choose a lexical or hybrid
[ranking](ranking.md#the-rankings) on any turn. Switching the ranking between
turns never rebuilds the postings.

A turn gives the `filter` and the `hint` of the query a `CommandCandidate` for
every phrase: the cleaned `intent` of the line, without the target and with
spelling corrected, the literal words of the `phrase`, and whether the phrase
names a `target`. `intent_contains` and `phrase_contains` test a whole word,
using Unicode case folding. Words are runs of alphanumeric characters and
underscores. Punctuation such as parentheses and commas separates words, so both
`(off)` and `off,` contain `off`.

A handwritten fallback parser can build the same view with
`CommandCandidate::new(intent, phrase, has_target)` and pass it to
`TurnQuery::accepts` and `TurnQuery::prefers`.

- A filter removes phrases before they compete. Cancel phrases are never
  filtered, so a cancel phrase can still win and decline the line.
- For spelling corrections during ranking, a command phrase must pass the filter
  to suggest a replacement. Each suggestion is tested in the cleaned intent
  with that replacement in place and the other words as typed. The filter
  also sees the intent with all accepted replacements in place during ranking.
- When a phrase's literals mark a target boundary within a word, the phrase
  must pass the filter on the cleaned intent with that target removed.
- A hint orders equal evidence only. It orders the aliases tried for binding and
  it never selects an action.
- Winners are the phrases that tie for the best score. The turn declines the
  line when a cancel phrase is among them, when they hold different actions or
  target modes, or when none reads the line closely enough. The minimum
  similarity applies to a lexical winner too, and a weaker phrase is never tried.
- Binding checks only eligible aliases of the winning action and target mode.
- After the target and values are bound and removed, the filter and the
  similarity are checked again on the remaining words. At least one winning alias
  must pass both checks before and after.

Hybrid ranking alone does not understand opposites, so a line that says "off"
can rank a phrase that says "on". The filter states the rule with the firmware's
own words. The [ranking guide](ranking.md#hybrid-ranking-does-not-understand-opposites)
shows a filter for "on" and "off" in a lamp vocabulary.

`try_set_vocabulary` replaces the vocabulary of an indexed handler. It builds
the new postings first, swaps both together only on success, and returns
`VocabularyError::OutOfMemory` while keeping the previous pair. The
conversation memory survives both outcomes. Use the infallible
`set_vocabulary` on an unindexed handler.
`build_lexical_index` on a `Vocabulary`, a `RuntimeVocabulary`, or an
`ActiveVocabulary` builds postings with one row for each command phrase, in
phrase order, and one for each cancel phrase. A lexical or hybrid turn rejects
postings whose ordered rows differ from the active vocabulary's rows.

## The handler

- `cancels` tells whether the input is a [cancel phrase](#cancel-phrases). The
  conversation asks before `parse`, and the default accepts nothing.
- `on_cancel` is an optional place to clean up firmware state after a cancel.
- `check_ranking` validates the ranking of the query before the conversation
  changes anything. The default accepts semantic ranking. A handwritten handler
  that delegates to a vocabulary with command phrase literals overrides
  `check_ranking` to accept word overlap. A handler with postings for its active
  vocabulary can also accept lexical and hybrid rankings.
- `parse` extracts a `Command` with an action and a `TargetSelector`, given the
  embedder, the minimum similarity, and the `TurnQuery` of the turn. It returns
  `Err` for a ranking that cannot run.
  `Explicit` carries a device name, alias, or group. `Previous` refers to
  the target of the last successful command, as in “dim it”.
- `resolve_targets` looks up an explicit selector in your device catalog.
  Each device has a stable ID of the type that your handler names in its
  associated type `Target`, such as an enum. `TargetMatch::Resolved` names the
  devices that act together, `Ambiguous` offers alternatives for the user to
  choose from, and `Missing` indicates that the selector matched no device.
- `visit_words` lists the words that typing mistakes are corrected toward. Delegate
  to the `visit_words` methods of your vocabulary and catalog. The default lists
  none, which turns the correction off. The conversation can call `parse` several times in
  one turn, so `parse` must not change any state.
- `names_target` tells whether a selector names a target exactly, which decides
  whether a line is understood or has typing mistakes to correct. The default
  accepts what `resolve_targets` does not report as `Missing`. A handler that
  also resolves descriptions by meaning answers `false` for a selector that only
  the meaning resolves, so that a misspelled name is corrected first.
- `target_available` is an optional check before offering members of a
  remembered group, matching a clarification reply, or acting on the single
  remembered target of a follow-up such as “turn it off”. The default keeps every
  choice. If your catalog changes, return `false` for missing devices. When no
  choices remain, or the remembered target is missing, the conversation returns
  `NeedTarget` without keeping a pending question.
- `matches_target_name` checks for a canonical name among the available choices.
  It is optional. When any canonical name matches, only those matches count.
- `matches_target` checks whether a clarification reply identifies a device
  in the choices offered when no canonical name matches. Exactly one match is
  needed to continue.
- `dispatch` runs the action once on the resolved targets. It checks that
  every target ID still belongs to the catalog and returns a result or error.

## Outcomes

`Conversation::turn` returns `Result<TurnOutcome<_, _, _>, SearchError>`. Handle
ranking configuration errors in `Err`. Use the outcome in `Ok` to respond.

| Outcome        | Meaning                                                           |
| -------------- | ----------------------------------------------------------------- |
| `Executed`     | The handler ran the action successfully and returned its result.  |
| `Failed`       | The handler returned an error while running the action.           |
| `Clarify`      | Ask the user to choose one of the returned targets.               |
| `NeedTarget`   | Ask for a complete command with a more specific target.           |
| `Unrecognized` | The input did not parse as a command, and no question is pending. |
| `Cancelled`    | The user said a cancel phrase. Any question is already dropped.   |

## Conversation memory

Call `agent.conversation_builder().context(n).build()` to keep up to `n`
choices for a pending question and up to `n` targets from the last successful
command. `Conversation::builder` is the direct constructor of the builder. The
default is zero, which is what `agent.conversation()` and `Conversation::new`
create. With memory set to zero, explicit commands still work.

A successful dispatch replaces the remembered targets or clears them if the
whole list exceeds `n`. A failed dispatch preserves the previous targets.
“It” resolves directly when one target is remembered. If a group is remembered,
the conversation asks the user to choose from members that are still available. If no
members remain or no targets are remembered, it requests a new command with a
more specific target (`NeedTarget`).

A conversation can be cloned when its action type is `Clone`, and each clone
keeps an independent memory.

## Cancel and forget

Call `conversation.cancel()` to drop a pending clarification without any user input,
for example after a timeout or a button press. It returns whether a question
was pending, and keeps the remembered targets so “it” still works.

```rust
{{#include ../../crates/esp-agent-turns/tests/smart_home_context.rs:cancel}}
```

Call `conversation.forget()` to drop the question and the remembered targets, for
example when a new person starts talking to the device. The context limit
stays as configured.

```rust
{{#include ../../crates/esp-agent-turns/tests/smart_home_context.rs:forget}}
```

Neither call reaches your handler. A question that your firmware owns, such as
the [brightness question](#a-question-that-the-firmware-owns), is yours to
clear.

The home assistant firmware cancels both questions when you submit an empty
line:

```text
> Dim the lamp
Which lamp, the desk lamp or the floor lamp?
>
Okay, never mind.
> The desk one
Sorry, I did not understand. Try "Turn on the lamp".
```

### Cancel phrases

A user can also end a question by saying so. Declare the phrases next to the
commands:

```rust
{{#include ../../crates/esp-agent-turns/tests/vocabulary.rs:actions}}
```

When the input is one of them, the conversation drops any pending question, keeps the
remembered targets, and dispatches nothing. It then calls `on_cancel` with the
action of the dropped question, or `None`, and returns `Cancelled`, even when no
question was pending. A cancel phrase wins over a command with the same text.

> **Note:** the conversation has already dropped its question when `on_cancel` runs. Do
> not call `Conversation::cancel` or `Conversation::forget` from the hook or when you handle
> `Cancelled`: `forget` would also drop the remembered targets. Clean up only
> state that your firmware owns.

The home assistant firmware uses `on_cancel` to drop its
[brightness question](#a-question-that-the-firmware-owns), as its
[handler](#example-with-the-home-assistant) shows.

```text
> Dim the lamp
Which lamp, the desk lamp or the floor lamp?
> Never mind
Okay, never mind.
> Dim desk lamp
To what brightness?
> Cancel
Okay, never mind.
```

With the generated `CommandHandler`, pass a closure to `with_cancel` instead of
writing `on_cancel`.

## Declare the vocabulary instead

You do not need to write the handler by hand. `targets!` declares the devices
and the phrases that name them, and `#[derive(TurnCommands)]` declares the
commands on your action enum. The target type is yours: an integer, an enum, or
any type that is `Copy + Eq`, and the catalogs live in
`esp_agent::entity_resolution`. The [turn macros reference](reference/turn-macros.md#targets)
shows a static catalog declared with `targets!`. To switch the command language
at run time, see [Switching languages](languages.md). The
[discovered devices example](#example-with-discovered-devices) builds the catalog
at run time and switches language during a conversation.

## Example with the home assistant

The `home-assistant` firmware controls two simulated lamps. It builds an
`EntityCatalog` at run time and uses an `EntityResolver` to resolve references to
the lamps. It declares commands for turning a lamp on and off and setting its
brightness, and understands paraphrases of those commands. For “Dim the lamp”,
the firmware constructs `BeginDim` directly.

```rust
{{#include ../../examples/home-assistant/src/home.rs:examples}}
```

The firmware builds the conversation from the model's embedder and gives it
room for two targets.

```rust
{{#include ../../examples/home-assistant/src/main.rs:agent_setup}}
```

The catalog lists the lamps with their aliases and descriptions. “Lamp” is
ambiguous and “living room lights” is a group containing both lamps. The
firmware gives its handler an `EntityResolver` over this catalog, so “Turn on
the lamp by the couch” switches on the floor lamp by meaning. See
[Resolving Entities](entity-resolution.md).

```rust
{{#include ../../examples/home-assistant/src/home.rs:catalog}}
```

The handler forwards parsing and lookups to the resolver. Its spelling checks
include declared aliases, so a command typo such as `dmi desk one` still asks
for the brightness of the desk lamp. It also keeps one firmware-owned
question, described below.

```rust
{{#include ../../examples/home-assistant/src/home.rs:handler}}
```

From the repository root, flash the example with the command for your board.

```sh
just run_s3 home-assistant
# ESP32-S31, ESP32-C5, ESP32-C6, ESP32-P4, ESP32, ESP32-S2, ESP32-C2, ESP32-C3, ESP32-C61, or ESP32-H2
just run_s31 home-assistant
just run_c5 home-assistant
just run_c6 home-assistant
just run_p4 home-assistant
just run_esp32 home-assistant
just run_s2 home-assistant
just run_c2 home-assistant
just run_c3 home-assistant
just run_c61 home-assistant
just run_h2 home-assistant
```

Try these commands in the serial monitor. The conversation asks which lamp, and “it”
refers to the last lamp that a command acted on.

```text
> Dim the lamp to 37%
Which lamp, the desk lamp or the floor lamp?
> The desk one
The desk lamp is at 37 percent.
> Turn it on
The desk lamp is on.
> Turn on the living room lights
The living room lights are on.
> Dim it to 12%
Which lamp, the desk lamp or the floor lamp?
> Floor
The floor lamp is at 12 percent.
```

## A question that the firmware owns

The conversation asks which target a command means. It cannot know that a command is
missing a value, so your firmware asks for that. “Dim the lamp” is a short
command that the firmware turns into the unannotated `BeginDim` action. The
whole selector can be a name, alias, or description, as in “Dim desk” or “Dim
the lamp by the couch”. The parser checks that the whole selector names a lamp
before accepting the short command and reuses any semantic match for that
selector within the turn. Dispatching `BeginDim` records the resolved lamp and
returns a prompt. It changes no hardware.

```rust
{{#include ../../examples/home-assistant/src/home.rs:brightness_followup}}
```

The conversation looks like this. An invalid value repeats the question.

```text
> Dim the lamp
Which lamp, the desk lamp or the floor lamp?
> The desk one
To what brightness?
> 150 percent
To what brightness?
> 37 percent
The desk lamp is at 37 percent.
```

The firmware keeps this state next to its devices, one value for each
conversation, and the question is independent of the memory limit of the `Conversation`. A
new command abandons it, even a paraphrase such as “Put the floor lamp on”, a
command that needs a clarification, or one that names an unknown lamp. A
malformed command such as “Dim the floor lamp to 150%” abandons it too, so a
later “37 percent” cannot revive the old question. The firmware also rejects
commands with separate clauses or explicit rejections, such as “Turn on the
desk lamp? No” or “Turn on the lamp next to the couch, no thanks”. It rejects
undeclared lists of targets; to switch both lamps at once, say “Turn on the
living room lights”. The firmware clears the question after the turn, because
`parse` must not change any state.

A unique exact command skips command-ranking embeddings, but the entity resolver
can still embed a non-exact target, such as “the lamp by the couch”. When a line
qualifies for semantic command matching, the parser embeds the query and candidate
phrases and can embed the query again after binding the fields. If the serial
line is too long, the firmware asks for a shorter command. If the retained line starts with
“dim”, “turn”, “switch”, “trun”, “shut”, or “set”, it drops the brightness
question. Other truncated input leaves the question open.

```text
> Dim the lamp to 37%
Which lamp, the desk lamp or the floor lamp?
> Dim desk lamp
To what brightness?
> Turn on the floor lamp
The floor lamp is on.
> 37 percent
Sorry, I did not understand. Try "Turn on the lamp".
```

A group has no single brightness question, so “Dim the living room lights”
replies that you must name one lamp. A complete command still works on a group.

The same walkthrough runs on your computer with `just test` in the
[home assistant integration test][home-assistant-test].

[home-assistant-test]: https://github.com/veeso/esp-agent/blob/main/crates/esp-agent/tests/home_assistant.rs

## Example with discovered devices

Firmware often learns its devices from a coordinator, such as a hub or a home
server, and lets the user pick the language of the commands. This example
follows one lamp, “Luna” with ID 42, through discovery, an English command, a
switch to Italian, and an Italian follow-up. It uses simulated coordinator data,
so it runs on your computer. From the repository root, run:

```sh
just test '--test discovered_devices'
```

The Rust blocks below are excerpts from the
[discovered devices test][discovered-test].

### Fill the catalog from discovery

The coordinator reports each device with a stable ID and a name. `target!`
turns one report into a catalog entry, and the name is what the user says in
every language.

```rust
{{#include ../../crates/esp-agent-turns/tests/discovered_devices.rs:discovery}}
```

### Configure the command phrases

The action enum declares the English phrases:

```rust
{{#include ../../crates/esp-agent-turns/tests/discovered_devices.rs:actions}}
```

The other languages are a map of run-time vocabularies. Add a language or
change a phrase here. [Switching languages](languages.md) explains the rules.

```rust
{{#include ../../crates/esp-agent-turns/tests/discovered_devices.rs:languages}}
```

A parser written by hand can accept phrases that no pattern spells. This one
adds “lights out” to English and returns `TargetSelector::Previous`, so the
conversation turns off the lamp of the last command. Wrap it with `Vocabulary::new`.

```rust
{{#include ../../crates/esp-agent-turns/tests/discovered_devices.rs:handwritten}}
```

### Act and reply

The dispatch callback receives the IDs the conversation resolved. It is where firmware
sends the command to the real device.

```rust
{{#include ../../crates/esp-agent-turns/tests/discovered_devices.rs:dispatch}}
```

The library returns a `TurnOutcome` and never writes text. Your firmware turns
the outcome into a reply, so edit `reply` to change or translate what the user
reads. It looks device names up in the catalog by ID.

```rust
{{#include ../../crates/esp-agent-turns/tests/discovered_devices.rs:replies}}
```

### The conversation

The firmware starts in English and switches to Italian between turns. The conversation
remembers Luna across the switch, so “Spegnila” acts on device 42, and each
assertion checks the ID that the callback received. The conversation comes from the agent
of the firmware:

```rust
use esp_agent::{Agent, Model, model};

static MODEL: Model = model!("model", encoding = "int8-row");
static AGENT: Agent = Agent::new(MODEL);

let mut conversation = AGENT.conversation_builder().context(1).build();
```

The excerpt continues with the catalog, the handler, and the turns.

```rust
{{#include ../../crates/esp-agent-turns/tests/discovered_devices.rs:walkthrough}}
```

```text
Coordinator supplies device 42 named Luna.
> Turn on Luna
Luna is on.
The device language changes to Italian.
> Spegnila
Luna è spenta.
```

[discovered-test]: https://github.com/veeso/esp-agent/blob/main/crates/esp-agent-turns/tests/discovered_devices.rs
