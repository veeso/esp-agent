//! The query that [`Agent::search`](crate::Agent::search) takes.

use alloc::vec::Vec;
use core::fmt;

use esp_agent_model::Scratch;

use crate::index::Hit;
use crate::lexical::LexicalScratch;

/// How a [`SearchQuery`] ranks the stored texts.
///
/// [`Semantic`](Self::Semantic) is the default and ranks by cosine similarity alone.
/// [`Lexical`](Self::Lexical) and [`Hybrid`](Self::Hybrid) need a store built with
/// [`Knowledge::with_lexical_index`](crate::Knowledge::with_lexical_index), or the search
/// returns [`SearchError::MissingLexicalIndex`].
///
/// A lexical or hybrid search keeps at most `max(top_k, candidates)` candidates per
/// branch, never more than the number of stored entries, where `candidates` is the
/// [`LexicalConfig::candidates`](crate::LexicalConfig::candidates) of the store. The
/// semantic branch keeps the best entries whose cosine similarity is above zero, and the
/// lexical branch keeps the best entries whose BM25 score is above zero. Both branches
/// only see the entries the filter accepts. Only entries in at least one pool can be hits.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum SearchStrategy {
    /// Rank by cosine similarity between the meaning of the query and of the texts.
    #[default]
    Semantic,
    /// Rank by the BM25 score of the exact terms the query shares with the texts.
    ///
    /// The query is not embedded. Hits carry the BM25 score and a
    /// [`lexical`](crate::Hit::lexical) component.
    Lexical,
    /// Fuse the semantic and the lexical candidates with the given [`FusionConfig`].
    ///
    /// Hits carry the fused score and the rank and score of each branch that kept them.
    Hybrid(FusionConfig),
}

/// How a hybrid search fuses its semantic and lexical candidates.
///
/// An entry that a branch did not keep counts as absent from that branch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FusionConfig {
    /// Adds the cosine similarity, weighted by `semantic_weight`, to the BM25 score divided
    /// by the best BM25 score among the lexical candidates, weighted by `1 - semantic_weight`.
    ///
    /// The weight must be finite and between 0 and 1, or the search returns
    /// [`SearchError::InvalidWeight`].
    Weighted {
        /// The share of the semantic branch in the fused score.
        semantic_weight: f32,
    },
    /// Adds `1 / (k + rank)` for every branch that kept the entry, with ranks starting at one.
    ///
    /// Ranks need no common scale, so this suits scores that are not comparable.
    ReciprocalRank {
        /// The rank offset; larger values flatten the gap between neighboring ranks.
        k: usize,
    },
}

/// A search for the stored texts closest in meaning to a text, with optional constraints.
///
/// Build it with [`SearchQuery::new`], add what the search needs, and pass it to
/// [`Agent::search`](crate::Agent::search):
///
/// - [`filter`](Self::filter) is strict. When `top_k` is nonzero, the search checks every
///   payload against the filter before choosing the best `top_k` entries. Rejected entries
///   never appear, even if they are the closest matches. If no entry passes, the result
///   is empty.
/// - [`hint`](Self::hint) is soft. Among the entries the filter accepts, the ones the hint
///   accepts rank first. Each group ranks by descending score and then insertion order. A hint
///   can change which entries make the top `top_k`, but it never adds an entry the filter
///   rejected.
/// - [`scratch`](Self::scratch) and [`context_hits`](Self::context_hits) lend the search
///   the buffers it works in. With `context_hits`, the search fills that vector and
///   returns an empty one. With a warm `scratch` and a `context_hits` that has room for
///   `top_k` hits, semantic search is allocation-free, with or without a filter and a hint.
///   For lexical and hybrid searches, also pass a warm [`lexical_scratch`](Self::lexical_scratch).
/// - [`with_strategy`](Self::with_strategy) picks a [`SearchStrategy`]. The default is
///   [`Semantic`](SearchStrategy::Semantic). A [`Lexical`](SearchStrategy::Lexical) or
///   [`Hybrid`](SearchStrategy::Hybrid) search needs a store with a lexical index. When
///   `top_k` is nonzero, the filter runs once per entry and the hint runs once per entry
///   the filter accepts. When `top_k` is zero, neither runs. Hybrid search fuses the
///   candidate pools of accepted entries. Hits report the rank and score of each
///   branch in [`semantic`](Hit::semantic) and [`lexical`](Hit::lexical). The final order
///   is hinted entries first, then descending score, then insertion order.
/// - [`lexical_scratch`](Self::lexical_scratch) lends a lexical or hybrid search its buffers.
///   With a warm `scratch`, a warm `lexical_scratch`, and a `context_hits` that has room for
///   `top_k` hits, a lexical or hybrid search is allocation-free as well.
///
/// The filter and the hint are stored by value, so a closure that captures local state,
/// such as the revision of the device, works as written.
///
/// Without a filter and a hint, the search returns the `top_k` closest entries, best first,
/// and equal scores keep their insertion order.
#[must_use = "a query does nothing until it is passed to `Agent::search`"]
pub struct SearchQuery<'a, 'k, T, F = fn(&T) -> bool, H = fn(&T) -> bool>
where
    F: Fn(&T) -> bool,
    H: Fn(&T) -> bool,
{
    pub(crate) text: &'a str,
    pub(crate) top_k: usize,
    pub(crate) filter: Option<F>,
    pub(crate) hint: Option<H>,
    pub(crate) context_hits: Option<&'a mut Vec<Hit<'k, T>>>,
    pub(crate) scratch: Option<&'a mut Scratch>,
    pub(crate) strategy: SearchStrategy,
    pub(crate) lexical_scratch: Option<&'a mut LexicalScratch>,
}

impl<'a, 'k, T> SearchQuery<'a, 'k, T> {
    /// Creates a query for the `top_k` stored texts closest in meaning to `text`.
    ///
    /// Fewer than `top_k` hits come back when fewer entries qualify, and none when
    /// `top_k` is zero.
    pub const fn new(text: &'a str, top_k: usize) -> Self {
        Self {
            text,
            top_k,
            filter: None,
            hint: None,
            context_hits: None,
            scratch: None,
            strategy: SearchStrategy::Semantic,
            lexical_scratch: None,
        }
    }
}

impl<'a, 'k, T, F, H> SearchQuery<'a, 'k, T, F, H>
where
    F: Fn(&T) -> bool,
    H: Fn(&T) -> bool,
{
    /// Restricts the search to the entries whose payload `filter` accepts.
    ///
    /// The filter runs before the best entries are chosen and replaces an earlier filter.
    pub fn filter<G>(self, filter: G) -> SearchQuery<'a, 'k, T, G, H>
    where
        G: Fn(&T) -> bool,
    {
        SearchQuery {
            text: self.text,
            top_k: self.top_k,
            filter: Some(filter),
            hint: self.hint,
            context_hits: self.context_hits,
            scratch: self.scratch,
            strategy: self.strategy,
            lexical_scratch: self.lexical_scratch,
        }
    }

    /// Ranks the entries whose payload `hint` accepts ahead of the others.
    ///
    /// The search evaluates the hint once per eligible entry when `top_k` is nonzero.
    /// Calling this method replaces an earlier hint.
    pub fn hint<G>(self, hint: G) -> SearchQuery<'a, 'k, T, F, G>
    where
        G: Fn(&T) -> bool,
    {
        SearchQuery {
            text: self.text,
            top_k: self.top_k,
            filter: self.filter,
            hint: Some(hint),
            context_hits: self.context_hits,
            scratch: self.scratch,
            strategy: self.strategy,
            lexical_scratch: self.lexical_scratch,
        }
    }

    /// Fills `hits` with the result instead of returning it.
    ///
    /// The search replaces the contents of `hits` and returns an empty vector. Pass a hit's
    /// [`index`](Hit::index) to [`Knowledge::text`](crate::Knowledge::text) to borrow the
    /// original text.
    pub fn context_hits(mut self, hits: &'a mut Vec<Hit<'k, T>>) -> Self {
        self.context_hits = Some(hits);
        self
    }

    /// Chooses how the search ranks the stored texts.
    ///
    /// The default is [`SearchStrategy::Semantic`].
    pub fn with_strategy(mut self, strategy: SearchStrategy) -> Self {
        self.strategy = strategy;
        self
    }

    /// Lends the buffers of `scratch` to a lexical or hybrid search.
    ///
    /// A semantic search ignores them. One `scratch` can serve searches over stores of
    /// different sizes.
    pub fn lexical_scratch(mut self, scratch: &'a mut LexicalScratch) -> Self {
        self.lexical_scratch = Some(scratch);
        self
    }

    /// Embeds the text in the buffers of `scratch`.
    ///
    /// One `scratch` can serve searches over stores of different dimensions.
    pub fn scratch(mut self, scratch: &'a mut Scratch) -> Self {
        self.scratch = Some(scratch);
        self
    }
}

impl<T, F, H> fmt::Debug for SearchQuery<'_, '_, T, F, H>
where
    F: Fn(&T) -> bool,
    H: Fn(&T) -> bool,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SearchQuery")
            .field("text", &self.text)
            .field("top_k", &self.top_k)
            .field("filter", &self.filter.is_some())
            .field("hint", &self.hint.is_some())
            .field("context_hits", &self.context_hits.is_some())
            .field("scratch", &self.scratch.is_some())
            .field("strategy", &self.strategy)
            .field("lexical_scratch", &self.lexical_scratch.is_some())
            .finish()
    }
}

/// The reason a search could not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SearchError {
    /// The query needs a lexical index, but the knowledge store has none.
    MissingLexicalIndex,
    /// The semantic weight of a weighted fusion is not a finite number between 0 and 1.
    InvalidWeight,
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingLexicalIndex => {
                f.write_str("the query needs a lexical index, but the knowledge store has none")
            }
            Self::InvalidWeight => {
                f.write_str("the semantic weight must be a finite number between 0 and 1")
            }
        }
    }
}

impl core::error::Error for SearchError {}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn search_errors_display_a_message() {
        assert_eq!(
            SearchError::MissingLexicalIndex.to_string(),
            "the query needs a lexical index, but the knowledge store has none"
        );
        assert_eq!(
            SearchError::InvalidWeight.to_string(),
            "the semantic weight must be a finite number between 0 and 1"
        );
    }
}
