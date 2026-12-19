//! Packed corpus artifacts: the loader that validates an artifact and the tables it reads in place.
//!
//! The artifact layout is defined by the reference page `Corpus Artifact Format` of the
//! documentation, and `esp-agent-corpus-packer` writes it. Keep this loader and that writer in
//! step: change both together.

use alloc::vec::Vec;
use core::fmt;
use core::mem::size_of;
use core::ops::Range;

use esp_agent_model::{Embedder, Scratch};
use esp_agent_ranking::_private::{LexicalSource, PackedLexicalIndex, Rows, search_into};
use esp_agent_ranking::{Hit, LexicalScratch, Predicate, Query, SearchError, SearchStrategy};

use crate::corpus::TextHit;

/// The first eight bytes of every corpus artifact.
const MAGIC: [u8; 8] = *b"ESPCORPS";

/// The format version this loader reads.
const VERSION: u32 = 1;

/// Bytes in the artifact header.
const HEADER_LEN: usize = 104;

/// The offset of the checksum in the header.
const CHECKSUM_AT: usize = 96;

/// Bytes the sections of the artifact are aligned to.
const SECTION_ALIGN: usize = 4;

/// The flag bit that marks a lexical section.
const FLAG_LEXICAL: u32 = 1;

/// The code of the `f32` vector encoding, the only one the format defines.
const ENCODING_F32: u32 = 0;

/// Bytes of one document entry: the offset and length of its name and of its text.
const DOCUMENT_LEN: usize = 16;

/// Bytes of one passage entry: its document and its byte range.
const PASSAGE_LEN: usize = 12;

/// The FNV-1a 64 offset basis.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// The FNV-1a 64 prime.
const FNV_PRIME: u64 = 0x100_0000_01b3;

/// Where a packed passage comes from: a document and a byte range of its text.
///
/// A corpus artifact stores one passage per vector row as three little-endian `u32`
/// numbers, in the same order as these fields. The packer in `esp-agent-corpus-packer` writes
/// that layout, so change both together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PackedPassage {
    /// The position of the document in the corpus, in the order the documents were packed.
    pub document: u32,
    /// The byte offset in the document text where the passage starts.
    pub start: u32,
    /// The byte offset in the document text where the passage ends, exclusive.
    pub end: u32,
}

impl PackedPassage {
    /// Returns the byte range of the passage in the text of its document.
    #[must_use]
    pub const fn range(&self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
}

/// A document of a packed corpus: its name and its text, both read from the artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackedDocument<'a> {
    /// The source information that was packed with the document, such as its path.
    pub name: &'a str,
    /// The text of the document, which the byte ranges of its passages index.
    pub text: &'a str,
}

/// Why [`PackedCorpus::from_bytes`] rejected an artifact.
///
/// The loader returns the first failure in the check order documented by
/// [`PackedCorpus::from_bytes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PackedCorpusError {
    /// The bytes end before the header or before the length the header declares.
    Truncated,
    /// The bytes do not start with the corpus magic.
    NotAPackedCorpus,
    /// The artifact has a format version this loader does not read.
    UnsupportedVersion {
        /// The version the artifact declares.
        found: u32,
    },
    /// The checksum does not match the bytes: the artifact is damaged.
    ChecksumMismatch,
    /// The artifact stores its vectors in an encoding this loader does not read.
    UnsupportedEncoding {
        /// The encoding code the artifact declares.
        found: u32,
    },
    /// The artifact was packed with another model than the embedder uses.
    ModelMismatch {
        /// The fingerprint of the model of the embedder.
        expected: u64,
        /// The fingerprint of the model the artifact was packed with.
        found: u64,
    },
    /// The artifact was packed with other embedder settings than the embedder uses.
    ConfigMismatch,
    /// The header, the sections, or their sizes are inconsistent.
    InvalidLayout,
    /// A document or passage table could not be allocated on the heap.
    InsufficientMemory,
    /// A document entry has invalid ranges or holds invalid UTF-8.
    InvalidDocument {
        /// The position of the document.
        index: usize,
    },
    /// A passage names no document, or its byte range is not a range of the document text.
    InvalidPassage {
        /// The position of the passage.
        index: usize,
    },
    /// A vector holds a value that is not finite.
    NonFiniteVector {
        /// The position of the passage that owns the vector.
        passage: usize,
    },
    /// The lexical section is malformed or does not hold one entry per passage.
    InvalidLexicalIndex,
}

impl fmt::Display for PackedCorpusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("the corpus artifact is truncated"),
            Self::NotAPackedCorpus => f.write_str("the bytes are not a corpus artifact"),
            Self::UnsupportedVersion { found } => {
                write!(f, "the corpus artifact has the unsupported version {found}")
            }
            Self::ChecksumMismatch => f.write_str("the corpus artifact is damaged"),
            Self::UnsupportedEncoding { found } => {
                write!(
                    f,
                    "the corpus artifact has the unsupported vector encoding {found}"
                )
            }
            Self::ModelMismatch { expected, found } => write!(
                f,
                "the corpus artifact was packed with the model {found:#018x}, not {expected:#018x}"
            ),
            Self::ConfigMismatch => {
                f.write_str("the corpus artifact was packed with other embedder settings")
            }
            Self::InvalidLayout => f.write_str("the corpus artifact has an invalid layout"),
            Self::InsufficientMemory => f.write_str("not enough heap for the corpus metadata"),
            Self::InvalidDocument { index } => {
                write!(f, "document {index} of the corpus artifact is invalid")
            }
            Self::InvalidPassage { index } => {
                write!(f, "passage {index} of the corpus artifact is invalid")
            }
            Self::NonFiniteVector { passage } => {
                write!(f, "the vector of passage {passage} is not finite")
            }
            Self::InvalidLexicalIndex => {
                f.write_str("the lexical index of the corpus artifact is invalid")
            }
        }
    }
}

impl core::error::Error for PackedCorpusError {}

/// A read-only corpus that is searched in place in the bytes of a corpus artifact.
///
/// `esp-agent-corpus-packer` chunks, embeds, and indexes documents on the host and writes one
/// artifact. [`from_bytes`](Self::from_bytes) validates it once, and the corpus then refers to
/// the vector table, the source text, and the lexical index inside the slice, so firmware can
/// keep them in flash and nothing of them is copied to the heap. The heap holds two small
/// tables, one entry per document and one per passage, and [`heap_size`](Self::heap_size)
/// reports their size.
///
/// The embedder must match the one that packed the artifact: the loader checks the
/// fingerprint of its model and its settings. Integrity is not authenticity: the checksum
/// detects damage, not tampering, and firmware owns partitions, authentication, and updates.
#[derive(Debug, Clone)]
pub struct PackedCorpus<'a> {
    embedder: Embedder,
    bytes: &'a [u8],
    documents: Vec<PackedDocument<'a>>,
    passages: Vec<PackedPassage>,
    vectors: &'a [u8],
    lexical: Option<PackedLexicalIndex<'a>>,
}

/// Reads the little-endian `u32` at `at`, or `None` past the end of `bytes`.
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    Some(u32::from_le_bytes(bytes.get(at..end)?.try_into().ok()?))
}

/// Reads the little-endian `u64` at `at`, or `None` past the end of `bytes`.
fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let end = at.checked_add(8)?;
    Some(u64::from_le_bytes(bytes.get(at..end)?.try_into().ok()?))
}

/// Reads a `u32` header field as a `usize`.
fn field(header: &[u8], at: usize) -> Result<usize, PackedCorpusError> {
    let value = u32_at(header, at).ok_or(PackedCorpusError::Truncated)?;
    usize::try_from(value).map_err(|_| PackedCorpusError::InvalidLayout)
}

/// Folds `bytes` into an FNV-1a 64 `hash`.
fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME)
    })
}

/// Cuts the section whose offset and length sit at `at` in the header out of `artifact`.
///
/// The section must be aligned, start at or after `floor`, and end inside the artifact. On
/// success `floor` moves to its end, so the sections come in order and never overlap.
fn section<'a>(
    artifact: &'a [u8],
    at: usize,
    floor: &mut usize,
) -> Result<&'a [u8], PackedCorpusError> {
    let offset = field(artifact, at)?;
    let len = field(artifact, at + 4)?;
    let end = offset
        .checked_add(len)
        .ok_or(PackedCorpusError::InvalidLayout)?;
    if offset % SECTION_ALIGN != 0 || offset < *floor {
        return Err(PackedCorpusError::InvalidLayout);
    }
    *floor = end;
    artifact
        .get(offset..end)
        .ok_or(PackedCorpusError::InvalidLayout)
}

impl<'a> PackedCorpus<'a> {
    /// The largest difference between a score of this corpus and the score of a
    /// [`Corpus`](crate::Corpus) built from the same passages with the same model and
    /// settings.
    pub const SCORE_TOLERANCE: f32 = 1e-5;

    /// Validates a corpus artifact and views it as a corpus that embeds queries with
    /// `embedder`.
    ///
    /// `bytes` may sit at any alignment and may be longer than the artifact, as a flash
    /// partition is: the artifact ends where its header says, and the bytes after it are
    /// ignored. Only the document and passage tables are allocated.
    ///
    /// The checks run in this order, and the first failure is returned: the header length,
    /// the magic, the version, the declared length, the checksum, the vector encoding, the
    /// flag bits, the model fingerprint, the vector dimension, the embedder settings, the
    /// layout of the sections, each document, each passage, each vector value, and the
    /// lexical section. Each metadata table is reserved before its entries are checked.
    ///
    /// # Errors
    ///
    /// Returns a [`PackedCorpusError`] naming the first check that failed, or
    /// [`PackedCorpusError::InsufficientMemory`] if either metadata reservation fails.
    pub fn from_bytes(embedder: Embedder, bytes: &'a [u8]) -> Result<Self, PackedCorpusError> {
        if bytes.len() < HEADER_LEN {
            return Err(PackedCorpusError::Truncated);
        }
        if bytes.get(..MAGIC.len()) != Some(&MAGIC[..]) {
            return Err(PackedCorpusError::NotAPackedCorpus);
        }
        let version = u32_at(bytes, 8).ok_or(PackedCorpusError::Truncated)?;
        if version != VERSION {
            return Err(PackedCorpusError::UnsupportedVersion { found: version });
        }
        let total = field(bytes, 16)?;
        if total < HEADER_LEN {
            return Err(PackedCorpusError::Truncated);
        }
        let artifact = bytes.get(..total).ok_or(PackedCorpusError::Truncated)?;
        let checksum = fnv1a(
            fnv1a(FNV_OFFSET, artifact.get(..CHECKSUM_AT).unwrap_or_default()),
            artifact.get(HEADER_LEN..).unwrap_or_default(),
        );
        if u64_at(artifact, CHECKSUM_AT) != Some(checksum) {
            return Err(PackedCorpusError::ChecksumMismatch);
        }
        let encoding = u32_at(artifact, 32).ok_or(PackedCorpusError::Truncated)?;
        if encoding != ENCODING_F32 {
            return Err(PackedCorpusError::UnsupportedEncoding { found: encoding });
        }
        let flags = u32_at(artifact, 12).ok_or(PackedCorpusError::Truncated)?;
        if flags & !FLAG_LEXICAL != 0 {
            return Err(PackedCorpusError::InvalidLayout);
        }
        let found = u64_at(artifact, 24).ok_or(PackedCorpusError::Truncated)?;
        let expected = embedder.model().fingerprint();
        if found != expected {
            return Err(PackedCorpusError::ModelMismatch { expected, found });
        }
        let dim = field(artifact, 20)?;
        if dim != embedder.dim() {
            return Err(PackedCorpusError::InvalidLayout);
        }
        let config = embedder.config();
        if field(artifact, 36)? != config.max_length
            || field(artifact, 40)? != usize::from(config.normalize)
        {
            return Err(PackedCorpusError::ConfigMismatch);
        }

        let document_count = field(artifact, 44)?;
        let passage_count = field(artifact, 48)?;
        let mut floor = HEADER_LEN;
        let documents = section(artifact, 52, &mut floor)?;
        let passages = section(artifact, 60, &mut floor)?;
        let text = section(artifact, 68, &mut floor)?;
        let vectors = section(artifact, 76, &mut floor)?;
        let lexical = if flags & FLAG_LEXICAL == 0 {
            if field(artifact, 84)? != 0 || field(artifact, 88)? != 0 {
                return Err(PackedCorpusError::InvalidLayout);
            }
            None
        } else {
            Some(section(artifact, 84, &mut floor)?)
        };
        if floor != total
            || document_count.checked_mul(DOCUMENT_LEN) != Some(documents.len())
            || passage_count.checked_mul(PASSAGE_LEN) != Some(passages.len())
            || passage_count
                .checked_mul(dim)
                .and_then(|values| values.checked_mul(size_of::<f32>()))
                != Some(vectors.len())
        {
            return Err(PackedCorpusError::InvalidLayout);
        }

        let documents = Self::read_documents(documents, text)?;
        let passages = Self::read_passages(passages, &documents)?;
        for (position, value) in vectors.as_chunks::<4>().0.iter().enumerate() {
            if !f32::from_le_bytes(*value).is_finite() {
                return Err(PackedCorpusError::NonFiniteVector {
                    passage: position.checked_div(dim).unwrap_or(0),
                });
            }
        }
        let lexical = match lexical {
            Some(bytes) => {
                let index = PackedLexicalIndex::parse(bytes)
                    .map_err(|_| PackedCorpusError::InvalidLexicalIndex)?;
                if index.len() != passages.len() {
                    return Err(PackedCorpusError::InvalidLexicalIndex);
                }
                Some(index)
            }
            None => None,
        };
        Ok(Self {
            embedder,
            bytes: artifact,
            documents,
            passages,
            vectors,
            lexical,
        })
    }

    /// Reads the document table, requiring names and texts to fill the text section in order.
    fn read_documents(
        table: &'a [u8],
        text: &'a [u8],
    ) -> Result<Vec<PackedDocument<'a>>, PackedCorpusError> {
        let mut documents = Vec::new();
        documents
            .try_reserve_exact(table.len() / DOCUMENT_LEN)
            .map_err(|_| PackedCorpusError::InsufficientMemory)?;
        let mut end = 0;
        for (index, entry) in table.as_chunks::<DOCUMENT_LEN>().0.iter().enumerate() {
            let invalid = PackedCorpusError::InvalidDocument { index };
            let mut part = |at: usize| {
                let offset = usize::try_from(u32_at(entry, at)?).ok()?;
                let len = usize::try_from(u32_at(entry, at + 4)?).ok()?;
                if offset != end {
                    return None;
                }
                end = offset.checked_add(len)?;
                let bytes = text.get(offset..end)?;
                core::str::from_utf8(bytes).ok()
            };
            documents.push(PackedDocument {
                name: part(0).ok_or(invalid)?,
                text: part(8).ok_or(invalid)?,
            });
        }
        if end != text.len() {
            return Err(PackedCorpusError::InvalidLayout);
        }
        Ok(documents)
    }

    /// Reads the passage table, checking every passage against its document.
    fn read_passages(
        table: &[u8],
        documents: &[PackedDocument<'_>],
    ) -> Result<Vec<PackedPassage>, PackedCorpusError> {
        let mut passages = Vec::<PackedPassage>::new();
        passages
            .try_reserve_exact(table.len() / PASSAGE_LEN)
            .map_err(|_| PackedCorpusError::InsufficientMemory)?;
        for (index, entry) in table.as_chunks::<PASSAGE_LEN>().0.iter().enumerate() {
            let invalid = PackedCorpusError::InvalidPassage { index };
            let passage = PackedPassage {
                document: u32_at(entry, 0).ok_or(invalid)?,
                start: u32_at(entry, 4).ok_or(invalid)?,
                end: u32_at(entry, 8).ok_or(invalid)?,
            };
            let document = documents.get(passage.document as usize).ok_or(invalid)?;
            if passage.start >= passage.end
                || passages.last().is_some_and(|previous| {
                    (passage.document, passage.end) <= (previous.document, previous.end)
                })
                || document.text.get(passage.range()).is_none()
            {
                return Err(invalid);
            }
            passages.push(passage);
        }
        Ok(passages)
    }

    /// Returns the bytes of the artifact: exactly the length its header declares.
    #[must_use]
    pub fn as_bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// Returns the embedder that turns queries into vectors.
    #[must_use]
    pub const fn embedder(&self) -> &Embedder {
        &self.embedder
    }

    /// Returns the number of passages.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.passages.len()
    }

    /// Returns `true` when the corpus has no passage.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.passages.is_empty()
    }

    /// Returns the documents in the order they were packed. A document identifier is its
    /// position here.
    #[must_use]
    pub fn documents(&self) -> &[PackedDocument<'a>] {
        &self.documents
    }

    /// Returns the metadata of the passage at `index`, or `None` if it is out of bounds.
    #[must_use]
    pub fn passage(&self, index: usize) -> Option<&PackedPassage> {
        self.passages.get(index)
    }

    /// Returns the text of the passage at `index`, read from the artifact, or `None` if it is
    /// out of bounds.
    #[must_use]
    pub fn text(&self, index: usize) -> Option<&'a str> {
        let passage = self.passages.get(index)?;
        let document = self.documents.get(passage.document as usize)?;
        document.text.get(passage.range())
    }

    /// Returns `true` when the artifact holds a lexical index, so lexical and hybrid
    /// rankings work.
    #[must_use]
    pub const fn has_lexical_index(&self) -> bool {
        self.lexical.is_some()
    }

    /// Returns the `top_k` passages that answer `query`, best first.
    ///
    /// It ranks exactly like [`Corpus::search`](crate::Corpus::search), over the vectors, the
    /// text, and the lexical index inside the artifact. The ranking of the query is validated
    /// first, so a configuration error is returned even for an empty corpus, an empty query,
    /// and a `top_k` of zero. Semantic and hybrid rankings embed the query with the embedder
    /// of the corpus. A lexical ranking skips the embedding.
    ///
    /// The filter keeps passages out of the result before the best ones are chosen, and the
    /// hint ranks the passages it accepts first without widening the filter. Fewer than
    /// `top_k` hits come back when fewer passages qualify, and none when `top_k` is zero.
    /// Hits borrow the corpus, never the query. Every [`TextHit::text`] is a slice of the
    /// artifact, and its payload says which document and byte range it comes from. The scores
    /// differ from those of a [`Corpus`](crate::Corpus) built from the same passages by at
    /// most [`SCORE_TOLERANCE`](Self::SCORE_TOLERANCE); ranks, texts, and payloads agree
    /// exactly.
    ///
    /// Use [`search_into`](Self::search_into) to search without allocating.
    ///
    /// # Errors
    ///
    /// Returns [`SearchError::InvalidWeight`] when a weighted fusion has a weight that is not
    /// a finite number between 0 and 1, [`SearchError::UnsupportedRanking`] for
    /// [`Ranking::word_overlap`](esp_agent_ranking::Ranking::word_overlap), and
    /// [`SearchError::MissingLexicalIndex`] when the ranking needs a lexical index that the
    /// artifact lacks. A semantic search cannot fail.
    pub fn search<F, H>(
        &self,
        query: Query<'_, PackedPassage, F, H>,
        top_k: usize,
    ) -> Result<Vec<TextHit<'_, PackedPassage>>, SearchError>
    where
        F: Predicate<PackedPassage>,
        H: Predicate<PackedPassage>,
    {
        let mut hits = Vec::new();
        self.search_into(
            query,
            top_k,
            &mut Scratch::new(),
            &mut LexicalScratch::new(),
            &mut hits,
        )?;
        Ok(hits
            .into_iter()
            .filter_map(|hit| {
                Some(TextHit {
                    score: hit.score,
                    index: hit.index,
                    text: self.text(hit.index)?,
                    payload: hit.payload,
                    semantic: hit.semantic,
                    lexical: hit.lexical,
                })
            })
            .collect())
    }

    /// Replaces the contents of `hits` with the `top_k` passages that answer `query`, best first.
    ///
    /// It ranks like [`search`](Self::search), but works in buffers you keep: `scratch`
    /// embeds the query, `lexical_scratch` holds the BM25 scores and candidates of a lexical
    /// or hybrid ranking, and `hits` receives the result. With warm buffers and a `hits` that
    /// has room for `top_k` hits, the call does not allocate. Zero results clear `hits`.
    /// On an error, `hits` stays untouched.
    ///
    /// The hits borrow the corpus only, so the scratch buffers can serve the next call while
    /// the hits are still in use. Read the text of a hit with [`text`](Self::text).
    ///
    /// # Errors
    ///
    /// Returns the [`SearchError`] of a ranking that cannot run, as [`search`](Self::search) does.
    pub fn search_into<'c, F, H>(
        &'c self,
        query: Query<'_, PackedPassage, F, H>,
        top_k: usize,
        scratch: &mut Scratch,
        lexical_scratch: &mut LexicalScratch,
        hits: &mut Vec<Hit<'c, PackedPassage>>,
    ) -> Result<(), SearchError>
    where
        F: Predicate<PackedPassage>,
        H: Predicate<PackedPassage>,
    {
        let ranking = query.ranking();
        ranking.validate()?;
        let strategy = ranking.strategy().ok_or(SearchError::UnsupportedRanking)?;
        if strategy != SearchStrategy::Semantic && self.lexical.is_none() {
            return Err(SearchError::MissingLexicalIndex);
        }
        if top_k == 0 || self.is_empty() {
            hits.clear();
            return Ok(());
        }
        let vector = (strategy != SearchStrategy::Lexical)
            .then(|| self.embedder.embed_scratch(query.text(), scratch));
        search_into(
            Rows::from_le_bytes(self.embedder.dim(), self.vectors, &self.passages),
            self.lexical.as_ref(),
            vector,
            &query,
            top_k,
            lexical_scratch,
            hits,
        )
    }

    /// Returns the bytes of heap the corpus holds: the capacity of its document table and of
    /// its passage table. The vectors, the text, and the lexical index stay in the artifact.
    #[must_use]
    pub fn heap_size(&self) -> usize {
        self.documents.capacity() * size_of::<PackedDocument<'_>>()
            + self.passages.capacity() * size_of::<PackedPassage>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passage_ends_increase_per_document_even_with_overlap() {
        let documents = [
            PackedDocument {
                name: "one",
                text: "one two three",
            },
            PackedDocument {
                name: "two",
                text: "two",
            },
        ];
        let table = |records: [u32; 9]| records.map(u32::to_le_bytes).concat();
        let overlapping = table([0, 0, 7, 0, 4, 13, 1, 0, 3]);
        assert!(PackedCorpus::read_passages(&overlapping, &documents).is_ok());
        for end in [6, 7] {
            let out_of_order = table([0, 0, 7, 0, 4, end, 1, 0, 3]);
            assert_eq!(
                PackedCorpus::read_passages(&out_of_order, &documents).err(),
                Some(PackedCorpusError::InvalidPassage { index: 1 })
            );
        }
    }

    #[test]
    fn document_table_requires_contiguous_ranges_in_document_order() {
        let table = |records: [u32; 8]| records.map(u32::to_le_bytes).concat();
        let text = b"aOnebTwo";
        let ordered = [0, 1, 1, 3, 4, 1, 5, 3];
        assert!(PackedCorpus::read_documents(&table(ordered), text).is_ok());

        for (records, index) in [
            ([0, 1, 1, 3, 4, 1, 3, 3], 1), // overlapping text ranges
            ([4, 1, 5, 3, 0, 1, 1, 3], 0), // records out of order
            ([0, 1, 2, 2, 4, 1, 5, 3], 0), // gap between name and text
        ] {
            assert_eq!(
                PackedCorpus::read_documents(&table(records), text).err(),
                Some(PackedCorpusError::InvalidDocument { index })
            );
        }
        assert_eq!(
            PackedCorpus::read_documents(&table(ordered), b"aOnebTwo ").err(),
            Some(PackedCorpusError::InvalidLayout)
        );
    }
}
