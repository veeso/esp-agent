//! A WordPiece embedding model that lives in flash.

use core::fmt;

use crate::_private::RawModel;
use crate::tokenizer::{Vocab, WordPieceTokenizer};

// The model image format is written by `esp-agent-pack`: keep these in step with it.

/// The first eight bytes of a model image.
const MAGIC: [u8; 8] = *b"ESPAGENT";

/// The only image format version this library reads.
const VERSION: u32 = 1;

/// Bytes in the image header.
const HEADER_LEN: usize = 48;

/// Why bytes cannot be loaded as a [`Model`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ModelError {
    /// The bytes end before the header or before one of the sections the header describes.
    Truncated,
    /// The bytes do not start with the model image magic, as in an erased partition.
    NotAModelImage,
    /// The image was packed with another format version.
    UnsupportedVersion {
        /// The version the image declares.
        found: u32,
    },
    /// The table layout or its shape is invalid.
    InvalidShape,
    /// The vocabulary is malformed or disagrees with the header.
    InvalidVocabulary,
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("the model image is truncated"),
            Self::NotAModelImage => f.write_str("the bytes are not a model image"),
            Self::UnsupportedVersion { found } => {
                write!(f, "the model image has the unsupported version {found}")
            }
            Self::InvalidShape => f.write_str("the model image has an invalid table shape"),
            Self::InvalidVocabulary => f.write_str("the model image has an invalid vocabulary"),
        }
    }
}

impl core::error::Error for ModelError {}

/// A WordPiece tokenizer and its embedding table, read in place from flash.
///
/// Create one with [`model!`](crate::model!), or at run time from a packed image with
/// [`Model::from_bytes`]. A `Model` is a handful of words that point
/// at the model data, so it is `Copy` and can be shared by any number of embedders.
#[derive(Clone, Copy)]
pub struct Model {
    vocab: Vocab,
    table: &'static [u8],
    vocab_size: usize,
    dim: usize,
    unk_id: u32,
    max_chars_per_word: usize,
}

impl core::fmt::Debug for Model {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Model")
            .field("vocab", &self.vocab)
            .field("table_bytes", &self.table.len())
            .field("vocab_size", &self.vocab_size)
            .field("dim", &self.dim)
            .field("unk_id", &self.unk_id)
            .field("max_chars_per_word", &self.max_chars_per_word)
            .finish()
    }
}

impl Model {
    /// Returns the number of floats in every embedding.
    #[must_use]
    pub const fn dim(&self) -> usize {
        self.dim
    }

    /// Returns the number of tokens in the vocabulary, which is the number of table rows.
    #[must_use]
    pub const fn vocab_size(&self) -> usize {
        self.vocab_size
    }

    /// Slices the table out of `raw.file`.
    ///
    /// # Panics
    ///
    /// Panics when the table does not hold `vocab_size * dim` `f32` values or when its
    /// byte range lies outside the file.
    pub(crate) const fn from_raw(raw: RawModel) -> Self {
        let (head, _) = raw.file.split_at(raw.tensor_end);
        let (_, table) = head.split_at(raw.tensor_start);
        assert!(
            table.len() == raw.vocab_size * raw.dim * size_of::<f32>(),
            "model table size does not match its shape"
        );
        Self {
            vocab: Vocab::new(raw.vocab),
            table,
            vocab_size: raw.vocab_size,
            dim: raw.dim,
            unk_id: raw.unk_id,
            max_chars_per_word: raw.max_chars_per_word,
        }
    }

    /// Loads a model from an image that the `esp-agent-pack` command wrote.
    ///
    /// The image holds the vocabulary and the table in one slice, so firmware can map a
    /// flash partition, or copy it to PSRAM, and pass the bytes here. The bytes are read in
    /// place and need no alignment. Bytes after the end of the image, such as erased flash,
    /// are ignored. They are `'static` because a `Model` is `Copy` and shared by embedders.
    ///
    /// A packed model and a model embedded with [`model!`](crate::model!) from the same
    /// folder produce identical embeddings for the same input and embedder configuration.
    /// The packed image and the embedded model occupy separate storage, so
    /// [`same_as`](Self::same_as) returns `false` for that pair.
    /// The loader checks the header and vocabulary. Damage inside the table can go undetected.
    ///
    /// # Errors
    ///
    /// Returns [`ModelError::Truncated`] when the bytes end before the header or a section,
    /// [`ModelError::NotAModelImage`] when the magic is wrong, as in a partition that was
    /// never flashed, [`ModelError::UnsupportedVersion`] when the image has another format
    /// version, [`ModelError::InvalidShape`] when the table is empty or does not match its
    /// shape or the section layout, and [`ModelError::InvalidVocabulary`] when the vocabulary is malformed.
    pub fn from_bytes(bytes: &'static [u8]) -> Result<Self, ModelError> {
        let header = bytes.get(..HEADER_LEN).ok_or(ModelError::Truncated)?;
        if header[..MAGIC.len()] != MAGIC {
            return Err(ModelError::NotAModelImage);
        }
        let field = |at: usize| {
            u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
        };
        let found = field(8);
        if found != VERSION {
            return Err(ModelError::UnsupportedVersion { found });
        }
        let vocab_size = field(12) as usize;
        let dim = field(16) as usize;
        let unk_id = field(20);
        let max_chars_per_word = field(24) as usize;
        let table_len = field(40) as usize;

        let table_bytes = vocab_size
            .checked_mul(dim)
            .and_then(|values| values.checked_mul(size_of::<f32>()));
        if vocab_size == 0 || dim == 0 || table_bytes != Some(table_len) {
            return Err(ModelError::InvalidShape);
        }
        let vocab_offset = field(28) as usize;
        let vocab = section(bytes, vocab_offset, field(32) as usize)?;
        let table_offset = field(36) as usize;
        let table = section(bytes, table_offset, table_len)?;
        if vocab_offset != HEADER_LEN
            || (vocab_offset + vocab.len()).checked_next_multiple_of(4) != Some(table_offset)
        {
            return Err(ModelError::InvalidShape);
        }
        if unk_id as usize >= vocab_size || !Vocab::validate(vocab, vocab_size) {
            return Err(ModelError::InvalidVocabulary);
        }
        Ok(Self {
            vocab: Vocab::new(vocab),
            table,
            vocab_size,
            dim,
            unk_id,
            max_chars_per_word,
        })
    }

    /// Returns `true` when both models share their table and vocabulary and have equal shapes.
    ///
    /// This compares the addresses and lengths of the two slices for each model.
    /// The retrieval crate's `Agent::new` requires this check to pass for its model
    /// and the model in its knowledge store. Use a copy of the same handle for both.
    #[must_use]
    pub fn same_as(&self, other: &Self) -> bool {
        core::ptr::eq(self.table, other.table)
            && core::ptr::eq(self.vocab.blob(), other.vocab.blob())
            && self.vocab_size == other.vocab_size
            && self.dim == other.dim
    }

    /// Returns the little-endian `f32` table, a `[vocab_size, dim]` row-major matrix.
    pub(crate) const fn table(&self) -> &'static [u8] {
        self.table
    }

    /// Returns a tokenizer over this model's vocabulary that truncates at `max_length` tokens.
    pub(crate) const fn tokenizer(&self, max_length: usize) -> WordPieceTokenizer {
        WordPieceTokenizer::new(self.vocab, self.unk_id, self.max_chars_per_word, max_length)
    }
}

/// Slices `len` bytes at `offset` out of `bytes`, or reports the image as truncated.
fn section(bytes: &'static [u8], offset: usize, len: usize) -> Result<&'static [u8], ModelError> {
    offset
        .checked_add(len)
        .and_then(|end| bytes.get(offset..end))
        .ok_or(ModelError::Truncated)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use alloc::vec::Vec;
    use std::path::Path;

    use super::{Model, ModelError};
    use crate::_private::{RawModel, model};
    use crate::test_util;

    const ROWS: &[&[f32]] = &[&[1.0, 0.0], &[0.0, 1.0]];

    #[test]
    fn same_as_is_true_for_the_same_model() {
        let first = test_util::model(ROWS);
        let copy = first;

        assert!(first.same_as(&copy));
    }

    #[test]
    fn same_as_is_false_for_models_over_different_data() {
        let first = test_util::model(ROWS);
        let second = test_util::model(ROWS);

        assert!(!first.same_as(&second));
    }

    #[test]
    #[should_panic(expected = "model table size does not match its shape")]
    fn from_raw_rejects_a_table_of_the_wrong_size() {
        let _model = model(RawModel {
            file: &[0; 8],
            tensor_start: 0,
            tensor_end: 8,
            vocab: &[0; 4],
            vocab_size: 10,
            dim: 2,
            unk_id: 0,
            max_chars_per_word: 100,
        });
    }

    fn image() -> Vec<u8> {
        esp_agent_pack::pack(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/tiny-2d"
        )))
        .unwrap()
    }

    fn put(image: &mut [u8], at: usize, value: u32) {
        image[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn get(image: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(image[at..at + 4].try_into().unwrap())
    }

    fn with(image: &[u8], edit: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut copy = image.to_vec();
        edit(&mut copy);
        copy
    }

    fn load(bytes: Vec<u8>) -> Option<ModelError> {
        Model::from_bytes(bytes.leak()).err()
    }

    #[test]
    fn table_must_follow_the_vocabulary() {
        let mut bytes = image();
        let vocab_offset = get(&bytes, 28);
        put(&mut bytes, 36, vocab_offset);
        assert_eq!(load(bytes), Some(ModelError::InvalidShape));
    }

    #[test]
    fn vocabulary_requires_one_id_per_row() {
        let mut bytes = image();
        let vocab = get(&bytes, 28) as usize;
        let first = vocab + get(&bytes, vocab + 4) as usize;
        let second = vocab + get(&bytes, vocab + 8) as usize;
        let id = get(&bytes, first);
        put(&mut bytes, second, id);
        assert_eq!(load(bytes), Some(ModelError::InvalidVocabulary));
    }

    #[test]
    fn from_bytes_rejects_damaged_images() {
        let good = image();
        let vocab = get(&good, 28) as usize;
        let cases: &[(&str, Vec<u8>, ModelError)] = &[
            ("empty", Vec::new(), ModelError::Truncated),
            ("short header", good[..47].to_vec(), ModelError::Truncated),
            (
                "cut table",
                good[..good.len() - 1].to_vec(),
                ModelError::Truncated,
            ),
            (
                "erased_flash",
                alloc::vec![0xFF; good.len()],
                ModelError::NotAModelImage,
            ),
            (
                "bad magic",
                with(&good, |b| b[0] ^= 1),
                ModelError::NotAModelImage,
            ),
            (
                "version 2",
                with(&good, |b| put(b, 8, 2)),
                ModelError::UnsupportedVersion { found: 2 },
            ),
            (
                "zero dim",
                with(&good, |b| put(b, 16, 0)),
                ModelError::InvalidShape,
            ),
            (
                "short table_len",
                with(&good, |b| put(b, 40, 36)),
                ModelError::InvalidShape,
            ),
            (
                "vocab past end",
                with(&good, |b| put(b, 32, u32::MAX)),
                ModelError::Truncated,
            ),
            (
                "token count",
                with(&good, |b| put(b, vocab, 6)),
                ModelError::InvalidVocabulary,
            ),
            (
                "entry offset",
                with(&good, |b| put(b, vocab + 4, u32::MAX)),
                ModelError::InvalidVocabulary,
            ),
            (
                "unsorted",
                with(&good, |b| {
                    b[vocab + 4..vocab + 12].rotate_left(4);
                }),
                ModelError::InvalidVocabulary,
            ),
            (
                "invalid UTF-8 token",
                with(&good, |b| {
                    let count = get(b, vocab) as usize;
                    let last = vocab + get(b, vocab + 4 * count) as usize;
                    b[last + 5] = 0xff;
                }),
                ModelError::InvalidVocabulary,
            ),
            (
                "token id",
                with(&good, |b| {
                    let entry = get(b, vocab + 4) as usize;
                    put(b, vocab + entry, 99);
                }),
                ModelError::InvalidVocabulary,
            ),
            (
                "unk id",
                with(&good, |b| put(b, 20, 5)),
                ModelError::InvalidVocabulary,
            ),
        ];
        for (name, bytes, expected) in cases {
            assert_eq!(load(bytes.clone()), Some(*expected), "{name}");
        }
    }
}
