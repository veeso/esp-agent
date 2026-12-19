//! A `no_std` BERT WordPiece tokenizer.

use alloc::collections::TryReserveError;
use alloc::string::String;
use alloc::vec::Vec;

use unicode_normalization::char::{canonical_combining_class, decompose_canonical};
use unicode_properties::{GeneralCategory, GeneralCategoryGroup, UnicodeGeneralCategory};

use crate::scratch::Scratch;

const CONTINUING_PREFIX: &str = "##";

fn read_u32(blob: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([blob[at], blob[at + 1], blob[at + 2], blob[at + 3]])
}

/// A read-only vocabulary stored as a sorted, offset-indexed blob.
///
/// Layout (little-endian): `u32 count`, `count x u32` entry offsets ordered by token
/// bytes, then entries made of `u32 id`, `u8 len`, token bytes.
#[derive(Clone, Copy)]
pub(crate) struct Vocab<B> {
    blob: B,
}

impl<B: AsRef<[u8]>> core::fmt::Debug for Vocab<B> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Vocab")
            .field("blob_bytes", &self.blob.as_ref().len())
            .finish()
    }
}

impl<'a> Vocab<&'a [u8]> {
    /// Wraps `blob`, which must follow the layout described on [`Vocab`].
    pub const fn new(blob: &'a [u8]) -> Self {
        Self { blob }
    }

    /// Returns `true` when `blob` follows the layout described on [`Vocab`] for a table of
    /// `vocab_size` rows, so that lookups in it cannot read out of bounds.
    ///
    /// Every entry must lie after the offset array, hold a UTF-8 token that fits in the blob and
    /// a unique id inside the table, and tokens must be unique and in increasing byte order, which
    /// the binary search relies on.
    pub fn validate(blob: &[u8], vocab_size: usize) -> bool {
        let Some(count) = blob
            .first_chunk::<4>()
            .map(|count| u32::from_le_bytes(*count))
        else {
            return false;
        };
        let count = count as usize;
        let Some(entries_start) = count
            .checked_mul(4)
            .and_then(|offsets| offsets.checked_add(4))
        else {
            return false;
        };
        if count != vocab_size || entries_start > blob.len() {
            return false;
        }
        let mut previous: Option<&[u8]> = None;
        for index in 0..count {
            let off = read_u32(blob, 4 + 4 * index) as usize;
            let Some(token_start) = off.checked_add(5).filter(|&start| start <= blob.len()) else {
                return false;
            };
            if off < entries_start || read_u32(blob, off) as usize >= vocab_size {
                return false;
            }
            let Some(token) = blob.get(token_start..token_start + blob[off + 4] as usize) else {
                return false;
            };
            if core::str::from_utf8(token).is_err()
                || previous.is_some_and(|before| before >= token)
            {
                return false;
            }
            previous = Some(token);
        }

        // Check a window of row IDs per pass to bound the stack usage for large models.
        const WINDOW: usize = 4096;
        for base in (0..count).step_by(WINDOW) {
            let mut seen = [0u8; WINDOW / 8];
            for index in 0..count {
                let off = read_u32(blob, 4 + 4 * index) as usize;
                let id = (read_u32(blob, off) as usize).wrapping_sub(base);
                if id < WINDOW {
                    let mask = 1 << (id % 8);
                    if seen[id / 8] & mask != 0 {
                        return false;
                    }
                    seen[id / 8] |= mask;
                }
            }
        }
        true
    }

    /// Returns the blob this vocabulary reads in place.
    pub const fn blob(&self) -> &'a [u8] {
        self.blob
    }

    /// Returns the number of tokens in the vocabulary.
    ///
    /// # Panics
    ///
    /// Panics if the blob lacks the four-byte token count.
    pub fn len(&self) -> usize {
        read_u32(self.blob, 0) as usize
    }

    fn entry(&self, index: usize) -> (&[u8], u32) {
        let off = read_u32(self.blob, 4 + 4 * index) as usize;
        let id = read_u32(self.blob, off);
        let len = self.blob[off + 4] as usize;
        (&self.blob[off + 5..off + 5 + len], id)
    }

    /// Returns the id of `token`, if it is in the vocabulary.
    ///
    /// # Panics
    ///
    /// May panic if the count, offsets, or token entries read during lookup
    /// extend past the blob.
    #[cfg(test)]
    pub fn get(&self, token: &str) -> Option<u32> {
        self.get_piece(false, token)
    }

    /// Returns the id of `piece` with the `##` continuation prefix when `continuation` is
    /// set, if that token is in the vocabulary.
    ///
    /// The key is compared as a chain of bytes, so no string is built for the lookup.
    ///
    /// # Panics
    ///
    /// May panic if the count, offsets, or token entries read during lookup
    /// extend past the blob.
    pub fn get_piece(&self, continuation: bool, piece: &str) -> Option<u32> {
        let prefix = if continuation { CONTINUING_PREFIX } else { "" };
        let key = prefix.bytes().chain(piece.bytes());
        let (mut lo, mut hi) = (0, self.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let (candidate, id) = self.entry(mid);
            match candidate.iter().copied().cmp(key.clone()) {
                core::cmp::Ordering::Equal => return Some(id),
                core::cmp::Ordering::Less => lo = mid + 1,
                core::cmp::Ordering::Greater => hi = mid,
            }
        }
        None
    }
}

/// BERT-style WordPiece tokenizer that reads its vocabulary in place.
///
/// It implements one fixed pipeline, the one potion-2M declares in its `tokenizer.json`. The
/// pipeline of a model's `tokenizer.json` is not read, so a model must use the same one:
///
/// 1. `BertNormalizer` (`clean_text`, `handle_chinese_chars`, accent stripping, lowercasing)
/// 2. `BertPreTokenizer` (split on whitespace, isolate every punctuation character)
/// 3. `WordPiece` (greedy longest-match-first, `##` continuation prefix, whole word
///    becomes `[UNK]` if any piece is missing or if it is longer than the word limit)
///
/// No special tokens are added, which is what static (Model2Vec) embedding models expect.
///
/// The vocabulary is **not** parsed or copied: the [`model!`](crate::model!) macro compiles
/// it into a sorted binary blob that is binary-searched where it lives. The backing byte
/// slice is usually static, but can also borrow the vocabulary of a loaded image.
#[derive(Debug, Clone, Copy)]
pub struct WordPieceTokenizer<B: AsRef<[u8]> = &'static [u8]> {
    vocab: Vocab<B>,
    unk_id: u32,
    max_chars_per_word: usize,
    max_length: usize,
}

impl<'a> WordPieceTokenizer<&'a [u8]> {
    /// Creates a tokenizer over `vocab`.
    ///
    /// * `unk_id`: the id of the `[UNK]` token.
    /// * `max_chars_per_word`: words longer than this (in chars) become `[UNK]`.
    /// * `max_length`: truncation, counted in tokens (including `[UNK]`s), like the
    ///   reference implementation which truncates before `[UNK]`s are removed.
    pub(crate) const fn new(
        vocab: Vocab<&'a [u8]>,
        unk_id: u32,
        max_chars_per_word: usize,
        max_length: usize,
    ) -> Self {
        Self {
            vocab,
            unk_id,
            max_chars_per_word,
            max_length,
        }
    }

    /// Returns the id of the `[UNK]` token.
    #[must_use]
    pub const fn unk_id(&self) -> u32 {
        self.unk_id
    }

    /// Returns the truncation, in tokens, applied by [`encode`](Self::encode).
    #[must_use]
    pub const fn max_length(&self) -> usize {
        self.max_length
    }

    /// Tokenizes `text` and returns its token ids, **without** the `[UNK]` ids
    /// (a static embedding model ignores them).
    pub fn encode(&self, text: &str) -> Vec<u32> {
        let mut ids = Vec::new();
        self.encode_parts(text, &mut NormalizedText::new(), &mut ids, false);
        ids
    }

    /// Like [`encode`](Self::encode), but keeps `[UNK]` ids in the output.
    pub fn encode_with_unk(&self, text: &str) -> Vec<u32> {
        let mut ids = Vec::new();
        self.encode_parts(text, &mut NormalizedText::new(), &mut ids, true);
        ids
    }

    /// Like [`encode`](Self::encode), but works in the buffers of `scratch`.
    ///
    /// The returned ids stay valid until `scratch` is used again. A warm `scratch` makes the
    /// call allocation-free.
    pub fn encode_with<'s>(&self, text: &str, scratch: &'s mut Scratch) -> &'s [u32] {
        let Scratch {
            normalized, ids, ..
        } = scratch;
        self.encode_parts(text, normalized, ids, false);
        ids
    }

    /// Replaces `ids` with the token IDs for `text`, using `normalized` as scratch.
    ///
    /// Splits the normalized text into words and tokenizes each word.
    /// Example: "hello, world" -> words "hello" "," "world" -> one `word_piece` call each.
    pub(crate) fn encode_parts(
        &self,
        text: &str,
        normalized: &mut NormalizedText,
        ids: &mut Vec<u32>,
        keep_unk: bool,
    ) {
        self.encode_parts_with::<false>(text, normalized, ids, keep_unk)
            .expect("infallible tokenization");
    }

    /// Like `encode_parts` but reports a refused scratch reservation.
    pub(crate) fn try_encode_parts(
        &self,
        text: &str,
        normalized: &mut NormalizedText,
        ids: &mut Vec<u32>,
    ) -> Result<(), TryReserveError> {
        self.encode_parts_with::<true>(text, normalized, ids, false)
    }

    fn encode_parts_with<const FALLIBLE: bool>(
        &self,
        text: &str,
        normalized: &mut NormalizedText,
        ids: &mut Vec<u32>,
        keep_unk: bool,
    ) -> Result<(), TryReserveError> {
        ids.clear();
        let mut remaining = self.max_length;
        let mut rest = text;
        while remaining > 0 && !rest.is_empty() {
            // Normalize a window ending at a guaranteed BERT word boundary. Keep
            // an entire WordPiece word together so that an unknown suffix can
            // still roll back every token of that word.
            const WINDOW_BYTES: usize = 256;
            let probe = rest.floor_char_boundary(WINDOW_BYTES);
            let end = rest[probe..]
                .char_indices()
                .find(|&(_, c)| {
                    c.is_ascii_punctuation()
                        || ((c.is_whitespace() || is_chinese_char(c)) && !is_control(c))
                })
                .map_or(rest.len(), |(offset, c)| probe + offset + c.len_utf8());
            let (window, tail) = rest.split_at(end);
            normalized.normalize_with::<FALLIBLE>(window)?;
            remaining =
                self.encode_normalized::<FALLIBLE>(&normalized.text, ids, remaining, keep_unk)?;
            rest = tail;
        }
        Ok(())
    }

    fn encode_normalized<const FALLIBLE: bool>(
        &self,
        text: &str,
        ids: &mut Vec<u32>,
        mut remaining: usize,
        keep_unk: bool,
    ) -> Result<usize, TryReserveError> {
        let mut encode_word = |word: &str| -> Result<bool, TryReserveError> {
            remaining -= self.word_piece::<FALLIBLE>(word, ids, remaining, keep_unk)?;
            Ok(remaining == 0)
        };
        // Byte index where the word currently being scanned began (None between words).
        let mut word_start: Option<usize> = None;

        // BertPreTokenizer: whitespace separates words and is dropped; every punctuation
        // character is a word of its own.
        for (i, c) in text.char_indices() {
            let is_space = c.is_whitespace();
            let is_punct = !is_space && is_bert_punctuation(c);
            if is_space || is_punct {
                // A separator ends the word we were scanning, if any.
                if let Some(start) = word_start.take()
                    && encode_word(&text[start..i])?
                {
                    return Ok(0);
                }
                // Punctuation is not just a separator: it is also a one-char word itself.
                if is_punct && encode_word(&text[i..i + c.len_utf8()])? {
                    return Ok(0);
                }
            } else if word_start.is_none() {
                // First ordinary char after a separator: a new word starts here.
                word_start = Some(i);
            }
        }
        // The text may end in the middle of a word (no trailing separator): flush it.
        if let Some(start) = word_start {
            encode_word(&text[start..])?;
        }
        Ok(remaining)
    }

    /// Greedy longest-match-first WordPiece over one pre-tokenized word.
    ///
    /// Repeatedly take the longest prefix of the remaining text that is in the vocab.
    /// Pieces after the first are looked up with a `##` prefix. Example, with
    /// "unaffable" and vocab {"un", "##aff", "##able"}:
    /// try "unaffable".."una" (miss) -> "un" (hit); then "##affable".."##af" (miss)
    /// -> "##aff" (hit); then "##able" (hit) => [un, ##aff, ##able].
    /// If at any point not even a single char matches, the *whole word* becomes [UNK].
    /// Returns how many tokens count toward truncation, including filtered unknown IDs.
    fn word_piece<const FALLIBLE: bool>(
        &self,
        word: &str,
        ids: &mut Vec<u32>,
        remaining: usize,
        keep_unk: bool,
    ) -> Result<usize, TryReserveError> {
        let mut consumed = 0;
        // Where this word's ids begin in `ids`, so we can roll them back on failure.
        let first_id = ids.len();
        // Too-long words are [UNK] without even trying.
        let mut ok = word.chars().count() <= self.max_chars_per_word;

        // `start..end` is the candidate piece (byte offsets into `word`).
        let mut start = 0;
        while ok && start < word.len() {
            // The blob encodes the complete vocabulary key length in one byte.
            let continuation = start != 0;
            let prefix_len = if continuation {
                CONTINUING_PREFIX.len()
            } else {
                0
            };
            let max_bytes = usize::from(u8::MAX) - prefix_len;
            let mut end = word.floor_char_boundary(start.saturating_add(max_bytes));
            let mut found = None;
            while end > start {
                if let Some(id) = self.vocab.get_piece(continuation, &word[start..end]) {
                    found = Some(id);
                    break;
                }
                // Shrink by one char (step back to a UTF-8 boundary, not a raw byte).
                end -= 1;
                while !word.is_char_boundary(end) {
                    end -= 1;
                }
            }
            match found {
                // Piece matched: emit it and continue after it.
                Some(id) => {
                    if consumed < remaining {
                        consumed += 1;
                        if keep_unk || id != self.unk_id {
                            if FALLIBLE {
                                ids.try_reserve(1)?;
                            }
                            ids.push(id);
                        }
                    }
                    start = end;
                }
                // Nothing matched, not even one char: give up on the whole word.
                None => ok = false,
            }
        }

        if !ok {
            // The whole word is unknown, not just the piece that failed.
            ids.truncate(first_id);
            if keep_unk {
                if FALLIBLE {
                    ids.try_reserve(1)?;
                }
                ids.push(self.unk_id);
            }
            return Ok(1);
        }
        Ok(consumed)
    }
}

/// Normalizes text for BERT WordPiece tokenization.
///
/// Cleans control characters and whitespace, pads Chinese characters with spaces,
/// lowercases letters, and strips accents.
pub fn normalize(text: &str) -> String {
    let mut normalized = NormalizedText {
        text: String::with_capacity(text.len() + text.len() / 8),
        ..NormalizedText::new()
    };
    normalized.normalize(text);
    normalized.text
}

/// Reusable storage for the normalized string and one run of combining marks.
#[derive(Debug, Default, Clone)]
pub(crate) struct NormalizedText {
    text: String,
    // Class, original position, and character. Position breaks ties in canonical order.
    marks: Vec<(u8, usize, char)>,
}

impl NormalizedText {
    pub(crate) const fn new() -> Self {
        Self {
            text: String::new(),
            marks: Vec::new(),
        }
    }

    fn normalize(&mut self, text: &str) {
        self.normalize_with::<false>(text)
            .expect("infallible normalization");
    }

    fn normalize_with<const FALLIBLE: bool>(&mut self, text: &str) -> Result<(), TryReserveError> {
        self.text.clear();
        self.marks.clear();
        for c in text
            .chars()
            .filter(|&c| c != '\0' && c != '\u{fffd}' && !is_control(c))
        {
            let c = if c.is_whitespace() { ' ' } else { c };
            let pad = is_chinese_char(c);
            if pad {
                self.push_decomposed::<FALLIBLE>(' ')?;
            }
            let mut result = Ok(());
            decompose_canonical(c, |part| {
                if result.is_ok() {
                    result = self.push_decomposed::<FALLIBLE>(part);
                }
            });
            result?;
            if pad {
                self.push_decomposed::<FALLIBLE>(' ')?;
            }
        }
        self.flush_marks::<FALLIBLE>()
    }

    fn push_decomposed<const FALLIBLE: bool>(&mut self, c: char) -> Result<(), TryReserveError> {
        let class = canonical_combining_class(c);
        // A starter ends the preceding run even when accent stripping discards it.
        if class == 0 {
            self.flush_marks::<FALLIBLE>()?;
        }
        if c.general_category() != GeneralCategory::NonspacingMark {
            if class == 0 {
                if FALLIBLE {
                    self.text
                        .try_reserve(c.to_lowercase().map(char::len_utf8).sum())?;
                }
                self.text.extend(c.to_lowercase());
            } else {
                if FALLIBLE {
                    self.marks.try_reserve(1)?;
                }
                self.marks.push((class, self.marks.len(), c));
            }
        }
        Ok(())
    }

    fn flush_marks<const FALLIBLE: bool>(&mut self) -> Result<(), TryReserveError> {
        if FALLIBLE {
            let bytes = self
                .marks
                .iter()
                .flat_map(|&(_, _, c)| c.to_lowercase())
                .map(char::len_utf8)
                .sum();
            self.text.try_reserve(bytes)?;
        }
        self.marks.sort_unstable();
        self.text
            .extend(self.marks.drain(..).flat_map(|(_, _, c)| c.to_lowercase()));
        Ok(())
    }
}

/// Control and other non-printing characters, except tab, newline and carriage return
/// (those are treated as whitespace).
fn is_control(c: char) -> bool {
    if matches!(c, '\t' | '\n' | '\r') {
        return false;
    }
    matches!(
        c.general_category(),
        GeneralCategory::Control
            | GeneralCategory::Format
            | GeneralCategory::Surrogate
            | GeneralCategory::PrivateUse
            | GeneralCategory::Unassigned
    )
}

/// ASCII punctuation/symbols (as BERT does) or any Unicode punctuation.
fn is_bert_punctuation(c: char) -> bool {
    c.is_ascii_punctuation() || c.general_category_group() == GeneralCategoryGroup::Punctuation
}

fn is_chinese_char(c: char) -> bool {
    matches!(c as u32,
        0x4E00..=0x9FFF
        | 0x3400..=0x4DBF
        | 0x20000..=0x2A6DF
        | 0x2A700..=0x2B73F
        | 0x2B740..=0x2B81F
        | 0x2B920..=0x2CEAF
        | 0xF900..=0xFAFF
        | 0x2F800..=0x2FA1F)
}

#[cfg(test)]
mod tests {
    use super::{NormalizedText, Vocab, WordPieceTokenizer, normalize};
    use crate::test_util::{VOCAB, tokenizer, vocab};

    #[test]
    fn normalize_applies_bert_text_rules() {
        for (rule, input, expected) in [
            ("strip accents and lowercase", "Héllo WÖRLD", "hello world"),
            (
                "canonical order, stable ties, and discarded starter boundaries",
                "\u{302f}\u{302e}\u{1b44}\u{034f}\u{1bf2}",
                "\u{1b44}\u{302f}\u{302e}\u{1bf2}",
            ),
            ("replace whitespace", "a\tb\nc\rd", "a b c d"),
            (
                "remove control and format characters",
                "a\u{0}b\u{fffd}c\u{200b}d",
                "abcd",
            ),
            ("pad CJK characters", "中文", " 中  文 "),
        ] {
            assert_eq!(normalize(input), expected, "{rule}");
        }
    }

    #[test]
    fn normalization_clears_the_buffer() {
        let mut out = NormalizedText::new();
        out.normalize("stale");
        out.normalize("Hi");
        assert_eq!(out.text, "hi");
    }

    #[test]
    fn get_piece_matches_prefixed_lookups() {
        let vocab = vocab(VOCAB);
        assert_eq!(vocab.get_piece(true, "aff"), Some(2));
        assert_eq!(vocab.get_piece(false, "un"), Some(1));
        assert_eq!(vocab.get_piece(false, "aff"), None);
        assert_eq!(vocab.get_piece(true, "un"), None);
    }

    #[test]
    fn debug_summarizes_an_incomplete_vocab_without_reading_its_header() {
        let vocab = Vocab::new(&[173, 201, 239]);
        let debug = alloc::format!("{vocab:?}");
        assert!(debug.contains("blob_bytes: 3"));
        assert!(!debug.contains("173, 201, 239"));
    }

    #[test]
    fn vocab_finds_present_tokens_and_rejects_missing_ones() {
        let vocab = vocab(VOCAB);
        assert_eq!(vocab.get("##aff"), Some(2));
        assert_eq!(vocab.get("中"), Some(8));
        assert_eq!(vocab.get("aff"), None);
        assert_eq!(vocab.get(""), None);
        assert_eq!(vocab.len(), 10);
    }

    #[test]
    fn vocab_reports_empty() {
        assert_eq!(vocab(&[]).len(), 0);
    }

    #[test]
    fn encode_prefers_the_longest_initial_and_continuation_pieces() {
        let vocab = vocab(&[
            ("a", 1),
            ("ab", 2),
            ("##b", 3),
            ("##c", 4),
            ("##cd", 5),
            ("##d", 6),
        ]);
        let tokenizer = WordPieceTokenizer::new(vocab, 0, 100, 512);
        assert_eq!(tokenizer.encode("abcd"), [2, 5]);
    }

    #[test]
    fn long_words_fit_the_vocab_key_limit_and_validate_the_suffix() {
        let piece = "α".repeat(126);
        let continuation = alloc::format!("##{piece}");
        let tokenizer =
            WordPieceTokenizer::new(vocab(&[(&piece, 1), (&continuation, 2)]), 0, 2000, 1);
        let word = piece.repeat(10);
        let mut ids = alloc::vec::Vec::new();
        tokenizer
            .word_piece::<false>(&word, &mut ids, 1, true)
            .unwrap();
        assert_eq!(ids, [1]);
        assert_eq!(tokenizer.encode_with_unk(&alloc::format!("{word}x")), [0]);
    }

    #[test]
    fn encode_with_matches_encode() {
        let tokenizer = tokenizer(100, 512);
        let mut scratch = crate::Scratch::new();
        for text in ["unaffable", "hello xyz world", "Hello, world", ""] {
            assert_eq!(
                tokenizer.encode_with(text, &mut scratch),
                tokenizer.encode(text),
                "{text:?}"
            );
        }
    }

    #[test]
    fn encode_isolates_punctuation() {
        let tokenizer = tokenizer(100, 512);
        assert_eq!(tokenizer.encode("Hello, world"), [4, 5, 6]);
        assert_eq!(tokenizer.encode("hello,world"), [4, 5, 6]);
    }

    #[test]
    fn encode_strips_accents_and_splits_chinese_characters() {
        assert_eq!(tokenizer(100, 512).encode("Héllo中文"), [4, 8, 9]);
    }

    #[test]
    fn encode_drops_unknown_words() {
        assert_eq!(tokenizer(100, 512).encode("hello xyz world"), [4, 6]);
    }

    #[test]
    fn directly_matched_unknown_ids_count_toward_truncation() {
        let vocab = vocab(&[("unknown", 3), ("known", 0)]);
        let tokenizer = WordPieceTokenizer::new(vocab, 3, 100, 2);
        assert_eq!(tokenizer.encode("unknown known known"), [0]);
        assert_eq!(tokenizer.encode_with_unk("unknown known known"), [3, 0]);
    }

    #[test]
    fn normalization_windows_preserve_word_boundaries_and_truncation() {
        let padding = " ".repeat(254);
        for tail in [
            "he\u{fa6e}llo world",
            "he\u{000b}llo world",
            "he\u{0301}llo\u{00a0}world",
            "he,\u{302f}hello",
            "he中hello",
            "unaffablex hello",
        ] {
            let text = alloc::format!("{padding}{tail}");
            for limit in [1, 2, 8] {
                let tokenizer = tokenizer(100, limit);
                let mut expected = alloc::vec::Vec::new();
                tokenizer
                    .encode_normalized::<false>(&normalize(&text), &mut expected, limit, true)
                    .unwrap();
                assert_eq!(tokenizer.encode_with_unk(&text), expected, "{tail:?}");
            }
        }
    }

    #[test]
    fn filtered_unknown_ids_take_no_output_space() {
        let vocab = vocab(&[("unknown", 3)]);
        let tokenizer = WordPieceTokenizer::new(vocab, 3, 100, 4096);
        let text = "missing unknown ".repeat(2048);
        assert_eq!(tokenizer.encode(&text).capacity(), 0);
    }

    #[test]
    fn encode_with_unk_keeps_unknown_words() {
        let tokenizer =
            WordPieceTokenizer::new(vocab(&[("[UNK]", 42), ("hello", 4)]), 42, 100, 512);
        assert_eq!(tokenizer.unk_id(), 42);
        assert_eq!(tokenizer.encode_with_unk("hello xyz hello"), [4, 42, 4]);
    }

    #[test]
    fn partial_match_makes_the_whole_word_unknown() {
        let tokenizer = tokenizer(100, 2);
        assert_eq!(tokenizer.encode("unaffablex hello"), [4]);
        assert_eq!(tokenizer.encode_with_unk("unaffablex hello"), [0, 4]);
    }

    #[test]
    fn long_word_limit_counts_chars_not_bytes() {
        let tokenizer = tokenizer(2, 512);
        assert_eq!(tokenizer.encode_with_unk("中文 un"), [8, 9, 1]);
        assert_eq!(tokenizer.encode_with_unk("unaffable"), [0]);
    }

    #[test]
    fn unknown_multibyte_piece_makes_the_whole_word_unknown() {
        assert_eq!(tokenizer(100, 512).encode_with_unk("un🙂"), [0]);
    }

    #[test]
    fn encode_truncates_inside_a_word() {
        assert_eq!(tokenizer(100, 2).encode("unaffable"), [1, 2]);
    }

    #[test]
    fn unknown_words_count_toward_truncation() {
        let tokenizer = tokenizer(100, 2);
        assert_eq!(tokenizer.encode("xyz hello world"), [4]);
        assert_eq!(tokenizer.encode_with_unk("xyz hello world"), [0, 4]);
    }

    #[test]
    fn blank_text_encodes_to_nothing() {
        let tokenizer = tokenizer(100, 512);
        assert_eq!(tokenizer.encode(""), [0u32; 0]);
        assert_eq!(tokenizer.encode(" \t\n"), [0u32; 0]);
    }
}
