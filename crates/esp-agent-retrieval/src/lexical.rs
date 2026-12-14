//! A bounded BM25 index that keeps codes, numbers, and units whole.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::mem::size_of;

use crate::hybrid::Candidate;

/// Saturation of the term frequency in the BM25 formula.
const K1: f32 = 1.2;
/// Strength of the length normalization in the BM25 formula.
const B: f32 = 0.75;

/// How a [`LexicalIndex`] and the searches that use it are sized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexicalConfig {
    /// The number of candidates each branch of a lexical or hybrid search keeps.
    ///
    /// A search keeps the larger of this value and its `top_k`, never more than the
    /// number of stored entries. The default is 32.
    pub candidates: usize,
}

impl Default for LexicalConfig {
    fn default() -> Self {
        Self { candidates: 32 }
    }
}

/// An inverted index over the stored texts that scores a query with BM25.
///
/// The index splits a text into tokens that keep identifiers, error codes, numbers, and
/// units whole. A token is a maximal run of alphanumeric characters, lowercased, and a `.`
/// or `,` between two ASCII digits joins the run, so `E42` is the token `e42`, `3.3V` is
/// `3.3v`, and `GPIO-21` is the tokens `gpio` and `21`. It has no public constructor: a
/// [`Knowledge`](crate::Knowledge) store builds one with
/// [`with_lexical_index`](crate::Knowledge::with_lexical_index) and feeds it on every
/// insertion. The index grows with the store and has no hard cap; read its cost with
/// [`heap_size`](Self::heap_size).
#[derive(Debug, Clone)]
pub struct LexicalIndex {
    config: LexicalConfig,
    /// The distinct lowercased terms, sorted.
    terms: Vec<Box<str>>,
    /// The `(entry, term frequency)` pairs of each term, in the order of `terms`.
    postings: Vec<Vec<(u32, u16)>>,
    /// The number of tokens of each entry.
    lengths: Vec<u32>,
    total_length: u64,
}

impl LexicalIndex {
    /// Creates an empty index.
    pub(crate) const fn new(config: LexicalConfig) -> Self {
        Self {
            config,
            terms: Vec::new(),
            postings: Vec::new(),
            lengths: Vec::new(),
            total_length: 0,
        }
    }

    /// Returns the configuration the index was built with.
    #[must_use]
    pub const fn config(&self) -> LexicalConfig {
        self.config
    }

    /// Returns the number of indexed entries.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.lengths.len()
    }

    /// Returns `true` when the index holds no entries.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.lengths.is_empty()
    }

    /// Returns the number of distinct terms.
    #[must_use]
    pub const fn terms(&self) -> usize {
        self.terms.len()
    }

    /// Returns the bytes of heap the index holds.
    ///
    /// It adds up the capacities of the term strings, the posting lists, and the entry
    /// lengths, so it is the memory the index costs next to the vector index.
    #[must_use]
    pub fn heap_size(&self) -> usize {
        let terms = self.terms.capacity() * size_of::<Box<str>>()
            + self.terms.iter().map(|term| term.len()).sum::<usize>();
        let postings = self.postings.capacity() * size_of::<Vec<(u32, u16)>>()
            + self
                .postings
                .iter()
                .map(|posting| posting.capacity() * size_of::<(u32, u16)>())
                .sum::<usize>();
        terms + postings + self.lengths.capacity() * size_of::<u32>()
    }

    /// Indexes `text` as the next entry.
    pub(crate) fn insert(&mut self, text: &str) {
        let entry = u32::try_from(self.lengths.len()).expect("fewer than 2^32 entries");
        let mut length = 0_u32;
        let mut lowered = String::new();
        for token in tokens(text) {
            lowered.clear();
            lowered.extend(token.chars().flat_map(char::to_lowercase));
            let position = match self.terms.binary_search_by(|term| (**term).cmp(&*lowered)) {
                Ok(position) => position,
                Err(position) => {
                    self.terms.insert(position, lowered.as_str().into());
                    self.postings.insert(position, Vec::new());
                    position
                }
            };
            let posting = &mut self.postings[position];
            match posting.last_mut() {
                Some((last, frequency)) if *last == entry => {
                    *frequency = frequency.saturating_add(1);
                }
                _ => posting.push((entry, 1)),
            }
            length = length.saturating_add(1);
        }
        self.lengths.push(length);
        self.total_length += u64::from(length);
    }

    /// Fills `scratch.scores` with the BM25 score of `query` for every entry.
    ///
    /// Query terms are deduplicated and terms the index does not know are ignored, so a
    /// query without known terms scores every entry `0.0`. A warm `scratch` does not
    /// allocate.
    pub(crate) fn score_into(&self, query: &str, scratch: &mut LexicalScratch) {
        scratch.scores.clear();
        scratch.scores.resize(self.len(), 0.0);
        scratch.seen.clear();
        let bytes = self.terms.len().div_ceil(8);
        scratch.seen.reserve_exact(bytes);
        scratch.seen.resize(bytes, 0);
        if self.is_empty() {
            return;
        }
        let entries = self.len() as f32;
        let average = self.total_length as f32 / entries;
        for token in tokens(query) {
            let Ok(term) = self
                .terms
                .binary_search_by(|term| cmp_folded(token, term).reverse())
            else {
                continue;
            };
            let byte = &mut scratch.seen[term / 8];
            let mask = 1 << (term % 8);
            if *byte & mask != 0 {
                continue;
            }
            *byte |= mask;
            let posting = &self.postings[term];
            let frequency_of_term = posting.len() as f32;
            let idf =
                libm::logf(1.0 + (entries - frequency_of_term + 0.5) / (frequency_of_term + 0.5));
            for &(entry, frequency) in posting {
                let frequency = f32::from(frequency);
                let length = self.lengths[entry as usize] as f32;
                let norm = K1 * (1.0 - B + B * length / average);
                scratch.scores[entry as usize] += idf * frequency * (K1 + 1.0) / (frequency + norm);
            }
        }
    }
}

/// Buffers a lexical or hybrid search works in.
///
/// Pass one to [`SearchQuery::lexical_scratch`](crate::SearchQuery::lexical_scratch) and
/// reuse it across searches. Warm it with the largest candidate pool you need. On the
/// same store, changing the query terms, filter, hint or fusion no longer grows the buffers.
#[derive(Debug, Default)]
pub struct LexicalScratch {
    pub(crate) scores: Vec<f32>,
    seen: Vec<u8>,
    pub(crate) candidates: Vec<Candidate>,
}

impl LexicalScratch {
    /// Creates empty buffers.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            scores: Vec::new(),
            seen: Vec::new(),
            candidates: Vec::new(),
        }
    }
}

/// Splits `text` into the slices that make up its tokens.
pub(crate) fn tokens(text: &str) -> Tokens<'_> {
    Tokens { text, position: 0 }
}

/// The iterator behind [`tokens`].
#[derive(Debug)]
pub(crate) struct Tokens<'a> {
    text: &'a str,
    position: usize,
}

impl<'a> Iterator for Tokens<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let text = self.text;
        let base = self.position;
        let mut chars = text[base..]
            .char_indices()
            .map(|(offset, c)| (base + offset, c))
            .peekable();
        let (start, first) = chars.find(|&(_, c)| c.is_alphanumeric())?;
        let mut end = start + first.len_utf8();
        let mut previous = first;
        while let Some(&(at, c)) = chars.peek() {
            let joins = matches!(c, '.' | ',')
                && previous.is_ascii_digit()
                && text[at + 1..]
                    .chars()
                    .next()
                    .is_some_and(|next| next.is_ascii_digit());
            if !c.is_alphanumeric() && !joins {
                break;
            }
            previous = c;
            end = at + c.len_utf8();
            chars.next();
        }
        self.position = end;
        Some(&text[start..end])
    }
}

/// Compares a raw token with a lowercased term without allocating.
fn cmp_folded(token: &str, term: &str) -> Ordering {
    token.chars().flat_map(char::to_lowercase).cmp(term.chars())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_keep_codes_numbers_and_units_whole() {
        let got: Vec<&str> =
            tokens("Error E42: set GPIO-21 to 3.3V, 7mm/s, 1,5 bar. Größe end.").collect();
        assert_eq!(
            got,
            [
                "Error", "E42", "set", "GPIO", "21", "to", "3.3V", "7mm", "s", "1,5", "bar",
                "Größe", "end"
            ]
        );
    }

    #[test]
    fn lexical_matches_codes_case_insensitively() {
        let mut index = LexicalIndex::new(LexicalConfig::default());
        index.insert("Error E42 means the motor is hot.");
        index.insert("Error E43 means the water is hot.");
        let mut scratch = LexicalScratch::new();
        index.score_into("e42", &mut scratch);
        assert!(scratch.scores[0] > 0.0);
        assert_eq!(scratch.scores[1], 0.0);
        index.score_into("GRÖSSE", &mut scratch);
        assert_eq!(scratch.scores, [0.0, 0.0]);
    }

    #[test]
    fn bm25_matches_the_reference_formula() {
        // N = 3, "pump" in entries 0 and 2, lengths 2, 1, 4, avgdl = 7 / 3.
        let mut index = LexicalIndex::new(LexicalConfig::default());
        index.insert("pump pump");
        index.insert("valve");
        index.insert("pump valve seal ring");
        let mut scratch = LexicalScratch::new();
        index.score_into("pump PUMP", &mut scratch);
        let idf = libm::logf(1.0 + (3.0 - 2.0 + 0.5) / (2.0 + 0.5));
        let bm25 =
            |tf: f32, len: f32| idf * tf * 2.2 / (tf + 1.2 * (0.25 + 0.75 * len / (7.0 / 3.0)));
        for (got, want) in scratch
            .scores
            .iter()
            .zip([bm25(2.0, 2.0), 0.0, bm25(1.0, 4.0)])
        {
            assert!((got - want).abs() < 1e-6, "got {got}, want {want}");
        }
        assert_eq!((index.len(), index.terms()), (3, 4));
    }

    #[test]
    fn unknown_or_empty_queries_score_zero() {
        let mut index = LexicalIndex::new(LexicalConfig::default());
        index.insert("pump");
        let mut scratch = LexicalScratch::new();
        for query in ["", "  ,. ", "valve"] {
            index.score_into(query, &mut scratch);
            assert_eq!(scratch.scores, [0.0], "{query:?}");
        }
    }

    #[test]
    fn heap_size_counts_reserved_buffers_across_posting_growth() {
        let mut index = LexicalIndex::new(LexicalConfig::default());
        index.insert("E42 motor");
        let initial = index.postings[0].capacity();
        for _ in 0..=initial {
            let bytes = index.terms.capacity() * size_of::<Box<str>>()
                + "e42".len()
                + "motor".len()
                + index.postings.capacity() * size_of::<Vec<(u32, u16)>>()
                + (index.postings[0].capacity() + index.postings[1].capacity())
                    * size_of::<(u32, u16)>()
                + index.lengths.capacity() * size_of::<u32>();
            assert_eq!(index.heap_size(), bytes);
            index.insert("E42 motor");
        }
        assert_eq!(index.terms(), 2);
        assert!(index.postings[0].capacity() > initial);
    }
}
