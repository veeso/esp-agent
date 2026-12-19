//! Shared ranking for `esp-agent`: one query for every consumer that ranks candidates.
//!
//! This `no_std` crate with `alloc` sits above `esp-agent-model`. Text search,
//! label classification, and command turns each rank their own candidates, and each takes
//! the same [`Query`]. A query borrows the text of one request and carries three choices:
//!
//! - a [`Ranking`], which picks the signals: [`semantic`](Ranking::semantic) meaning by
//!   default, [`lexical`](Ranking::lexical) exact terms, a [`hybrid`](Ranking::hybrid) or
//!   [`reciprocal_rank`](Ranking::reciprocal_rank) fusion of both, and
//!   [`word_overlap`](Ranking::word_overlap) for command turns;
//! - a strict [`filter`](Query::filter) that removes candidates before a winner is chosen;
//! - a soft [`hint`](Query::hint) that orders the candidates that remain.
//!
//! Firmware builds a [`Ranking`] once and reuses it across features:
//!
//! ```rust,ignore
//! use esp_agent::ranking::{Query, Ranking};
//!
//! let hybrid = Ranking::hybrid(0.7);
//! let hits = corpus.search(Query::new(input).with_ranking(hybrid), 3)?;
//! let labels = classifier.classify(Query::new(input).with_ranking(hybrid), 2)?;
//! let decision = classifier.decide(Query::new(input), &policy)?;
//! let outcome = conversation.turn(Query::new(input).with_ranking(hybrid), 0.6, &mut handler)?;
//! ```
//!
//! A [`Ranking`] is a small `Copy` value. The limit of a request, the acceptance policy of a
//! decision, and the buffers a search reuses are not part of it.
//!
//! # Filters and hints
//!
//! A filter never lets a rejected candidate appear, and a rejected candidate never takes the
//! place of an eligible one. A hint only orders the eligible candidates: it cannot admit a
//! rejected candidate, and a consumer never lets a hint decide a match. Both are closures
//! over the candidate type of the consumer, stored without boxing, so they can capture
//! device state such as the revision of the board.
//!
//! # Configuration errors
//!
//! A ranking is validated before anything is scored, embedded, or changed, even for an empty
//! input and a limit of zero. A non-finite weight, a weight outside `0..=1`, a ranking that
//! needs postings the consumer does not have, and a ranking the consumer does not support each return
//! a distinct [`SearchError`]. They are never an empty result.
//!
//! This crate holds no chip configuration and depends on no chip crate.

#![no_std]
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

extern crate alloc;

mod fusion;
mod hybrid;
mod index;
mod lexical;
mod packed_lexical;
mod query;
mod ranking;

#[doc(inline)]
pub use hybrid::HybridIndex;
#[doc(inline)]
pub use index::{Component, Hit, Index};
#[doc(inline)]
pub use lexical::{LexicalConfig, LexicalIndex, LexicalScratch};
#[doc(inline)]
pub use query::{CandidateFamily, Predicate, Query, QueryParts, Unset};
#[doc(inline)]
pub use ranking::{FusionConfig, Ranking, SearchError, SearchStrategy};

/// Building blocks that the consumer crates of `esp-agent` share. Not part of the public API.
#[doc(hidden)]
pub mod _private {
    pub use crate::fusion::{
        Ranked, Ties, best_rows, rank_rows, rank_semantic_groups, search_into,
    };
    pub use crate::index::Rows;
    pub use crate::lexical::{LexicalFingerprint, LexicalSource, PackedLexicalTooLarge, tokens};
    pub use crate::packed_lexical::{InvalidLexicalSection, PackedLexicalIndex};
}
