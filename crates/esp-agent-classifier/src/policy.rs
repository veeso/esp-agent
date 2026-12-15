//! The policies, evidence, and decisions of the classifier.

use alloc::vec::Vec;
use core::fmt;

use crate::classifier::RankedLabel;

/// The thresholds that turn a ranking into a decision.
///
/// Every threshold must be finite and within `0.0..=1.0`, and the bounds are inclusive.
/// [`SemanticClassifier::decide`](crate::SemanticClassifier::decide) checks them before it reads the
/// input and returns a [`PolicyError`] for an invalid one.
///
/// The [defaults](Self::DEFAULT) are starting points measured with the potion-2M model.
/// Measure them again for another model before you rely on them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchPolicy {
    min_similarity: f32,
    min_margin: f32,
    min_known_token_ratio: f32,
}

impl MatchPolicy {
    /// The default policy: a minimum similarity of `0.20`, a minimum margin of `0.15`, and a
    /// minimum known-token ratio of `0.5`.
    ///
    /// These are starting points for potion-2M, not universal values.
    pub const DEFAULT: Self = Self {
        min_similarity: 0.20,
        min_margin: 0.15,
        min_known_token_ratio: 0.5,
    };

    /// Returns the policy with the lowest score a label may have to be viable.
    ///
    /// A label is viable at a score equal to `value` or higher.
    #[must_use]
    pub const fn min_similarity(mut self, value: f32) -> Self {
        self.min_similarity = value;
        self
    }

    /// Returns the policy with the smallest lead the best label needs over a viable
    /// runner-up to win alone.
    ///
    /// A positive lead equal to `value` is enough. A smaller lead or a tie is ambiguous.
    #[must_use]
    pub const fn min_margin(mut self, value: f32) -> Self {
        self.min_margin = value;
        self
    }

    /// Returns the policy with the lowest share of known tokens an input may have.
    ///
    /// An input passes this check if it contains at least one known token and
    /// its share of known tokens is at least `value`.
    #[must_use]
    pub const fn min_known_token_ratio(mut self, value: f32) -> Self {
        self.min_known_token_ratio = value;
        self
    }

    /// Checks the thresholds in field order.
    pub(crate) fn validate(&self) -> Result<(), PolicyError> {
        let valid = |value: f32| (0.0..=1.0).contains(&value);
        if !valid(self.min_similarity) {
            return Err(PolicyError::InvalidMinSimilarity);
        }
        if !valid(self.min_margin) {
            return Err(PolicyError::InvalidMinMargin);
        }
        if !valid(self.min_known_token_ratio) {
            return Err(PolicyError::InvalidMinKnownTokenRatio);
        }
        Ok(())
    }

    pub(crate) const fn similarity(&self) -> f32 {
        self.min_similarity
    }

    pub(crate) const fn margin(&self) -> f32 {
        self.min_margin
    }

    pub(crate) const fn known_token_ratio(&self) -> f32 {
        self.min_known_token_ratio
    }
}

impl Default for MatchPolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The reason a [`MatchPolicy`] or the query that it decides on was refused.
///
/// A threshold is invalid when it is `NaN`, infinite, or outside `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PolicyError {
    /// The minimum similarity is invalid.
    InvalidMinSimilarity,
    /// The minimum margin is invalid.
    InvalidMinMargin,
    /// The minimum known-token ratio is invalid.
    InvalidMinKnownTokenRatio,
    /// The query ranks by something other than [`Ranking::semantic`](esp_agent_ranking::Ranking::semantic).
    ///
    /// The thresholds of a policy are similarities, so they say nothing about a BM25 or fused
    /// score.
    IncompatibleRanking,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidMinSimilarity => "the minimum similarity must be within 0.0 and 1.0",
            Self::InvalidMinMargin => "the minimum margin must be within 0.0 and 1.0",
            Self::InvalidMinKnownTokenRatio => {
                "the minimum known-token ratio must be within 0.0 and 1.0"
            }
            Self::IncompatibleRanking => "a policy decides only on a semantic ranking",
        })
    }
}

impl core::error::Error for PolicyError {}

/// The numbers behind a decision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Evidence {
    /// The score of the best label, or `None` when no label was scored.
    pub best_score: Option<f32>,
    /// The gap between the best and the second label, or `None` when fewer than two labels
    /// were scored.
    pub runner_up_margin: Option<f32>,
    /// The share of the input's tokens that the model knows, from `0.0` to `1.0`.
    pub known_token_ratio: f32,
}

/// Why an input is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnknownReason {
    /// The input has no tokens at all, for example an empty or blank string.
    EmptyInput,
    /// The input has tokens, but the model knows none of them.
    NoKnownTokens,
    /// The share of known tokens is below the policy's minimum.
    TooFewKnownTokens,
    /// The classifier has no labels.
    NoCandidates,
    /// The input embeds to the zero vector, or no label scores at least the minimum similarity.
    BelowMinSimilarity,
}

impl fmt::Display for UnknownReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::EmptyInput => "the input is empty",
            Self::NoKnownTokens => "the model knows none of the words",
            Self::TooFewKnownTokens => "the model knows too few of the words",
            Self::NoCandidates => "there are no labels to match",
            Self::BelowMinSimilarity => "no label is close enough in meaning",
        })
    }
}

/// What a [`SemanticClassifier`](crate::SemanticClassifier) decided about an input.
///
/// A decision names a label. It is not a command and not a safety decision.
#[derive(Debug, Clone, PartialEq)]
pub enum MatchDecision<K> {
    /// The input matches one label.
    Matched(RankedLabel<K>, Evidence),
    /// Several labels are close: the best one and every viable label within the minimum
    /// margin of it, in rank order.
    Ambiguous(Vec<RankedLabel<K>>, Evidence),
    /// The input matches nothing.
    Unknown(UnknownReason, Evidence),
}

impl<K> MatchDecision<K> {
    /// Returns the evidence behind the decision.
    #[must_use]
    pub const fn evidence(&self) -> &Evidence {
        match self {
            Self::Matched(_, evidence)
            | Self::Ambiguous(_, evidence)
            | Self::Unknown(_, evidence) => evidence,
        }
    }
}
