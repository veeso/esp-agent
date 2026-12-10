//! The passages a [`Chunker`](crate::Chunker) returns and the sections it accepts.

use core::ops::Range;

/// Where a passage comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metadata<'s> {
    /// The identifier of the document, as the caller gave it.
    pub doc_id: u64,
    /// The zero-based position of the passage among those of its document.
    pub ordinal: usize,
    /// The half-open byte range of the passage in the source text.
    pub range: Range<usize>,
    /// The tag of the section the passage belongs to, if any.
    pub tag: Option<&'s str>,
}

/// A slice of the source text, with the metadata that traces it back.
///
/// `text` is exactly `&source[metadata.range]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passage<'s> {
    /// The passage, borrowed from the source text.
    pub text: &'s str,
    /// Where the passage comes from.
    pub metadata: Metadata<'s>,
}

/// A part of the source text that the caller has already identified, such as a chapter.
///
/// Sections given to [`Chunker::split_sections`](crate::Chunker::split_sections) are hard
/// boundaries: no passage spans two of them, and no overlap crosses one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section<'s> {
    /// The half-open byte range of the section in the source text.
    pub range: Range<usize>,
    /// The tag that every passage of the section carries.
    pub tag: Option<&'s str>,
}
