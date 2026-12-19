//! Chunking strategies, their limits, and the errors of splitting.

use core::fmt;

use esp_agent_model::Embedder;

/// Selects a splitting strategy and its token limits.
///
/// Both strategies count the tokens of the original source slice with the tokenizer of the
/// embedder given to [`Chunker::new`](crate::Chunker::new), including `[UNK]` tokens, and
/// share these rules:
///
/// * `max_tokens` is a hard limit: every passage, overlap included, fits it. It must be at
///   least one and at most the [`max_length`](esp_agent_model::EmbedderConfig::max_length)
///   of the embedder.
/// * `min_tokens` is a preference. A passage that reaches it is cut at the next boundary the
///   strategy prefers, instead of being filled up to `max_tokens`. It must not exceed
///   `max_tokens`.
/// * `overlap_tokens` limits how many tokens a passage can repeat from a contiguous suffix
///   of the previous passage. A cut inside a word can leave part of that word in the overlap.
///   The limit must be below `max_tokens`. The overlap shrinks, down to nothing, when
///   the passage would not fit with it, and never crosses a section boundary.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChunkConfig<'a> {
    /// Cuts at separators in priority order and falls back to words, then to characters.
    ///
    /// The text is cut at the first separator that occurs in an oversized piece, and the
    /// pieces that are still too long are cut at the next one. A separator stays at the end
    /// of the piece before it. Adjacent pieces merge until the minimum is reached. Without a
    /// separator match, the text is cut at word boundaries. This strategy never embeds text.
    Recursive {
        /// The preferred token count of a passage.
        min_tokens: usize,
        /// The most tokens a passage may hold, overlap included.
        max_tokens: usize,
        /// The most tokens of the previous passage that a passage repeats.
        overlap_tokens: usize,
        /// The separators, from the one that is cut at first to the one that is cut at last.
        /// None of them may be empty.
        separators: &'a [&'a str],
    },
    /// Cuts where the topic changes.
    ///
    /// The chunker splits sentences and lines that exceed `max_tokens` into smaller units
    /// before embedding. It embeds each resulting unit once. A passage ends
    /// before a unit that would exceed `max_tokens`, or, once the passage holds `min_tokens`,
    /// before a unit whose cosine similarity with the passage so far is below `threshold`.
    /// Units that the model knows nothing about stay in the passage and never change its
    /// topic. Overlap does not influence the boundaries.
    Semantic {
        /// The preferred token count of a passage.
        min_tokens: usize,
        /// The most tokens a passage may hold, overlap included.
        max_tokens: usize,
        /// The most tokens of the previous passage that a passage repeats.
        overlap_tokens: usize,
        /// The cosine similarity between `-1.0` and `1.0` under which the topic changes.
        threshold: f32,
    },
}

/// The limits that both strategies share.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) min: usize,
    pub(crate) max: usize,
    pub(crate) overlap: usize,
}

impl ChunkConfig<'_> {
    pub(crate) const fn limits(&self) -> Limits {
        match *self {
            Self::Recursive {
                min_tokens,
                max_tokens,
                overlap_tokens,
                ..
            }
            | Self::Semantic {
                min_tokens,
                max_tokens,
                overlap_tokens,
                ..
            } => Limits {
                min: min_tokens,
                max: max_tokens,
                overlap: overlap_tokens,
            },
        }
    }

    pub(crate) fn validate(&self, embedder: &Embedder<&[u8]>) -> Result<(), ChunkError> {
        let Limits { min, max, overlap } = self.limits();
        if max == 0 {
            return Err(ChunkError::ZeroMaxTokens);
        }
        if min > max {
            return Err(ChunkError::MinAboveMax);
        }
        if overlap >= max {
            return Err(ChunkError::OverlapNotBelowMax);
        }
        if max > embedder.config().max_length {
            return Err(ChunkError::MaxAboveEmbedderLimit);
        }
        match *self {
            Self::Recursive { separators, .. } if separators.iter().any(|s| s.is_empty()) => {
                Err(ChunkError::EmptySeparator)
            }
            Self::Semantic { threshold, .. } if !(-1.0..=1.0).contains(&threshold) => {
                Err(ChunkError::InvalidThreshold)
            }
            _ => Ok(()),
        }
    }
}

/// Why a [`Chunker`](crate::Chunker) could not be built or could not split a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkError {
    /// `max_tokens` is zero.
    ZeroMaxTokens,
    /// `min_tokens` is above `max_tokens`.
    MinAboveMax,
    /// `overlap_tokens` is not below `max_tokens`.
    OverlapNotBelowMax,
    /// `max_tokens` is above the `max_length` of the embedder.
    MaxAboveEmbedderLimit,
    /// A separator is the empty string.
    EmptySeparator,
    /// The threshold is `NaN`, an infinity, or outside `-1.0..=1.0`.
    InvalidThreshold,
    /// A section is empty, reversed, out of bounds, not on a character boundary, or does not
    /// start where the previous one ends. The index is that of the offending section, or the
    /// number of sections when the last one stops before the end of the text.
    InvalidSection {
        /// The index of the section.
        index: usize,
    },
    /// No prefix of the text at this byte offset fits `max_tokens`.
    Unsplittable {
        /// The byte offset in the source text.
        offset: usize,
    },
}

impl fmt::Display for ChunkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroMaxTokens => f.write_str("the token limit is zero"),
            Self::MinAboveMax => f.write_str("the preferred size is above the token limit"),
            Self::OverlapNotBelowMax => f.write_str("the overlap is not below the token limit"),
            Self::MaxAboveEmbedderLimit => {
                f.write_str("the token limit is above the length limit of the embedder")
            }
            Self::EmptySeparator => f.write_str("a separator is empty"),
            Self::InvalidThreshold => f.write_str("the threshold is not a number between -1 and 1"),
            Self::InvalidSection { index } => {
                write!(f, "invalid section partition at index {index}")
            }
            Self::Unsplittable { offset } => {
                write!(f, "no text at byte {offset} fits the token limit")
            }
        }
    }
}

impl core::error::Error for ChunkError {}
