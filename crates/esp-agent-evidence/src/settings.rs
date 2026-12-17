//! The limits, the policy, and the errors of the evidence extractor.

use core::fmt;

/// The bounds of one extraction's output.
///
/// The limits of [`EvidenceExtractor::extract`](crate::EvidenceExtractor::extract) apply to
/// what the caller receives. They never cut a span: a span that does not fit is left out and
/// counted in [`Omitted`](crate::Omitted).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvidenceLimits {
    /// Maximum number of evidence spans to extract.
    pub max_spans: usize,
    /// Maximum total byte size of all extracted evidence.
    pub max_total_bytes: usize,
}

impl EvidenceLimits {
    /// Creates limits of `max_spans` spans and `max_total_bytes` bytes in total.
    #[must_use]
    pub const fn new(max_spans: usize, max_total_bytes: usize) -> Self {
        Self {
            max_spans,
            max_total_bytes,
        }
    }

    /// Checks that both limits are at least one.
    pub(crate) const fn validate(&self) -> Result<(), EvidenceError> {
        if self.max_spans == 0 || self.max_total_bytes == 0 {
            return Err(EvidenceError::InvalidLimits);
        }
        Ok(())
    }
}

/// The bounds of the work that one extraction does, whatever the output limits are.
///
/// They bound candidate and sentence bookkeeping independently of passage size and
/// [`EvidenceLimits`]. Embedding scratch still depends on the text passed to the tokenizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractorLimits {
    /// Maximum number of candidate hits that are read, in the order the search ranked them.
    pub max_candidates: usize,
    /// Maximum number of sentences that are embedded and scored in one call.
    pub max_sentences: usize,
    /// Maximum number of sentences of a span that keeps its context.
    ///
    /// A selected sentence whose context is longer returns the whole passage if its leading
    /// boundary has no dangling reference; otherwise the sentence is dropped.
    pub max_context_sentences: usize,
}

impl ExtractorLimits {
    /// Eight candidates, 64 sentences, and a context of four sentences.
    pub const DEFAULT: Self = Self {
        max_candidates: 8,
        max_sentences: 64,
        max_context_sentences: 4,
    };

    /// Checks that every limit is at least one.
    pub(crate) const fn validate(&self) -> Result<(), EvidenceError> {
        if self.max_candidates == 0 || self.max_sentences == 0 || self.max_context_sentences == 0 {
            return Err(EvidenceError::InvalidLimits);
        }
        Ok(())
    }
}

impl Default for ExtractorLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The words that tie a sentence to its neighbors.
///
/// Cues match ASCII case-insensitively. An *opener* is a word or phrase that a sentence starts
/// with when it continues the previous one, such as "then" or "this". A *qualifier* is a word
/// or phrase, matched as whole words anywhere in a sentence, that sets a condition or a
/// prohibition, such as "before", "unless", or "do not". Replace both lists to extract from
/// documents in another language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextCues<'a> {
    /// Words and phrases that open a sentence which depends on the previous one.
    pub openers: &'a [&'a str],
    /// Words and phrases that make a sentence a condition, prerequisite, or prohibition.
    pub qualifiers: &'a [&'a str],
}

impl ContextCues<'static> {
    /// The English cues.
    pub const ENGLISH: Self = Self {
        openers: &[
            "then",
            "this",
            "these",
            "that",
            "it",
            "they",
            "otherwise",
            "however",
            "afterwards",
            "also",
        ],
        qualifiers: &[
            "before", "first", "if", "only", "unless", "except", "do not", "don't", "never",
            "must", "not", "warning", "caution", "danger", "ensure",
        ],
    };
}

/// What counts as evidence and how it is ranked.
///
/// The defaults are starting points to measure again for each model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvidencePolicy {
    /// The lowest cosine similarity between the query and a sentence that makes it evidence.
    ///
    /// It must be a finite number between `-1.0` and `1.0`. No sentence at or above it means
    /// that the extractor abstains.
    pub min_similarity: f32,
    /// How much a sentence gains for repeating the identifiers of the query.
    ///
    /// An identifier is a query word with an ASCII digit, such as `E42`, `2000`, or `PX-200`.
    /// Matching ignores case but keeps internal hyphens. A sentence that repeats all of the
    /// identifiers gains this much, and one that repeats half of them gains half. The gain only
    /// reorders the sentences that passed `min_similarity`. It must be finite and not negative;
    /// `0.0` turns it off. Matching uses at most the first 1024 bytes of the query and of each
    /// sentence, excluding any trailing partial word.
    pub identifier_weight: f32,
    /// The cues that keep the context of a sentence.
    pub cues: ContextCues<'static>,
}

impl EvidencePolicy {
    /// A threshold of `0.64`, no identifier boost, and the English cues.
    pub const DEFAULT: Self = Self {
        min_similarity: 0.64,
        identifier_weight: 0.0,
        cues: ContextCues::ENGLISH,
    };

    /// Checks the threshold and the weight.
    pub(crate) fn validate(&self) -> Result<(), EvidenceError> {
        let threshold = self.min_similarity.is_finite() && self.min_similarity.abs() <= 1.0;
        let weight = self.identifier_weight.is_finite() && self.identifier_weight >= 0.0;
        if threshold && weight {
            Ok(())
        } else {
            Err(EvidenceError::InvalidPolicy)
        }
    }
}

impl Default for EvidencePolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The reason an extractor refused its settings or an extraction its limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EvidenceError {
    /// A limit is zero.
    InvalidLimits,
    /// The threshold is not a finite number between `-1.0` and `1.0`, or the identifier
    /// weight is negative or not finite.
    InvalidPolicy,
}

impl fmt::Display for EvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLimits => f.write_str("every evidence limit must be at least one"),
            Self::InvalidPolicy => f.write_str(
                "the similarity threshold must be between -1 and 1 and the identifier weight \
                 must be finite and not negative",
            ),
        }
    }
}

impl core::error::Error for EvidenceError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_limits_and_bad_policies_are_rejected() {
        assert_eq!(
            EvidenceLimits::new(0, 10).validate(),
            Err(EvidenceError::InvalidLimits)
        );
        assert_eq!(
            EvidenceLimits::new(1, 0).validate(),
            Err(EvidenceError::InvalidLimits)
        );
        let limits = ExtractorLimits {
            max_sentences: 0,
            ..ExtractorLimits::DEFAULT
        };
        assert_eq!(limits.validate(), Err(EvidenceError::InvalidLimits));
        for bad in [f32::NAN, 1.01, -1.01] {
            let policy = EvidencePolicy {
                min_similarity: bad,
                ..EvidencePolicy::DEFAULT
            };
            assert_eq!(policy.validate(), Err(EvidenceError::InvalidPolicy));
        }
        let policy = EvidencePolicy {
            identifier_weight: -0.1,
            ..EvidencePolicy::DEFAULT
        };
        assert_eq!(policy.validate(), Err(EvidenceError::InvalidPolicy));
        assert_eq!(EvidencePolicy::DEFAULT.validate(), Ok(()));
    }
}
