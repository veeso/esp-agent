//! How a query ranks candidates, and the errors that a misconfigured ranking returns.

use core::fmt;

/// How a lexical or hybrid ranking fuses its semantic and lexical candidates.
///
/// A candidate that a branch did not keep counts as absent from that branch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FusionConfig {
    /// Adds the cosine similarity, weighted by `semantic_weight`, to the BM25 score divided
    /// by the best BM25 score among the eligible lexical candidates, weighted by
    /// `1 - semantic_weight`.
    ///
    /// The weight must be finite and between 0 and 1, or the ranking returns
    /// [`SearchError::InvalidWeight`].
    Weighted {
        /// The share of the semantic branch in the fused score.
        semantic_weight: f32,
    },
    /// Adds `1 / (k + rank)` for every branch that kept the candidate, with ranks starting at one.
    ///
    /// Ranks need no common scale, so this suits scores that are not comparable.
    ReciprocalRank {
        /// The rank offset; larger values flatten the gap between neighboring ranks.
        k: usize,
    },
}

/// The signals a ranking combines.
///
/// [`Semantic`](Self::Semantic) is the default and ranks by cosine similarity alone.
/// [`Lexical`](Self::Lexical) and [`Hybrid`](Self::Hybrid) need BM25 postings of the
/// candidates, or the ranking returns [`SearchError::MissingLexicalIndex`].
///
/// A lexical or hybrid ranking over an index keeps at most `max(top_k, candidates)`
/// candidates per branch, never more than the number of rows, where `candidates` is the
/// candidate count of the lexical configuration. The semantic branch keeps the best
/// candidates whose cosine similarity is above zero, and the lexical branch keeps the best
/// candidates whose BM25 score is above zero. Both branches only see the candidates the
/// filter accepts.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum SearchStrategy {
    /// Rank by cosine similarity between the meaning of the query and of the candidates.
    #[default]
    Semantic,
    /// Rank by the BM25 score of the exact terms the query shares with the candidates.
    ///
    /// Text search and classification skip query embedding. Command turns embed the cleaned
    /// intent to check that the winning phrase is similar enough to accept.
    Lexical,
    /// Fuse the semantic and the lexical candidates with the given [`FusionConfig`].
    Hybrid(FusionConfig),
}

/// The order in which a [`Ranking`] sorts candidates.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Order {
    /// One of the strategies every consumer supports.
    Strategy(SearchStrategy),
    /// Shared words first, then cosine similarity. Only command turns support it.
    WordOverlap,
}

impl Default for Order {
    fn default() -> Self {
        Self::Strategy(SearchStrategy::Semantic)
    }
}

/// The choice of signals that ranks the candidates of a query.
///
/// A [`Query`](crate::Query) carries one `Ranking`, and every consumer uses the same type.
/// [`Ranking::default`] equals [`Ranking::semantic`]. A ranking is a small `Copy` value, so
/// firmware can build it once and reuse it across requests and features.
///
/// | constructor | ranks by |
/// |-------------|----------|
/// | [`semantic`](Self::semantic) | cosine similarity |
/// | [`lexical`](Self::lexical) | BM25 score of shared terms |
/// | [`hybrid`](Self::hybrid) | weighted cosine and BM25 |
/// | [`reciprocal_rank`](Self::reciprocal_rank) | reciprocal ranks of both |
/// | [`word_overlap`](Self::word_overlap) | shared words, then cosine similarity (turns only) |
///
/// The limit, the acceptance policy, and the buffers of a request are not part of a ranking.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Ranking(Order);

impl Ranking {
    /// Ranks by cosine similarity alone. This is the default.
    #[must_use]
    pub const fn semantic() -> Self {
        Self(Order::Strategy(SearchStrategy::Semantic))
    }

    /// Ranks by the BM25 score of the terms the query shares with the candidates.
    ///
    /// It needs postings. Text search and classification skip query embedding. Command turns
    /// still embed the cleaned intent to check the winner's similarity before accepting it.
    #[must_use]
    pub const fn lexical() -> Self {
        Self(Order::Strategy(SearchStrategy::Lexical))
    }

    /// Fuses cosine similarity and BM25 as a weighted sum.
    ///
    /// `semantic_weight` is the share of the cosine similarity. It must be finite and between 0
    /// and 1, or [`validate`](Self::validate) and every search return
    /// [`SearchError::InvalidWeight`].
    #[must_use]
    pub const fn hybrid(semantic_weight: f32) -> Self {
        Self(Order::Strategy(SearchStrategy::Hybrid(
            FusionConfig::Weighted { semantic_weight },
        )))
    }

    /// Fuses the rank of each branch as `1 / (k + rank)`.
    #[must_use]
    pub const fn reciprocal_rank(k: usize) -> Self {
        Self(Order::Strategy(SearchStrategy::Hybrid(
            FusionConfig::ReciprocalRank { k },
        )))
    }

    /// Ranks command phrases by the words they share with the request, then by cosine
    /// similarity.
    ///
    /// Only command turns support it, and it requires phrase literals. Every other consumer
    /// returns [`SearchError::UnsupportedRanking`].
    #[must_use]
    pub const fn word_overlap() -> Self {
        Self(Order::WordOverlap)
    }

    /// Returns the [`SearchStrategy`] of this ranking, or `None` for [`word_overlap`](Self::word_overlap).
    #[must_use]
    pub const fn strategy(self) -> Option<SearchStrategy> {
        match self.0 {
            Order::Strategy(strategy) => Some(strategy),
            Order::WordOverlap => None,
        }
    }

    /// Returns whether the ranking reads BM25 postings: [`lexical`](Self::lexical) and the hybrid rankings.
    #[must_use]
    pub const fn needs_lexical_index(self) -> bool {
        matches!(
            self.0,
            Order::Strategy(SearchStrategy::Lexical | SearchStrategy::Hybrid(_))
        )
    }

    /// Checks the configuration of the ranking without scoring anything.
    ///
    /// # Errors
    ///
    /// Returns [`SearchError::InvalidWeight`] when a weighted fusion has a weight that is not
    /// a finite number between 0 and 1.
    pub fn validate(self) -> Result<(), SearchError> {
        if let Order::Strategy(SearchStrategy::Hybrid(FusionConfig::Weighted { semantic_weight })) =
            self.0
            && !(semantic_weight.is_finite() && (0.0..=1.0).contains(&semantic_weight))
        {
            return Err(SearchError::InvalidWeight);
        }
        Ok(())
    }
}

impl From<SearchStrategy> for Ranking {
    fn from(strategy: SearchStrategy) -> Self {
        Self(Order::Strategy(strategy))
    }
}

/// The reason a ranking could not run.
///
/// A configuration error is never an empty result: it means the query was not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SearchError {
    /// The ranking needs BM25 postings, but none were built.
    MissingLexicalIndex,
    /// The semantic weight of a weighted fusion is not a finite number between 0 and 1.
    InvalidWeight,
    /// The consumer does not support the ranking, such as word overlap outside command turns.
    UnsupportedRanking,
    /// The postings have the wrong row count or, in a command turn, different ordered texts
    /// from the active vocabulary.
    MismatchedLexicalIndex,
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingLexicalIndex => "the ranking needs a lexical index, but none was built",
            Self::InvalidWeight => "the semantic weight must be a finite number between 0 and 1",
            Self::UnsupportedRanking => "this consumer does not support the ranking",
            Self::MismatchedLexicalIndex => "the lexical index does not match the rows it ranks",
        })
    }
}

impl core::error::Error for SearchError {}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    #[test]
    fn default_ranking_is_semantic() {
        assert_eq!(Ranking::default(), Ranking::semantic());
        assert_eq!(
            Ranking::semantic().strategy(),
            Some(SearchStrategy::Semantic)
        );
    }

    #[test]
    fn constructors_select_their_strategy() {
        assert_eq!(Ranking::lexical().strategy(), Some(SearchStrategy::Lexical));
        assert_eq!(
            Ranking::hybrid(0.7).strategy(),
            Some(SearchStrategy::Hybrid(FusionConfig::Weighted {
                semantic_weight: 0.7
            }))
        );
        assert_eq!(
            Ranking::reciprocal_rank(60).strategy(),
            Some(SearchStrategy::Hybrid(FusionConfig::ReciprocalRank {
                k: 60
            }))
        );
        assert_eq!(Ranking::word_overlap().strategy(), None);
        assert_eq!(Ranking::from(SearchStrategy::Lexical), Ranking::lexical());
    }

    #[test]
    fn needs_lexical_index_only_for_lexical_branches() {
        assert!(!Ranking::semantic().needs_lexical_index());
        assert!(!Ranking::word_overlap().needs_lexical_index());
        assert!(Ranking::lexical().needs_lexical_index());
        assert!(Ranking::hybrid(0.5).needs_lexical_index());
        assert!(Ranking::reciprocal_rank(1).needs_lexical_index());
    }

    #[test]
    fn validate_rejects_weights_outside_the_unit_range() {
        for weight in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
            assert_eq!(
                Ranking::hybrid(weight).validate(),
                Err(SearchError::InvalidWeight)
            );
        }
        for weight in [0.0, 0.7, 1.0] {
            assert_eq!(Ranking::hybrid(weight).validate(), Ok(()));
        }
        assert_eq!(Ranking::reciprocal_rank(0).validate(), Ok(()));
        assert_eq!(Ranking::word_overlap().validate(), Ok(()));
    }

    #[test]
    fn search_errors_display_a_message() {
        assert_eq!(
            SearchError::MissingLexicalIndex.to_string(),
            "the ranking needs a lexical index, but none was built"
        );
        assert_eq!(
            SearchError::InvalidWeight.to_string(),
            "the semantic weight must be a finite number between 0 and 1"
        );
        assert_eq!(
            SearchError::UnsupportedRanking.to_string(),
            "this consumer does not support the ranking"
        );
        assert_eq!(
            SearchError::MismatchedLexicalIndex.to_string(),
            "the lexical index does not match the rows it ranks"
        );
    }
}
