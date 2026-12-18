//! The evidence that an extraction returns.

use alloc::vec::Vec;
use core::ops::Range;

/// How much text around the selected sentence a span holds, from the least to the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpanContext {
    /// The selected sentence alone.
    Sentence,
    /// The selected sentence and the neighbors that its prerequisites, conditions, negations,
    /// or references depend on.
    Expanded,
    /// The whole passage, including when the required context could not be isolated.
    Passage,
}

/// What an extraction left out, so a caller can tell a complete answer from a truncated one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Omitted {
    /// Candidate hits beyond [`ExtractorLimits::max_candidates`](crate::ExtractorLimits).
    pub candidates: usize,
    /// Sentences beyond [`ExtractorLimits::max_sentences`](crate::ExtractorLimits), which were
    /// not scored.
    pub sentences: usize,
    /// Spans left out because [`EvidenceLimits::max_spans`](crate::EvidenceLimits) was reached.
    pub spans: usize,
    /// Spans left out because they would exceed
    /// [`EvidenceLimits::max_total_bytes`](crate::EvidenceLimits).
    pub bytes: usize,
    /// Sentences dropped because the cues point to context outside the passage.
    ///
    /// This is not a truncation: the extractor could not isolate the sentence reliably, so it
    /// did not return it.
    pub unreliable: usize,
}

/// A verbatim slice of one search hit, with its provenance and score.
#[derive(Debug, Clone, PartialEq)]
pub struct EvidenceSpan<'c, T> {
    /// The text of the span, which is `&hit.text[range]`.
    pub text: &'c str,
    /// The UTF-8 byte range of the span in the text of its hit.
    pub range: Range<usize>,
    /// The position of the hit in the candidates that were passed to the extractor.
    pub hit: usize,
    /// The insertion position of the hit in its corpus.
    pub index: usize,
    /// The payload stored with the hit, such as the chunker's `Metadata`.
    pub payload: &'c T,
    /// The best sentence score in the span: its cosine similarity plus any identifier boost.
    pub score: f32,
    /// How much context the span holds.
    pub context: SpanContext,
}

impl<T> EvidenceSpan<'_, T> {
    /// Maps the range of the span to the document that the passage was cut from.
    ///
    /// `passage_start` is the byte offset of the passage in its document, which the chunker's
    /// `Metadata` keeps in `range.start`.
    #[must_use]
    pub const fn source_range(&self, passage_start: usize) -> Range<usize> {
        passage_start + self.range.start..passage_start + self.range.end
    }
}

/// The result of an extraction: the spans in rank order, and what was left out.
///
/// An empty result is an abstention. It can coincide with truncation when the limits leave
/// no room for a complete span.
#[derive(Debug, Clone, PartialEq)]
pub struct Evidence<'c, T> {
    /// The spans, best first. Spans from the same hit do not overlap, and none is cut.
    ///
    /// Spans from different hits can map to overlapping source ranges when their passages overlap.
    /// The extractor does not know the source document or passage offsets.
    pub spans: Vec<EvidenceSpan<'c, T>>,
    /// What the limits left out.
    pub omitted: Omitted,
}

impl<T> Evidence<'_, T> {
    /// Returns `true` when the extractor returned no spans.
    #[must_use]
    pub const fn is_abstention(&self) -> bool {
        self.spans.is_empty()
    }

    /// Returns `true` when a limit left out candidates, sentences, or spans.
    ///
    /// Sentences dropped for lack of context are not a truncation; read
    /// [`Omitted::unreliable`] for them.
    #[must_use]
    pub const fn is_truncated(&self) -> bool {
        let omitted = &self.omitted;
        omitted.candidates + omitted.sentences + omitted.spans + omitted.bytes > 0
    }
}
