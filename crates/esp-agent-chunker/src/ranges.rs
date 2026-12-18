//! Token budgets and the ranges of the source text that fit them.

use alloc::vec::Vec;
use core::ops::Range;

use esp_agent_model::{Embedder, WordPieceTokenizer};

use crate::config::ChunkError;

/// Counts the tokens of source slices against a limit.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Budget<B: AsRef<[u8]>> {
    tokenizer: WordPieceTokenizer<B>,
    max: usize,
}

impl<'m> Budget<&'m [u8]> {
    /// Creates a budget of `max` tokens over the tokenizer of `embedder`.
    ///
    /// The tokenizer may produce one token more than `max`, so a slice that fits exactly is
    /// told apart from one that overflows, even when `max` is the embedder's own limit.
    pub(crate) fn new(embedder: &Embedder<&'m [u8]>, max: usize) -> Self {
        let mut counter = *embedder;
        counter.config_mut().max_length = max.saturating_add(1);
        Self {
            tokenizer: counter.tokenizer(),
            max,
        }
    }

    /// Returns the tokens of `text`, unknown ones included, up to one above the limit.
    pub(crate) fn count(&self, text: &str) -> usize {
        self.tokenizer.encode_with_unk(text).len()
    }

    /// Returns whether `text` holds at most the limit.
    pub(crate) fn fits(&self, text: &str) -> bool {
        self.count(text) <= self.max
    }

    /// Cuts `range` into consecutive ranges that fit, at word boundaries.
    ///
    /// A word keeps the whitespace after it. A range grows word by word. A single word that
    /// is too long is cut at character boundaries into its longest verified prefix.
    pub(crate) fn split_words(
        &self,
        text: &str,
        range: Range<usize>,
    ) -> Result<Vec<Range<usize>>, ChunkError> {
        let mut pieces = Vec::new();
        let mut start = range.start;
        let mut end = start;
        while end < range.end {
            let next = word_end(text, end, range.end);
            if !self.fits(&text[start..next]) {
                if start < end {
                    pieces.push(start..end);
                    start = end;
                    if self.fits(&text[start..next]) {
                        end = next;
                        continue;
                    }
                }
                // Probe progressively larger prefixes of this word. Each new passage
                // starts at the last cut, without scanning the remaining word again.
                while start < next {
                    let cut = self.prefix_end(text, start, next)?;
                    if cut == next {
                        break;
                    }
                    pieces.push(start..cut);
                    start = cut;
                }
            }
            end = next;
        }
        if start < end {
            pieces.push(start..end);
        }
        Ok(pieces)
    }

    /// Finds a fitting prefix, checking successively larger windows before refining
    /// the first overflowing window at character boundaries.
    fn prefix_end(&self, text: &str, start: usize, limit: usize) -> Result<usize, ChunkError> {
        let mut best = start;
        let mut width = self.max;
        loop {
            let probe = text.ceil_char_boundary(start.saturating_add(width).min(limit));
            if !self.fits(&text[start..probe]) {
                let mut fitting = (best > start).then_some(best);
                for (offset, c) in text[best..limit].char_indices() {
                    let end = best + offset + c.len_utf8();
                    if self.fits(&text[start..end]) {
                        fitting = Some(end);
                    } else if let Some(cut) = fitting {
                        return Ok(cut);
                    }
                    // Without a fitting prefix yet, keep looking: WordPiece counts
                    // can decrease as more characters complete a known token.
                }
                return fitting.ok_or(ChunkError::Unsplittable { offset: start });
            }
            if probe == limit {
                return Ok(limit);
            }
            best = probe;
            width = width.saturating_mul(2);
        }
    }

    /// Returns where a passage with the core `core` starts when it repeats the end of the
    /// previous passage, which starts at `previous_start`.
    ///
    /// Tries the whole previous passage, then drops one whitespace-delimited word at a time
    /// until the suffix holds 1 to `overlap` tokens and fits the budget with the core.
    /// Passage boundaries may split a source word. If no suffix fits, returns the core start.
    pub(crate) fn overlap_start(
        &self,
        text: &str,
        previous_start: usize,
        core: &Range<usize>,
        overlap: usize,
    ) -> usize {
        let mut start = previous_start;
        while start < core.start {
            let count = self.count(&text[start..core.start]);
            if (1..=overlap).contains(&count) && self.fits(&text[start..core.end]) {
                return start;
            }
            start = word_end(text, start, core.start);
        }
        core.start
    }
}

/// Returns where the word at `from` ends, after the whitespace that follows it, or `limit`.
fn word_end(text: &str, from: usize, limit: usize) -> usize {
    let mut in_word = false;
    let mut trailing = false;
    for (offset, c) in text[from..limit].char_indices() {
        if c.is_whitespace() {
            trailing |= in_word;
        } else if trailing {
            return from + offset;
        } else {
            in_word = true;
        }
    }
    limit
}
