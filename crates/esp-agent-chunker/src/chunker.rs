//! The chunker: validates a configuration and splits texts into passages.

use alloc::vec::Vec;
use core::ops::Range;

use esp_agent_model::Embedder;

use crate::config::{ChunkConfig, ChunkError};
use crate::passage::{Metadata, Passage, Section};
use crate::ranges::Budget;
use crate::{recursive, semantic};

/// Splits texts into passages that fit a token budget and trace back to their source.
///
/// A chunker holds a copy of the embedder it counts and embeds with, and borrows the
/// separators of its configuration. The passages it returns borrow only the source text and
/// the section tags, so they can be inserted into a store that was built from the same
/// embedder, without any link to the chunker.
///
/// Split and index with the same embedder configuration, so the token budget that the
/// chunker checked is the one the store embeds with.
#[derive(Debug, Clone, Copy)]
pub struct Chunker<'a, B: AsRef<[u8]> = &'static [u8]> {
    embedder: Embedder<B>,
    budget: Budget<B>,
    config: ChunkConfig<'a>,
}

impl<'a, 'm> Chunker<'a, &'m [u8]> {
    /// Creates a chunker that counts tokens with `embedder` and splits as `config` says.
    ///
    /// # Errors
    ///
    /// Returns the [`ChunkError`] that names the first invalid limit: a zero or too large
    /// `max_tokens`, a `min_tokens` above it, an `overlap_tokens` that is not below it, an
    /// empty separator, or a threshold that is not between `-1.0` and `1.0`.
    pub fn new(embedder: &Embedder<&'m [u8]>, config: ChunkConfig<'a>) -> Result<Self, ChunkError> {
        config.validate(embedder)?;
        let mut embedder = *embedder;
        embedder.config_mut().normalize = true;
        Ok(Self {
            embedder,
            budget: Budget::new(&embedder, config.limits().max),
            config,
        })
    }

    /// Returns the configuration of this chunker.
    #[must_use]
    pub const fn config(&self) -> &ChunkConfig<'a> {
        &self.config
    }

    /// Splits `text` into passages of the document `doc_id`.
    ///
    /// The passages cover every byte of `text`, in order, and their ranges are strictly
    /// increasing. An empty text gives no passage. Splitting the same text twice gives the
    /// same passages.
    ///
    /// # Errors
    ///
    /// Returns [`ChunkError::Unsplittable`] when no nonempty prefix of the piece starting
    /// at the reported byte offset fits the token budget.
    pub fn split<'s>(&self, doc_id: u64, text: &'s str) -> Result<Vec<Passage<'s>>, ChunkError> {
        let whole = [Section {
            range: 0..text.len(),
            tag: None,
        }];
        self.split_sections(doc_id, text, if text.is_empty() { &[] } else { &whole })
    }

    /// Splits `text` into passages of the document `doc_id`, one section after the other.
    ///
    /// `sections` must partition `text`: each section is nonempty, on character boundaries,
    /// and starts where the previous one ends, from the start to the end of the text. The
    /// sections of an empty text are empty. No passage spans two sections, and every passage
    /// carries the tag of its section. Ordinals count across sections.
    ///
    /// # Errors
    ///
    /// Returns [`ChunkError::InvalidSection`] when `sections` is not such a partition, before
    /// any text is split. Returns [`ChunkError::Unsplittable`] when no nonempty prefix of
    /// the piece starting at the reported byte offset fits the token budget.
    pub fn split_sections<'s>(
        &self,
        doc_id: u64,
        text: &'s str,
        sections: &[Section<'s>],
    ) -> Result<Vec<Passage<'s>>, ChunkError> {
        validate_sections(text, sections)?;
        let overlap = self.config.limits().overlap;
        let mut passages = Vec::new();
        for section in sections {
            let mut previous_start = None;
            for core in self.cores(text, section.range.clone())? {
                let start = match previous_start {
                    Some(previous) if overlap > 0 => {
                        self.budget.overlap_start(text, previous, &core, overlap)
                    }
                    _ => core.start,
                };
                passages.push(Passage {
                    text: &text[start..core.end],
                    metadata: Metadata {
                        doc_id,
                        ordinal: passages.len(),
                        range: start..core.end,
                        tag: section.tag,
                    },
                });
                previous_start = Some(start);
            }
        }
        Ok(passages)
    }

    /// Cuts `range` into disjoint ranges that fit the budget, before any overlap.
    fn cores(&self, text: &str, range: Range<usize>) -> Result<Vec<Range<usize>>, ChunkError> {
        match self.config {
            ChunkConfig::Recursive {
                min_tokens,
                separators,
                ..
            } => recursive::split(text, range, separators, &self.budget, min_tokens),
            ChunkConfig::Semantic {
                min_tokens,
                threshold,
                ..
            } => semantic::split(
                text,
                range,
                &self.embedder,
                &self.budget,
                min_tokens,
                threshold,
            ),
        }
    }
}

/// Checks that `sections` partition `text` in order.
fn validate_sections(text: &str, sections: &[Section<'_>]) -> Result<(), ChunkError> {
    let mut expected = 0;
    for (index, section) in sections.iter().enumerate() {
        let range = &section.range;
        if range.start != expected || range.start >= range.end || text.get(range.clone()).is_none()
        {
            return Err(ChunkError::InvalidSection { index });
        }
        expected = range.end;
    }
    if expected == text.len() {
        Ok(())
    } else {
        Err(ChunkError::InvalidSection {
            index: sections.len(),
        })
    }
}
