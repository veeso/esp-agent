//! A bounded BM25 index that keeps codes, numbers, and units whole.

use alloc::boxed::Box;
use alloc::collections::TryReserveError;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::mem::size_of;

use crate::fusion::Candidate;

/// Saturation of the term frequency in the BM25 formula.
const K1: f32 = 1.2;
/// Strength of the length normalization in the BM25 formula.
const B: f32 = 0.75;

/// The packed BM25 section does not fit in the artifact.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackedLexicalTooLarge;

/// How a [`LexicalIndex`] and the searches that use it are sized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexicalConfig {
    /// The number of candidates each branch of a lexical or hybrid search keeps.
    ///
    /// A search keeps the larger of this value and its `top_k`, never more than the
    /// number of indexed entries. The default is 32.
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
/// `3.3v`, and `GPIO-21` is the tokens `gpio` and `21`. The index keeps the lowercased terms
/// and their postings and never the source strings, so a consumer that does not store its
/// texts can still rank by them. Entries are numbered in the order they were inserted, and
/// a row of a vector index is the same entry when both are fed in step. The index grows
/// with the entries and has no hard cap; read its cost with [`heap_size`](Self::heap_size).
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
    fingerprint: LexicalFingerprint,
}

/// The ordered text fingerprint of a postings list, computed without retaining its source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexicalFingerprint(u64);

impl LexicalFingerprint {
    /// Starts an FNV-1a 64 fingerprint at its offset basis.
    #[must_use]
    pub const fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    /// Writes a fragment of the current row.
    pub fn write(&mut self, text: &str) {
        for &byte in text.as_bytes() {
            self.write_byte(byte);
        }
    }

    /// Ends the current row, including when it was empty.
    pub fn end_row(&mut self) {
        // This byte can never occur in UTF-8 text.
        self.write_byte(0xff);
    }

    fn write_byte(&mut self, byte: u8) {
        self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    }
}

impl Default for LexicalFingerprint {
    fn default() -> Self {
        Self::new()
    }
}

impl LexicalIndex {
    /// Creates an empty index.
    #[must_use]
    pub const fn new(config: LexicalConfig) -> Self {
        Self {
            config,
            terms: Vec::new(),
            postings: Vec::new(),
            lengths: Vec::new(),
            total_length: 0,
            fingerprint: LexicalFingerprint::new(),
        }
    }

    /// Returns the ordered fingerprint of the original text rows.
    #[doc(hidden)]
    #[must_use]
    pub const fn fingerprint(&self) -> LexicalFingerprint {
        self.fingerprint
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
    ///
    /// # Panics
    ///
    /// Panics when the index already holds 2^32 entries.
    pub fn insert(&mut self, text: &str) {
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
        self.fingerprint.write(text);
        self.fingerprint.end_row();
    }

    /// Indexes `text` as the next entry, reporting a failed allocation instead of aborting.
    ///
    /// Every buffer the entry needs is reserved before the index changes, so on an error the
    /// index still holds the same entries and the same terms. Buffers that already existed
    /// may keep the spare capacity they gained.
    ///
    /// # Errors
    ///
    /// Returns the [`TryReserveError`] of the first reservation that failed.
    ///
    /// # Panics
    ///
    /// Panics when the index already holds 2^32 entries.
    pub fn try_insert(&mut self, text: &str) -> Result<(), TryReserveError> {
        let entry = u32::try_from(self.lengths.len()).expect("fewer than 2^32 entries");
        // Pass 1: the distinct terms of the text with their frequencies and, for the terms
        // the index does not know yet, the posting list they will start.
        let mut local: Vec<Pending> = Vec::new();
        let mut length = 0_u32;
        let mut lowered = String::new();
        for token in tokens(text) {
            lowered.clear();
            // Lowercasing grows a character by at most one and a half times.
            lowered.try_reserve(token.len().saturating_mul(3))?;
            lowered.extend(token.chars().flat_map(char::to_lowercase));
            length = length.saturating_add(1);
            match local.binary_search_by(|pending| pending.term.as_str().cmp(&lowered)) {
                Ok(position) => {
                    local[position].frequency = local[position].frequency.saturating_add(1);
                }
                Err(position) => {
                    let mut term = String::new();
                    term.try_reserve_exact(lowered.len())?;
                    term.push_str(&lowered);
                    local.try_reserve(1)?;
                    local.insert(
                        position,
                        Pending {
                            term,
                            frequency: 1,
                            posting: Vec::new(),
                        },
                    );
                }
            }
        }
        // Pass 2: reserve every buffer the mutation grows.
        let mut new_terms = 0;
        for pending in &mut local {
            match self
                .terms
                .binary_search_by(|known| (**known).cmp(pending.term.as_str()))
            {
                Ok(position) => self.postings[position].try_reserve(1)?,
                Err(_) => {
                    new_terms += 1;
                    pending.posting.try_reserve(1)?;
                    pending.posting.push((entry, pending.frequency));
                }
            }
        }
        self.terms.try_reserve(new_terms)?;
        self.postings.try_reserve(new_terms)?;
        self.lengths.try_reserve(1)?;
        // Pass 3: nothing below allocates.
        for pending in local {
            match self
                .terms
                .binary_search_by(|known| (**known).cmp(pending.term.as_str()))
            {
                Ok(position) => self.postings[position].push((entry, pending.frequency)),
                Err(position) => {
                    self.terms.insert(position, pending.term.into_boxed_str());
                    self.postings.insert(position, pending.posting);
                }
            }
        }
        self.lengths.push(length);
        self.total_length += u64::from(length);
        self.fingerprint.write(text);
        self.fingerprint.end_row();
        Ok(())
    }

    /// Indexes a batch of texts in order, committing all rows together.
    ///
    /// On failure the entries, terms, and document statistics stay the same. Existing
    /// buffers can retain additional capacity from successful reservations.
    ///
    /// # Errors
    ///
    /// Returns the [`TryReserveError`] of the first reservation that fails.
    ///
    /// # Panics
    ///
    /// Panics if the batch would take the index past 2^32 entries.
    #[doc(hidden)]
    pub fn try_insert_batch(&mut self, texts: &[&str]) -> Result<(), TryReserveError> {
        match texts {
            [] => return Ok(()),
            [text] => return self.try_insert(text),
            _ => {}
        }
        let first = u32::try_from(self.len()).expect("fewer than 2^32 entries");
        assert!(
            texts.len() - 1 <= (u32::MAX - first) as usize,
            "batch fits in 2^32 entries"
        );

        let mut batch = Self::new(self.config);
        batch.fingerprint = self.fingerprint;
        for text in texts {
            batch.try_insert(text)?;
        }

        let mut new_terms = 0;
        for (term, posting) in batch.terms.iter().zip(&batch.postings) {
            match self.terms.binary_search(term) {
                Ok(position) => self.postings[position].try_reserve(posting.len())?,
                Err(_) => new_terms += 1,
            }
        }
        self.terms.try_reserve(new_terms)?;
        self.postings.try_reserve(new_terms)?;
        self.lengths.try_reserve(batch.len())?;

        // Move new posting lists into the index and append to existing lists after all
        // reservations have succeeded. Each staged entry is relative to the batch.
        for (term, mut posting) in batch.terms.into_iter().zip(batch.postings) {
            for (entry, _) in &mut posting {
                *entry += first;
            }
            match self.terms.binary_search(&term) {
                Ok(position) => {
                    for entry in posting {
                        self.postings[position].push(entry);
                    }
                }
                Err(position) => {
                    self.terms.insert(position, term);
                    self.postings.insert(position, posting);
                }
            }
        }
        for length in batch.lengths {
            self.lengths.push(length);
        }
        self.total_length += batch.total_length;
        self.fingerprint = batch.fingerprint;
        Ok(())
    }

    /// Returns the packed BM25 section length without writing any bytes.
    ///
    /// # Errors
    ///
    /// Returns [`PackedLexicalTooLarge`] if the section or its end after `prefix` bytes
    /// cannot be represented.
    #[doc(hidden)]
    pub fn packed_size(&self, prefix: usize) -> Result<usize, PackedLexicalTooLarge> {
        self.packed_shape(prefix).map(|(len, _)| len)
    }

    /// Returns the packed section length and posting count.
    fn packed_shape(&self, prefix: usize) -> Result<(usize, usize), PackedLexicalTooLarge> {
        let pairs = self
            .postings
            .iter()
            .map(Vec::len)
            .try_fold(0, usize::checked_add)
            .ok_or(PackedLexicalTooLarge)?;
        let term_bytes = self
            .terms
            .iter()
            .map(|term| term.len())
            .try_fold(0, usize::checked_add)
            .ok_or(PackedLexicalTooLarge)?;
        let len = packed_len(
            prefix,
            self.lengths.len(),
            self.terms.len(),
            pairs,
            term_bytes,
        )
        .ok_or(PackedLexicalTooLarge)?;
        Ok((len, pairs))
    }

    /// Appends the index as a packed BM25 section to `out`.
    ///
    /// The layout is little-endian and independent of the native layout of Rust types, so a
    /// [`PackedLexicalIndex`](crate::_private::PackedLexicalIndex) scores from the bytes
    /// exactly as this index scores from its heap. A `candidates` value that does not fit
    /// 32 bits is stored as `u32::MAX`, which a search treats the same way.
    ///
    /// # Errors
    ///
    /// Returns [`PackedLexicalTooLarge`] without changing `out` if the section or the
    /// resulting artifact cannot be represented.
    #[doc(hidden)]
    pub fn encode_packed(&self, out: &mut Vec<u8>) -> Result<(), PackedLexicalTooLarge> {
        let (len, pairs) = self.packed_shape(out.len())?;
        out.reserve_exact(len);
        // The encoded length bounds every count and cumulative offset below.
        let candidates = u32::try_from(self.config.candidates).unwrap_or(u32::MAX);
        for value in [
            candidates,
            self.lengths.len() as u32,
            self.terms.len() as u32,
            pairs as u32,
        ] {
            out.extend(value.to_le_bytes());
        }
        out.extend(self.total_length.to_le_bytes());
        for length in &self.lengths {
            out.extend(length.to_le_bytes());
        }
        let mut at = 0_usize;
        out.extend(0_u32.to_le_bytes());
        for term in &self.terms {
            at += term.len();
            out.extend((at as u32).to_le_bytes());
        }
        let mut at = 0_usize;
        out.extend(0_u32.to_le_bytes());
        for posting in &self.postings {
            at += posting.len();
            out.extend((at as u32).to_le_bytes());
        }
        for &(entry, frequency) in self.postings.iter().flatten() {
            out.extend(entry.to_le_bytes());
            out.extend(frequency.to_le_bytes());
        }
        for term in &self.terms {
            out.extend(term.as_bytes());
        }
        Ok(())
    }
}

/// Sizes the header, entry lengths, two offset tables, postings, and term bytes.
fn packed_len(
    prefix: usize,
    entries: usize,
    terms: usize,
    pairs: usize,
    term_bytes: usize,
) -> Option<usize> {
    let len = 24_usize
        .checked_add(entries.checked_mul(4)?)?
        .checked_add(terms.checked_add(1)?.checked_mul(8)?)?
        .checked_add(pairs.checked_mul(6)?)?
        .checked_add(term_bytes)?;
    let total = prefix.checked_add(len)?;
    (total <= (u32::MAX as usize).min(isize::MAX as usize)).then_some(len)
}

/// A store of BM25 postings that scores a query for every entry.
///
/// [`LexicalIndex`] scores from the heap and
/// [`PackedLexicalIndex`](crate::_private::PackedLexicalIndex) scores from bytes in place,
/// both through the same arithmetic.
#[doc(hidden)]
pub trait LexicalSource {
    /// Returns the configuration the postings were built with.
    fn config(&self) -> LexicalConfig;

    /// Returns the number of indexed entries.
    fn len(&self) -> usize;

    /// Returns `true` when there are no entries.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Fills `scratch.scores` with the BM25 score of `query` for every entry.
    ///
    /// Query terms are deduplicated and terms the postings do not know are ignored, so a
    /// query without known terms scores every entry `0.0`. A warm `scratch` does not
    /// allocate.
    fn score_into(&self, query: &str, scratch: &mut LexicalScratch);
}

impl LexicalSource for LexicalIndex {
    fn config(&self) -> LexicalConfig {
        self.config
    }

    fn len(&self) -> usize {
        self.lengths.len()
    }

    fn score_into(&self, query: &str, scratch: &mut LexicalScratch) {
        score(self, query, scratch);
    }
}

impl Postings for LexicalIndex {
    fn entries(&self) -> usize {
        self.lengths.len()
    }

    fn total_length(&self) -> u64 {
        self.total_length
    }

    fn term_count(&self) -> usize {
        self.terms.len()
    }

    fn term_bytes(&self, position: usize) -> &[u8] {
        self.terms[position].as_bytes()
    }

    fn posting_len(&self, term: usize) -> usize {
        self.postings[term].len()
    }

    fn posting(&self, term: usize) -> impl Iterator<Item = (u32, u16)> {
        self.postings[term].iter().copied()
    }

    fn entry_length(&self, entry: usize) -> u32 {
        self.lengths[entry]
    }
}

/// The reads that BM25 scoring needs, shared by the heap and the packed postings.
pub(crate) trait Postings {
    /// The number of indexed entries.
    fn entries(&self) -> usize;
    /// The number of tokens of all entries.
    fn total_length(&self) -> u64;
    /// The number of distinct terms.
    fn term_count(&self) -> usize;
    /// The UTF-8 bytes of the lowercased term at `position` in sorted order.
    fn term_bytes(&self, position: usize) -> &[u8];
    /// The number of entries of the posting list of `term`.
    fn posting_len(&self, term: usize) -> usize;
    /// The `(entry, term frequency)` pairs of `term`, by increasing entry.
    fn posting(&self, term: usize) -> impl Iterator<Item = (u32, u16)>;
    /// The number of tokens of `entry`.
    fn entry_length(&self, entry: usize) -> u32;
}

/// Scores `query` against `postings`, one BM25 score per entry, in `scratch.scores`.
pub(crate) fn score<P: Postings>(postings: &P, query: &str, scratch: &mut LexicalScratch) {
    let entries = postings.entries();
    scratch.scores.clear();
    scratch.scores.resize(entries, 0.0);
    scratch.seen.clear();
    let bytes = postings.term_count().div_ceil(8);
    scratch.seen.reserve_exact(bytes);
    scratch.seen.resize(bytes, 0);
    if entries == 0 {
        return;
    }
    let entries = entries as f32;
    let average = postings.total_length() as f32 / entries;
    for token in tokens(query) {
        let Some(term) = find_term(postings, token) else {
            continue;
        };
        let byte = &mut scratch.seen[term / 8];
        let mask = 1 << (term % 8);
        if *byte & mask != 0 {
            continue;
        }
        *byte |= mask;
        let frequency_of_term = postings.posting_len(term) as f32;
        let idf = libm::logf(1.0 + (entries - frequency_of_term + 0.5) / (frequency_of_term + 0.5));
        for (entry, frequency) in postings.posting(term) {
            let frequency = f32::from(frequency);
            let length = postings.entry_length(entry as usize) as f32;
            let norm = K1 * (1.0 - B + B * length / average);
            scratch.scores[entry as usize] += idf * frequency * (K1 + 1.0) / (frequency + norm);
        }
    }
}

/// Finds the position of the term that is `token` lowercased.
fn find_term<P: Postings>(postings: &P, token: &str) -> Option<usize> {
    let (mut low, mut high) = (0, postings.term_count());
    while low < high {
        let middle = low + (high - low) / 2;
        match cmp_folded(token, postings.term_bytes(middle)) {
            Ordering::Less => high = middle,
            Ordering::Greater => low = middle + 1,
            Ordering::Equal => return Some(middle),
        }
    }
    None
}

/// A term of a text that [`LexicalIndex::try_insert`] has prepared but not yet added.
#[derive(Debug)]
struct Pending {
    term: String,
    frequency: u16,
    /// The posting list of a term the index does not know yet, empty otherwise.
    posting: Vec<(u32, u16)>,
}

/// Buffers a lexical or hybrid ranking works in.
///
/// Pass one to a search that takes it and reuse it across searches. Warm it with the largest
/// candidate pool you need. On the same index, changing the query terms, filter, hint or
/// fusion no longer grows the buffers.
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
pub fn tokens(text: &str) -> Tokens<'_> {
    Tokens { text, position: 0 }
}

/// The iterator behind [`tokens`].
#[derive(Debug)]
pub struct Tokens<'a> {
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

/// Compares a raw token with a lowercased term in lexicographic UTF-8 byte order.
fn cmp_folded(token: &str, term: &[u8]) -> Ordering {
    token
        .chars()
        .flat_map(char::to_lowercase)
        .flat_map(|ch| {
            let mut bytes = [0; 4];
            let len = ch.encode_utf8(&mut bytes).len();
            bytes.into_iter().take(len)
        })
        .cmp(term.iter().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_length_rejects_oversize_sections_and_artifacts() {
        let limit = (u32::MAX as usize).min(isize::MAX as usize);
        assert_eq!(packed_len(0, 2, 2, 3, 9), Some(83));
        assert_eq!(packed_len(limit - 32, 0, 0, 0, 0), Some(32));
        assert_eq!(packed_len(limit - 31, 0, 0, 0, 0), None);
        assert_eq!(packed_len(0, 0, 0, 0, limit), None);
        assert_eq!(packed_len(0, 0, 0, limit, 0), None);
        assert_eq!(packed_len(0, usize::MAX, 0, 0, 0), None);
        assert_eq!(packed_len(0, 0, usize::MAX, 0, 0), None);
    }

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
