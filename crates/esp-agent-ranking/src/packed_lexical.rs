//! A BM25 index read in place from a section of little-endian bytes.

use crate::lexical::{LexicalConfig, LexicalScratch, LexicalSource, Postings, score};

/// The reason [`PackedLexicalIndex::parse`] rejected a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidLexicalSection;

/// The bytes of one packed BM25 section, validated once and scored in place.
///
/// [`LexicalIndex::encode_packed`](crate::LexicalIndex::encode_packed) writes the section.
/// Parsing checks every offset, term, and posting, so scoring never reads out of bounds,
/// and the arithmetic is the one [`LexicalIndex`](crate::LexicalIndex) uses, so the scores
/// are bit-identical. Nothing is copied: the value borrows the bytes at any alignment.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct PackedLexicalIndex<'a> {
    config: LexicalConfig,
    total_length: u64,
    /// `4 * entries` bytes: the token count of each entry.
    lengths: &'a [u8],
    /// `4 * (terms + 1)` bytes: offsets into `terms`.
    term_offsets: &'a [u8],
    /// `4 * (terms + 1)` bytes: offsets into the postings, counted in postings.
    posting_offsets: &'a [u8],
    /// `6 * postings` bytes: the entry and term frequency of each posting.
    postings: &'a [u8],
    /// The sorted, lowercased terms, concatenated.
    terms: &'a [u8],
}

impl<'a> PackedLexicalIndex<'a> {
    /// Validates `bytes`, which must be exactly one section, and views it as an index.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidLexicalSection`] when the length disagrees with the counts, an
    /// offset table is not monotonic or does not end where it should, a term is empty, not
    /// valid UTF-8, not lowercase, or not greater than the term before it, a posting list is
    /// empty or its entries do not strictly increase below the entry count, a term frequency
    /// is zero, or the token counts do not add up to the stored total.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, InvalidLexicalSection> {
        let mut rest = bytes;
        let candidates = take_u32(&mut rest)?;
        let entries = take_count(&mut rest)?;
        let terms = take_count(&mut rest)?;
        let pairs = take_count(&mut rest)?;
        let total_length = u64::from_le_bytes(
            *take(&mut rest, 8)?
                .first_chunk::<8>()
                .ok_or(InvalidLexicalSection)?,
        );
        let table_len = terms
            .checked_add(1)
            .and_then(|count| count.checked_mul(4))
            .ok_or(InvalidLexicalSection)?;
        let lengths = take(
            &mut rest,
            entries.checked_mul(4).ok_or(InvalidLexicalSection)?,
        )?;
        let term_offsets = take(&mut rest, table_len)?;
        let posting_offsets = take(&mut rest, table_len)?;
        let postings = take(
            &mut rest,
            pairs.checked_mul(6).ok_or(InvalidLexicalSection)?,
        )?;
        let index = Self {
            config: LexicalConfig {
                candidates: usize::try_from(candidates).unwrap_or(usize::MAX),
            },
            total_length,
            lengths,
            term_offsets,
            posting_offsets,
            postings,
            terms: rest,
        };
        index.validate()?;
        Ok(index)
    }

    /// Returns the number of distinct terms.
    #[must_use]
    pub fn terms(&self) -> usize {
        self.term_offsets.len() / 4 - 1
    }

    fn validate(&self) -> Result<(), InvalidLexicalSection> {
        let entries = self.lengths.len() / 4;
        let tokens: u64 = (0..entries)
            .map(|entry| u64::from(word(self.lengths, entry)))
            .sum();
        if tokens != self.total_length {
            return Err(InvalidLexicalSection);
        }
        let terms = self.terms();
        let pairs = self.postings.len() / 6;
        if word(self.term_offsets, 0) != 0
            || word(self.posting_offsets, 0) != 0
            || word(self.term_offsets, terms) as usize != self.terms.len()
            || word(self.posting_offsets, terms) as usize != pairs
        {
            return Err(InvalidLexicalSection);
        }
        let mut previous: Option<&str> = None;
        for term in 0..terms {
            let text = self.checked_term(term)?;
            let folded = text.chars().flat_map(char::to_lowercase).eq(text.chars());
            if text.is_empty() || !folded || previous.is_some_and(|before| before >= text) {
                return Err(InvalidLexicalSection);
            }
            previous = Some(text);
            let from = word(self.posting_offsets, term) as usize;
            let to = word(self.posting_offsets, term + 1) as usize;
            if from >= to || to > pairs {
                return Err(InvalidLexicalSection);
            }
            let mut last: Option<u32> = None;
            for position in from..to {
                let (entry, frequency) = self.pair(position);
                if entry as usize >= entries
                    || frequency == 0
                    || u32::from(frequency) > word(self.lengths, entry as usize)
                    || last.is_some_and(|before| before >= entry)
                {
                    return Err(InvalidLexicalSection);
                }
                last = Some(entry);
            }
        }
        Ok(())
    }

    /// Reads the bytes of one term, checking its offsets against the term section.
    fn term_range(&self, term: usize) -> Option<&'a [u8]> {
        let from = word(self.term_offsets, term) as usize;
        let to = word(self.term_offsets, term + 1) as usize;
        self.terms.get(from..to)
    }

    fn checked_term(&self, term: usize) -> Result<&'a str, InvalidLexicalSection> {
        let bytes = self.term_range(term).ok_or(InvalidLexicalSection)?;
        core::str::from_utf8(bytes).map_err(|_| InvalidLexicalSection)
    }

    fn pair(&self, position: usize) -> (u32, u16) {
        self.postings
            .as_chunks::<6>()
            .0
            .get(position)
            .map_or((0, 0), |&[a, b, c, d, e, f]| {
                (u32::from_le_bytes([a, b, c, d]), u16::from_le_bytes([e, f]))
            })
    }
}

impl LexicalSource for PackedLexicalIndex<'_> {
    fn config(&self) -> LexicalConfig {
        self.config
    }

    fn len(&self) -> usize {
        self.lengths.len() / 4
    }

    fn score_into(&self, query: &str, scratch: &mut LexicalScratch) {
        score(self, query, scratch);
    }
}

impl Postings for PackedLexicalIndex<'_> {
    fn entries(&self) -> usize {
        self.lengths.len() / 4
    }

    fn total_length(&self) -> u64 {
        self.total_length
    }

    fn term_count(&self) -> usize {
        self.terms()
    }

    fn term_bytes(&self, position: usize) -> &[u8] {
        self.term_range(position).unwrap_or_default()
    }

    fn posting_len(&self, term: usize) -> usize {
        let from = word(self.posting_offsets, term) as usize;
        let to = word(self.posting_offsets, term + 1) as usize;
        to.saturating_sub(from)
    }

    fn posting(&self, term: usize) -> impl Iterator<Item = (u32, u16)> {
        let from = word(self.posting_offsets, term) as usize;
        let to = word(self.posting_offsets, term + 1) as usize;
        (from..to).map(|position| self.pair(position))
    }

    fn entry_length(&self, entry: usize) -> u32 {
        word(self.lengths, entry)
    }
}

/// Reads the little-endian number at position `at` of a table of `u32`s, or `0` past its end.
fn word(table: &[u8], at: usize) -> u32 {
    table
        .as_chunks::<4>()
        .0
        .get(at)
        .map_or(0, |bytes| u32::from_le_bytes(*bytes))
}

/// Splits the first `len` bytes off `rest`.
fn take<'a>(rest: &mut &'a [u8], len: usize) -> Result<&'a [u8], InvalidLexicalSection> {
    let (head, tail) = rest.split_at_checked(len).ok_or(InvalidLexicalSection)?;
    *rest = tail;
    Ok(head)
}

fn take_u32(rest: &mut &[u8]) -> Result<u32, InvalidLexicalSection> {
    let bytes = take(rest, 4)?
        .first_chunk::<4>()
        .ok_or(InvalidLexicalSection)?;
    Ok(u32::from_le_bytes(*bytes))
}

fn take_count(rest: &mut &[u8]) -> Result<usize, InvalidLexicalSection> {
    usize::try_from(take_u32(rest)?).map_err(|_| InvalidLexicalSection)
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::index::{Hit, Rows};
    use crate::lexical::{LexicalConfig, LexicalIndex, LexicalScratch, LexicalSource};
    use crate::{HybridIndex, Query, Ranking};

    /// Writes a section by hand from the documented layout.
    fn section(
        candidates: u32,
        lengths: &[u32],
        terms: &[&str],
        postings: &[&[(u32, u16)]],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        let pairs: usize = postings.iter().map(|posting| posting.len()).sum();
        for value in [
            candidates,
            lengths.len() as u32,
            terms.len() as u32,
            pairs as u32,
        ] {
            out.extend(value.to_le_bytes());
        }
        out.extend(
            lengths
                .iter()
                .map(|&n| u64::from(n))
                .sum::<u64>()
                .to_le_bytes(),
        );
        lengths.iter().for_each(|n| out.extend(n.to_le_bytes()));
        let mut at = 0_u32;
        out.extend(at.to_le_bytes());
        for term in terms {
            at += term.len() as u32;
            out.extend(at.to_le_bytes());
        }
        let mut at = 0_u32;
        out.extend(at.to_le_bytes());
        for posting in postings {
            at += posting.len() as u32;
            out.extend(at.to_le_bytes());
        }
        for &(entry, frequency) in postings.iter().copied().flatten() {
            out.extend(entry.to_le_bytes());
            out.extend(frequency.to_le_bytes());
        }
        terms.iter().for_each(|term| out.extend(term.as_bytes()));
        out
    }

    const TEXTS: [&str; 5] = [
        "Error E42: motor overheating",
        "E43 water temperature 3.3V",
        "pump pump valve i",
        "",
        "Größe Ölstand İ",
    ];

    fn in_memory() -> LexicalIndex {
        let mut index = LexicalIndex::new(LexicalConfig { candidates: 7 });
        TEXTS.iter().for_each(|text| index.insert(text));
        index
    }

    #[test]
    fn encode_follows_the_documented_layout() {
        let mut index = LexicalIndex::new(LexicalConfig { candidates: 7 });
        index.insert("pump pump valve");
        index.insert("valve");
        let mut bytes = Vec::new();
        index.encode_packed(&mut bytes).unwrap();
        assert_eq!(
            bytes,
            section(
                7,
                &[3, 1],
                &["pump", "valve"],
                &[&[(0, 2)], &[(0, 1), (1, 1)]]
            )
        );
    }

    #[test]
    fn packed_scores_equal_the_in_memory_scores_bit_for_bit() {
        let index = in_memory();
        let mut bytes = Vec::new();
        index.encode_packed(&mut bytes).unwrap();
        let packed = PackedLexicalIndex::parse(&bytes).unwrap();
        assert_eq!(
            (packed.len(), packed.terms(), packed.config()),
            (5, index.terms(), index.config())
        );
        let (mut want, mut got) = (LexicalScratch::new(), LexicalScratch::new());
        for query in [
            "e42",
            "PUMP valve",
            "GRÖẞE",
            "ÖLSTAND",
            "I",
            "İ",
            "unknown",
            "",
            "3.3v e43 E43",
        ] {
            index.score_into(query, &mut want);
            packed.score_into(query, &mut got);
            let bits =
                |s: &LexicalScratch| s.scores.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&got), bits(&want), "{query:?}");
        }
        for (query, entry) in [("I", 2), ("İ", 4), ("GRÖẞE", 4), ("ÖLSTAND", 4)] {
            packed.score_into(query, &mut got);
            for (row, &score) in got.scores.iter().enumerate() {
                assert_eq!(score > 0.0, row == entry, "{query:?}, row {row}");
            }
        }
    }

    #[test]
    fn an_empty_index_round_trips() {
        let mut bytes = Vec::new();
        LexicalIndex::new(LexicalConfig::default())
            .encode_packed(&mut bytes)
            .unwrap();
        let packed = PackedLexicalIndex::parse(&bytes).unwrap();
        let mut scratch = LexicalScratch::new();
        packed.score_into("pump", &mut scratch);
        assert_eq!(
            (packed.len(), packed.terms(), scratch.scores.len()),
            (0, 0, 0)
        );
    }

    #[test]
    fn parse_rejects_every_truncation_and_extension() {
        let mut bytes = Vec::new();
        in_memory().encode_packed(&mut bytes).unwrap();
        for end in 0..bytes.len() {
            assert_eq!(
                PackedLexicalIndex::parse(&bytes[..end]).err(),
                Some(InvalidLexicalSection),
                "{end}"
            );
        }
        bytes.push(0);
        assert!(PackedLexicalIndex::parse(&bytes).is_err());
    }

    #[test]
    fn parse_rejects_inconsistent_sections() {
        let mut huge = section(1, &[1], &["a"], &[&[(0, 1)]]);
        huge[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        let mut wrong_total = section(1, &[2], &["a"], &[&[(0, 2)]]);
        wrong_total[16] = 3;
        let mut invalid_utf8 = section(1, &[1], &["a"], &[&[(0, 1)]]);
        *invalid_utf8.last_mut().unwrap() = 0xff;
        let cases: [(&str, Vec<u8>); 11] = [
            (
                "unsorted terms",
                section(1, &[2], &["b", "a"], &[&[(0, 1)], &[(0, 1)]]),
            ),
            (
                "duplicate terms",
                section(1, &[2], &["a", "a"], &[&[(0, 1)], &[(0, 1)]]),
            ),
            ("uppercase term", section(1, &[1], &["A"], &[&[(0, 1)]])),
            ("empty term", section(1, &[1], &[""], &[&[(0, 1)]])),
            ("invalid UTF-8", invalid_utf8),
            ("entry out of range", section(1, &[1], &["a"], &[&[(1, 1)]])),
            (
                "entries not increasing",
                section(1, &[1, 1], &["a"], &[&[(1, 1), (0, 1)]]),
            ),
            ("zero frequency", section(1, &[1], &["a"], &[&[(0, 0)]])),
            (
                "frequency greater than entry length",
                section(1, &[1], &["a"], &[&[(0, 2)]]),
            ),
            ("posting count overflows", huge),
            ("total length disagrees", wrong_total),
        ];
        for (name, bytes) in cases {
            assert_eq!(
                PackedLexicalIndex::parse(&bytes).err(),
                Some(InvalidLexicalSection),
                "{name}"
            );
        }
    }

    #[test]
    fn packed_rows_and_postings_search_like_a_hybrid_index() {
        let vectors: [[f32; 2]; 5] = [[1.0, 0.0], [0.6, 0.8], [0.0, 1.0], [0.5, 0.5], [-1.0, 0.2]];
        let mut hybrid = HybridIndex::new(2, LexicalConfig { candidates: 2 });
        for (row, (vector, text)) in vectors.iter().zip(TEXTS).enumerate() {
            hybrid.insert(vector, text, row as u8);
        }
        let table: Vec<u8> = vectors
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let payloads: Vec<u8> = (0..5).collect();
        let mut postings = Vec::new();
        hybrid.lexical_index().encode_packed(&mut postings).unwrap();
        let lexical = PackedLexicalIndex::parse(&postings).unwrap();
        let rows = Rows::from_le_bytes(2, &table, &payloads);
        let key = |h: &Hit<'_, u8>| {
            (
                h.index,
                h.score.to_bits(),
                h.semantic.map(|c| (c.rank, c.score.to_bits())),
                h.lexical.map(|c| (c.rank, c.score.to_bits())),
            )
        };
        let rankings = [
            Ranking::semantic(),
            Ranking::lexical(),
            Ranking::hybrid(0.7),
            Ranking::reciprocal_rank(60),
        ];
        for ranking in rankings {
            for (text, vector) in [
                ("pump E42", [1.0, 0.1]),
                ("valve", [0.0, 1.0]),
                ("", [0.3, 0.3]),
            ] {
                for top_k in [1, 3, 9] {
                    let query = || {
                        Query::<u8>::new(text)
                            .with_ranking(ranking)
                            .filter(|p: &u8| *p != 1)
                            .hint(|p: &u8| *p == 4)
                    };
                    let want = hybrid.search(&vector, query(), top_k).unwrap();
                    let (mut scratch, mut got) = (LexicalScratch::new(), Vec::new());
                    crate::fusion::search_into(
                        rows,
                        Some(&lexical),
                        Some(&vector[..]),
                        &query(),
                        top_k,
                        &mut scratch,
                        &mut got,
                    )
                    .unwrap();
                    assert_eq!(
                        got.iter().map(key).collect::<Vec<_>>(),
                        want.iter().map(key).collect::<Vec<_>>(),
                        "{ranking:?} {text:?} {top_k}"
                    );
                }
            }
        }
    }
}
