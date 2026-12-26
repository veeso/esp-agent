# Ranking

Text search, label classification, and command turns rank candidates the same
way. They take one `Query`: the text of a request, a `Ranking` that picks the
signals, a strict `filter`, and a soft `hint`. A firmware that learns how to
rank in one place can reuse the choice in the other two.

Ranking is behind the `ranking` [feature flag](crates.md#feature-flags) of
`esp-agent`. The `search`, `classifier`, and `turns` features enable it, so a
firmware that uses any of them already has the `esp_agent::ranking` module.
`Query` and `Ranking` are also exported at the crate root. The module has no
constructor of its own, because it holds only the types that the
components and the queries use.
Enable `int8` for the µSEM model used below.

```toml
[dependencies]
esp-agent = { version = "0.10", features = ["int8"] }
```

## One query for every request

A `Query` borrows the text of one request. It is built once and consumed by the
call that ranks it. Each consumer decides what a candidate is: the payload of a
stored text for a `Corpus`, the label of a classifier, and a
`CommandCandidate` for a turn.

```rust
use esp_agent::search::Corpus;
use esp_agent::{Embedder, Model, Query, Ranking, model};

static USEM: Model = model!("model", encoding = "int8-row");
let embedder = Embedder::new(USEM);
{{#include ../../crates/esp-agent/tests/default_model.rs:hybrid_lookup}}
```

The query asks for `Ranking::hybrid(0.7)`, rejects the payload `43`, and
prefers the payload `42`. The same query shape works on every consumer:

```rust
let hybrid = Ranking::hybrid(0.7);
let hits = corpus.search(Query::new(input).with_ranking(hybrid), 3)?;
let labels = classifier.classify(Query::new(input).with_ranking(hybrid), 2)?;
let decision = classifier.decide(Query::new(input), &policy)?;
let outcome = conversation.turn(Query::new(input).with_ranking(hybrid), 0.6, &mut handler)?;
```

A `Ranking` is a small `Copy` value, so firmware can keep one per use. The limit
of a request, the acceptance policy of a decision, and the buffers a search
reuses are not part of it.

## The rankings

| Ranking                       | Ranks by                                                    | Needs a lexical index | Fits                                                  |
| ----------------------------- | ----------------------------------------------------------- | --------------------- | ----------------------------------------------------- |
| `Ranking::semantic()`         | cosine similarity of the embeddings, the default            | no                    | paraphrases and free text                             |
| `Ranking::lexical()`          | BM25 score of the terms the query shares with the text      | yes                   | codes, numbers, and units that must match exactly     |
| `Ranking::hybrid(weight)`     | weighted sum of cosine and normalized BM25                  | yes                   | the usual choice when texts hold codes and sentences  |
| `Ranking::reciprocal_rank(k)` | `1 / (k + rank)` summed over the semantic and lexical lists | yes                   | scores that share no common scale                     |
| `Ranking::word_overlap()`     | words shared with a command phrase, then cosine             | no                    | command turns that must keep the words the user wrote |

Start with `hybrid(0.7)` and `reciprocal_rank(60)`. The weight of a hybrid
ranking must be finite and between 0 and 1.

Lexical ranking uses BM25 alone. Text search and classification skip query
embedding. A command turn still embeds the cleaned intent to check the cosine
similarity of the winning phrase before accepting it.

A lexical index holds BM25 postings of the candidate texts. Build it where the
candidates are stored: `Corpus::with_lexical_index`,
`SemanticClassifier::with_lexical_index`, and
`CommandHandler::with_lexical_index`. Each consumer can serve any ranking
between turns or requests without rebuilding the postings.

`Ranking::word_overlap()` requires command phrase literals. Exact-only
vocabularies, `Corpus`, and `SemanticClassifier::classify` return
`SearchError::UnsupportedRanking` for it.

## Filters versus hints

A filter is strict. A rejected candidate never appears in the ranked results
or takes the place of an eligible one. When nothing passes, there are no
ranked results.

A hint is soft. It orders the eligible candidates, hinted first, then by score.
It cannot admit a rejected candidate. Command turns and `decide` never let a
hint pick the winner: a hint orders equal evidence only.

In command turns, filters and hints apply only to fallback ranking. Exact
commands bypass both predicates.

Both are closures over the candidate type. They are stored without boxing, so
they can capture device state such as the revision of the board.

Rust infers the candidate type from the consumer. When a helper builds a
corpus or classifier query before the consumer is known, name the type with
`Query::<u16>::new(input)`, for example.

## Configuration errors

Search, classification with `classify`, and turns validate the ranking before
they embed, score, or change anything, even for empty input or a limit of zero.
They return `SearchError` for invalid configurations in the following order.

| Error                                 | Cause                                                                                               |
| ------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `SearchError::InvalidWeight`          | a weight that is not a finite number between 0 and 1                                                |
| `SearchError::UnsupportedRanking`     | `word_overlap` on a consumer that cannot rank by it                                                 |
| `SearchError::MissingLexicalIndex`    | a lexical or hybrid ranking on a consumer without postings                                          |
| `SearchError::MismatchedLexicalIndex` | postings with the wrong row count or, for turns, different ordered texts from the active vocabulary |

`SemanticClassifier::decide` validates the `MatchPolicy` first, then returns
`PolicyError::IncompatibleRanking` for any ranking other than semantic.

## What each consumer reports

A `Corpus` returns a `TextHit` for each entry: the `score`, its position, the
text, and the payload. A semantic search reports the cosine similarity. A
lexical search reports the BM25 score. A hybrid search reports the fused score,
and the `semantic` and `lexical` fields give the rank and score that each branch
gave the entry.

A `SemanticClassifier` returns a `RankedLabel` for each label with the best score
among its examples and the index of that example. The `lexical` field gives the
BM25 score and rank for lexical and hybrid queries when the lexical branch keeps
the winning example. The `semantic` field gives the cosine score and rank for
hybrid queries when the semantic branch keeps that example.

A `Conversation` runs a turn and returns a `TurnOutcome`. The score of a command
phrase is internal: a turn dispatches a command or declines the line.

## Deciding on a ranking

`SemanticClassifier::decide` applies a `MatchPolicy`: it matches one label,
asks which of several close labels was meant, or rejects the request. A
`MatchPolicy` is calibrated on cosine similarity. It therefore decides on the
semantic ranking only, and `decide` returns `PolicyError::IncompatibleRanking`
for any other ranking. Rank with a hybrid query through `classify`, then apply
your own threshold to the labels it returns.

## Hybrid ranking does not understand opposites

Hybrid ranking finds the phrase that shares the words and the meaning of a
line. It does not know that "on" and "off" are opposites. For "switch the
lights off", the phrases "switch the lights on" and "turn off the lights" tie on
BM25 at 1.058, and the weighted score still favors the wrong one, 0.965
against 0.855.

The firmware knows its own words, so it states the rule. A turn filter sees the
cleaned words of the line, without the target, and the literal words of each
phrase. This filter keeps a phrase only when it agrees with the cue the user
wrote.

```rust
{{#include ../../crates/esp-agent-turns/tests/ranked_turns.rs:lamp_filter}}
```

With the filter, the turn dispatches `Off`:

```rust
{{#include ../../crates/esp-agent-turns/tests/ranked_turns.rs:lamp_turn}}
```

A line with both cues, such as "switch the lights on and off", matches no
phrase, so the turn declines it. With neither cue present, the filter keeps
every phrase eligible and the query uses its selected ranking. See
[Turns](turns.md#rank-with-a-query) for how a turn ranks and binds the phrases.
