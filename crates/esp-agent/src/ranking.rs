//! One query that ranks candidates for every feature. Re-exports [`esp-agent-ranking`](esp_agent_ranking).
//!
//! This module needs the `ranking` feature, which the `search`, `classifier`, and `turns`
//! features enable. It adds no search, classification, or turn on its own: it holds the
//! [`Query`] that those features take, so enabling `ranking` alone gives firmware the query
//! and the [`Ranking`] to rank its own candidates.
//!
//! The [`Query`] and the [`Ranking`] are also exported at the crate root. This module has no
//! factory method on the [`Agent`](crate::Agent), because it holds only types that the
//! components and the queries use.
//!
//! # One query per request
//!
//! A [`Query`] borrows the text of one request and carries a [`Ranking`], a filter, and a hint.
//! A [`Ranking`] is a `Copy` value that defaults to [`Ranking::semantic`], so firmware builds it
//! once and reuses it across features:
//!
//! ```rust,ignore
//! use esp_agent::ranking::{Query, Ranking};
//!
//! let hybrid = Ranking::hybrid(0.7);
//! let hits = corpus.search(Query::new(input).with_ranking(hybrid), 3)?;
//! let labels = classifier.classify(Query::new(input).with_ranking(hybrid), 2)?;
//! let outcome = conversation.turn(Query::new(input).with_ranking(hybrid), 0.6, &mut handler)?;
//! ```
//!
//! # Choosing a ranking
//!
//! [`Ranking::semantic`] ranks by cosine similarity and needs nothing more. [`Ranking::lexical`],
//! [`Ranking::hybrid`], and [`Ranking::reciprocal_rank`] also read BM25 postings, so they need a
//! consumer built with a lexical index. [`Ranking::word_overlap`] ranks command phrases by shared
//! words and is supported by turns only. A consumer that cannot run the ranking returns a
//! [`SearchError`] instead of an empty result.
//!
//! # Filters and hints
//!
//! A filter removes candidates before a winner is chosen. A hint orders the candidates that remain
//! and never admits a rejected one:
//!
//! ```rust,ignore
//! use esp_agent::ranking::{Query, Ranking};
//!
//! let query = Query::new("Motor error E42")
//!     .with_ranking(Ranking::hybrid(0.7))
//!     .filter(|code: &u16| *code != 43)
//!     .hint(|code| *code == 42);
//! let hits = corpus.search(query, 3)?;
//! ```

#[doc(inline)]
pub use esp_agent_ranking::{
    CandidateFamily, Component, FusionConfig, Hit, HybridIndex, Index, LexicalConfig, LexicalIndex,
    LexicalScratch, Predicate, Query, QueryParts, Ranking, SearchError, SearchStrategy, Unset,
};
