//! A WordPiece embedding model that lives in flash.

use core::fmt;

use crate::_private::RawModel;
use crate::encoding::Encoding;
use crate::tokenizer::{Vocab, WordPieceTokenizer};

// The model image format is written by `esp-agent-pack`: keep these in step with it.

/// The first eight bytes of a model image.
const MAGIC: [u8; 8] = *b"ESPAGENT";

/// The only image format version this library reads.
const VERSION: u32 = 3;

/// Bytes in the image header.
const HEADER_LEN: usize = 72;

/// The FNV-1a 64 offset basis.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// The FNV-1a 64 prime.
const FNV_PRIME: u64 = 0x100_0000_01b3;

/// Largest scale that decodes any signed byte, including -128, to a finite weight.
const MAX_INT8_SCALE: f32 = f32::MAX / 128.0;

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
    /// The data type and scale layout codes are unknown or do not go together.
    UnsupportedEncoding {
        /// The data type code the image declares.
        dtype: u32,
        /// The scale layout code the image declares.
        scale_mode: u32,
    },
    /// The image's encoding is valid but this build lacks its Cargo feature.
    EncodingDisabled {
        /// The encoding the image declares.
        encoding: Encoding,
    },
    /// The scales section has the wrong length for the encoding, or a scale is out of range.
    InvalidScales,
    /// The content of the image does not match the fingerprint in its header.
    FingerprintMismatch,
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
            Self::UnsupportedEncoding { dtype, scale_mode } => write!(
                f,
                "the model image has the unsupported data type {dtype} with scale mode {scale_mode}"
            ),
            Self::EncodingDisabled { encoding } => write!(
                f,
                "the model image has the encoding {encoding}, which this build does not enable"
            ),
            Self::InvalidScales => f.write_str("the model image has invalid scales"),
            Self::FingerprintMismatch => {
                f.write_str("the model image does not match its fingerprint")
            }
        }
    }
}

impl core::error::Error for ModelError {}

/// A WordPiece tokenizer and its embedding table, read in place from model bytes.
///
/// Create one with [`model!`](crate::model!), or at run time from a packed image with
/// [`Model::from_bytes`]. A `Model` is a handful of words that point at the model data,
/// so it is `Copy` and can be shared by any number of embedders. The byte slice defaults
/// to `&'static [u8]` for firmware; loading a borrowed image ties the model to that slice.
#[derive(Clone, Copy)]
pub struct Model<B: AsRef<[u8]> = &'static [u8]> {
    vocab: Vocab<B>,
    table: B,
    scales: B,
    encoding: Encoding,
    vocab_size: usize,
    dim: usize,
    unk_id: u32,
    max_chars_per_word: usize,
    fingerprint: u64,
}

impl<B: AsRef<[u8]>> core::fmt::Debug for Model<B> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Model")
            .field("vocab", &self.vocab)
            .field("table_bytes", &self.table.as_ref().len())
            .field("encoding", &self.encoding)
            .field("scales_bytes", &self.scales.as_ref().len())
            .field("vocab_size", &self.vocab_size)
            .field("dim", &self.dim)
            .field("unk_id", &self.unk_id)
            .field("max_chars_per_word", &self.max_chars_per_word)
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

impl<'a> Model<&'a [u8]> {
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

    /// Returns how the table stores its weights.
    #[must_use]
    pub const fn encoding(&self) -> Encoding {
        self.encoding
    }

    /// Returns the 64-bit FNV-1a fingerprint of the model's content.
    ///
    /// The fingerprint covers the shape, the tokenizer settings, the encoding, the
    /// vocabulary, the scales, and the table. It is the same for a folder packed with
    /// `esp-agent-pack` and for the same folder embedded with [`model!`](crate::model!) in
    /// the same encoding. It is a non-cryptographic content identifier: different models
    /// can share a fingerprint. Store it next to vectors you embed ahead of time so a
    /// consumer can reject a differing fingerprint.
    #[must_use]
    pub const fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// Slices the table out of `raw.file`.
    ///
    /// # Panics
    ///
    /// Panics when this build does not enable the encoding, when the table does not hold
    /// `vocab_size * dim` weights, when its byte range lies outside the file, or when the
    /// scales do not match the encoding.
    pub(crate) const fn from_raw(raw: RawModel) -> Self {
        assert!(
            cfg!(feature = "f16") || !matches!(raw.encoding, Encoding::F16),
            "enable the `f16` feature of esp-agent-model"
        );
        assert!(
            cfg!(feature = "int8")
                || !matches!(raw.encoding, Encoding::Int8PerRow | Encoding::Int8PerTable),
            "enable the `int8` feature of esp-agent-model"
        );
        let (head, _) = raw.file.split_at(raw.tensor_end);
        let (_, table) = head.split_at(raw.tensor_start);
        assert!(
            table.len() == raw.vocab_size * raw.dim * raw.encoding.bytes_per_weight(),
            "model table size does not match its shape"
        );
        assert!(
            raw.scales.len() == scales_len(raw.encoding, raw.vocab_size),
            "model scales do not match the encoding"
        );
        Self {
            vocab: Vocab::new(raw.vocab),
            table,
            scales: raw.scales,
            encoding: raw.encoding,
            vocab_size: raw.vocab_size,
            dim: raw.dim,
            unk_id: raw.unk_id,
            max_chars_per_word: raw.max_chars_per_word,
            fingerprint: raw.fingerprint,
        }
    }

    /// Loads a model from an image that the `esp-agent-pack` command wrote.
    ///
    /// The image holds the vocabulary, the scales, and the table in one slice, so firmware can map a
    /// flash partition, or copy it to PSRAM, and pass the bytes here. The bytes are read in
    /// place and need no alignment. Bytes after the end of the image, such as erased flash,
    /// are ignored. The returned model borrows the image for as long as it is used.
    ///
    /// A packed model and a model embedded with [`model!`](crate::model!) produce identical
    /// embeddings when the folder, encoding, input, and embedder configuration match.
    /// The packed image and the embedded model occupy separate storage, so
    /// [`same_as`](Self::same_as) returns `false` for that pair.
    /// The loader validates the image structure separately from the fingerprint check.
    /// It hashes the model content, excluding alignment padding and reserved header bytes,
    /// so loading takes longer for a larger model.
    ///
    /// An `f32` image loads in every build. An `f16` image needs the `f16` feature, and an
    /// 8-bit image needs the `int8` feature.
    ///
    /// # Errors
    ///
    /// Returns [`ModelError::Truncated`] when the bytes end before the header or a section,
    /// [`ModelError::NotAModelImage`] when the magic is wrong, as in a partition that was
    /// never flashed, [`ModelError::UnsupportedVersion`] when the image has another format
    /// version, [`ModelError::UnsupportedEncoding`] when the data type and scale layout are
    /// unknown or do not go together, [`ModelError::EncodingDisabled`] when this build lacks
    /// the feature of the encoding, [`ModelError::InvalidShape`] when the table is empty or
    /// does not match its shape or the section layout, [`ModelError::InvalidScales`] when
    /// the scales do not match the encoding or would decode an 8-bit code to a nonfinite
    /// weight or are negative, [`ModelError::InvalidVocabulary`] when the vocabulary is
    /// malformed, and [`ModelError::FingerprintMismatch`] when the content does not match
    /// the fingerprint in the header.
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self, ModelError> {
        let header = bytes.get(..HEADER_LEN).ok_or(ModelError::Truncated)?;
        if header[..MAGIC.len()] != MAGIC {
            return Err(ModelError::NotAModelImage);
        }
        let field = |at: usize| {
            u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
        };
        let stored_fingerprint = u64::from_le_bytes([
            header[60], header[61], header[62], header[63], header[64], header[65], header[66],
            header[67],
        ]);
        let found = field(8);
        if found != VERSION {
            return Err(ModelError::UnsupportedVersion { found });
        }
        let vocab_size = field(12) as usize;
        let dim = field(16) as usize;
        let unk_id = field(20);
        let max_chars_per_word = field(24) as usize;
        if vocab_size == 0 || dim == 0 {
            return Err(ModelError::InvalidShape);
        }
        let (dtype, scale_mode) = (field(36), field(40));
        let encoding = Encoding::from_codes(dtype, scale_mode)
            .ok_or(ModelError::UnsupportedEncoding { dtype, scale_mode })?;
        if !encoding.is_enabled() {
            return Err(ModelError::EncodingDisabled { encoding });
        }
        let table_len = field(56) as usize;
        let table_bytes = vocab_size
            .checked_mul(dim)
            .and_then(|values| values.checked_mul(encoding.bytes_per_weight()));
        if table_bytes != Some(table_len) {
            return Err(ModelError::InvalidShape);
        }
        // The table check bounds `vocab_size * dim`, not the four bytes of every row scale.
        if encoding == Encoding::Int8PerRow && vocab_size.checked_mul(size_of::<f32>()).is_none() {
            return Err(ModelError::InvalidShape);
        }
        let scales_len = field(48) as usize;
        if scales_len != self::scales_len(encoding, vocab_size) {
            return Err(ModelError::InvalidScales);
        }
        let vocab_offset = field(28) as usize;
        let vocab = section(bytes, vocab_offset, field(32) as usize)?;
        let scales_offset = field(44) as usize;
        let scales = section(bytes, scales_offset, scales_len)?;
        let table_offset = field(52) as usize;
        let table = section(bytes, table_offset, table_len)?;
        if vocab_offset != HEADER_LEN
            || (vocab_offset + vocab.len()).checked_next_multiple_of(4) != Some(scales_offset)
            || (scales_offset + scales_len).checked_next_multiple_of(4) != Some(table_offset)
        {
            return Err(ModelError::InvalidShape);
        }
        let valid = |scale: &[u8; 4]| (0.0..=MAX_INT8_SCALE).contains(&f32::from_le_bytes(*scale));
        if !scales.as_chunks::<4>().0.iter().all(valid) {
            return Err(ModelError::InvalidScales);
        }
        if unk_id as usize >= vocab_size || !Vocab::validate(vocab, vocab_size) {
            return Err(ModelError::InvalidVocabulary);
        }
        let fields = [
            vocab_size as u64,
            dim as u64,
            u64::from(unk_id),
            max_chars_per_word as u64,
            u64::from(dtype),
            u64::from(scale_mode),
        ];
        if fingerprint(fields, vocab, scales, table) != stored_fingerprint {
            return Err(ModelError::FingerprintMismatch);
        }
        Ok(Self {
            vocab: Vocab::new(vocab),
            table,
            scales,
            encoding,
            vocab_size,
            dim,
            unk_id,
            max_chars_per_word,
            fingerprint: stored_fingerprint,
        })
    }

    /// Returns `true` when both models share their table and vocabulary and have equal shapes.
    ///
    /// This compares the addresses and lengths of the two slices for each model.
    /// Use a copy of the same handle wherever two embedders must share a model.
    #[must_use]
    pub fn same_as(&self, other: &Self) -> bool {
        core::ptr::eq(self.table, other.table)
            && core::ptr::eq(self.vocab.blob(), other.vocab.blob())
            && self.vocab_size == other.vocab_size
            && self.dim == other.dim
    }

    /// Returns the little-endian `f32` scales: none, one, or one per row, as the encoding
    /// says.
    #[cfg(feature = "int8")]
    pub(crate) const fn scales(&self) -> &'a [u8] {
        self.scales
    }

    /// Returns the table, a `[vocab_size, dim]` row-major matrix stored as the encoding says.
    pub(crate) const fn table(&self) -> &'a [u8] {
        self.table
    }

    /// Returns a tokenizer over this model's vocabulary that truncates at `max_length` tokens.
    pub(crate) const fn tokenizer(&self, max_length: usize) -> WordPieceTokenizer<&'a [u8]> {
        WordPieceTokenizer::new(self.vocab, self.unk_id, self.max_chars_per_word, max_length)
    }
}

/// Folds `bytes` into an FNV-1a 64 `hash`.
fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME)
    })
}

/// Returns the fingerprint of a model's content, as `esp-agent-pack` computes it.
///
/// `fields` is `[vocab_size, dim, unk_id, max_chars_per_word, dtype, scale_mode]`. Each field
/// is hashed as a little-endian `u64`, followed by the vocabulary, the scales, and the table.
pub(crate) fn fingerprint(fields: [u64; 6], vocab: &[u8], scales: &[u8], table: &[u8]) -> u64 {
    let hash = fields
        .iter()
        .fold(FNV_OFFSET, |hash, field| fnv1a(hash, &field.to_le_bytes()));
    [vocab, scales, table].into_iter().fold(hash, fnv1a)
}

/// Returns the bytes of scales an encoding stores for a table of `vocab_size` rows.
const fn scales_len(encoding: Encoding, vocab_size: usize) -> usize {
    match encoding {
        Encoding::F32 | Encoding::F16 => 0,
        Encoding::Int8PerTable => size_of::<f32>(),
        Encoding::Int8PerRow => vocab_size * size_of::<f32>(),
    }
}

/// Slices `len` bytes at `offset` out of `bytes`, or reports the image as truncated.
fn section(bytes: &[u8], offset: usize, len: usize) -> Result<&[u8], ModelError> {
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

    use super::{HEADER_LEN, Model, ModelError};
    use crate::_private::{RawModel, model};
    use crate::{Encoding, test_util};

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
            scales: &[],
            encoding: Encoding::F32,
            vocab: &[0; 4],
            vocab_size: 10,
            dim: 2,
            unk_id: 0,
            max_chars_per_word: 100,
            fingerprint: 0,
        });
    }

    /// A 2x2 version 3 image over a two-token vocabulary.
    fn image_v3(codes: (u32, u32), scales: &[f32], weights: &[u8]) -> Vec<u8> {
        let scales: Vec<u8> = scales.iter().flat_map(|s| s.to_le_bytes()).collect();
        let vocab = test_util::vocab_blob(&[("[UNK]", 0), ("un", 1)]);
        let len = |bytes: &[u8]| u32::try_from(bytes.len()).unwrap();
        let scales_offset = (72 + len(vocab)).next_multiple_of(4);
        let table_offset = (scales_offset + len(&scales)).next_multiple_of(4);
        let fingerprint = super::fingerprint(
            [2, 2, 0, 100, u64::from(codes.0), u64::from(codes.1)],
            vocab,
            &scales,
            weights,
        );
        let mut image = b"ESPAGENT".to_vec();
        for value in [
            3, // version
            2, // vocab_size
            2, // dim
            0, // unk_id
            100,
            72,
            len(vocab),
            codes.0,
            codes.1,
            scales_offset,
            len(&scales),
            table_offset,
            len(weights),
        ] {
            image.extend_from_slice(&value.to_le_bytes());
        }
        image.extend_from_slice(&fingerprint.to_le_bytes());
        image.extend_from_slice(&0_u32.to_le_bytes());
        image.extend_from_slice(vocab);
        image.resize(scales_offset as usize, 0);
        image.extend_from_slice(&scales);
        image.resize(table_offset as usize, 0);
        image.extend_from_slice(weights);
        image
    }

    /// The packed `tiny-2d` fixture.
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

    #[cfg(feature = "int8")]
    fn put_f32(image: &mut [u8], at: usize, value: f32) {
        put(image, at, value.to_bits());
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
        put(&mut bytes, 52, vocab_offset);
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
        assert_ne!(get(&good, 20), 0);
        let cases: &[(&str, Vec<u8>, ModelError)] = &[
            ("empty", Vec::new(), ModelError::Truncated),
            ("short header", good[..71].to_vec(), ModelError::Truncated),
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
                with(&good, |b| put(b, 56, 36)),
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
                "unk id out of range",
                with(&good, |b| put(b, 20, 5)),
                ModelError::InvalidVocabulary,
            ),
            (
                "unk id changed within range",
                with(&good, |b| put(b, 20, 0)),
                ModelError::FingerprintMismatch,
            ),
            (
                "flipped table byte",
                with(&good, |b| {
                    let last = b.len() - 1;
                    b[last] ^= 1;
                }),
                ModelError::FingerprintMismatch,
            ),
            (
                "flipped fingerprint",
                with(&good, |b| b[60] ^= 1),
                ModelError::FingerprintMismatch,
            ),
            (
                "max_chars_per_word changed",
                with(&good, |b| put(b, 24, 7)),
                ModelError::FingerprintMismatch,
            ),
        ];
        for (name, bytes, expected) in cases {
            assert_eq!(load(bytes.clone()), Some(*expected), "{name}");
        }
    }

    #[test]
    fn fingerprint_ignores_bytes_outside_model_content() {
        let good = image();
        let vocab_end = (get(&good, 28) + get(&good, 32)) as usize;
        let scales_offset = get(&good, 44) as usize;
        assert!(
            vocab_end < scales_offset,
            "the fixture needs alignment padding"
        );
        let cases = [
            (
                "padding",
                with(&good, |b| b[vocab_end..scales_offset].fill(0xa5)),
            ),
            (
                "reserved header",
                with(&good, |b| b[68..HEADER_LEN].fill(0xa5)),
            ),
            (
                "erased flash",
                with(&good, |b| b.extend_from_slice(&[0xff; 16])),
            ),
        ];
        let expected = Model::from_bytes(good.leak()).unwrap().fingerprint();
        for (name, bytes) in cases {
            let fingerprint = Model::from_bytes(bytes.leak()).map(|model| model.fingerprint());
            assert_eq!(fingerprint, Ok(expected), "{name}");
        }
    }

    #[test]
    fn f32_images_load_in_every_build() {
        let model = Model::from_bytes(image().leak()).unwrap();
        assert_eq!(model.encoding(), Encoding::F32);
    }

    #[cfg(feature = "int8")]
    #[test]
    fn int8_scale_at_the_limit_decodes_the_largest_signed_magnitude() {
        let max_scale = f32::MAX / 128.0;
        let table = [128_u8, 0, 0, 0];
        for (codes, scales) in [((2, 1), &[max_scale][..]), ((2, 2), &[max_scale, 0.0][..])] {
            let model = Model::from_bytes(image_v3(codes, scales, &table).leak()).unwrap();
            let mut embedder = crate::Embedder::new(model);
            embedder.config_mut().normalize = false;
            let mut out = [0.0; 2];
            embedder.pool(&[0], &mut out);
            assert_eq!(out, [-f32::MAX, 0.0]);
            embedder.pool(&[0, 0], &mut out);
            assert_eq!(out, [-f32::MAX, 0.0]);
        }
    }

    #[cfg(feature = "int8")]
    #[test]
    fn v3_rejects_malformed_layouts() {
        let row = image_v3((2, 2), &[0.5, 0.25], &[1, 2, 3, 4]);
        let scales = get(&row, 44) as usize;
        let cases: &[(&str, Vec<u8>, ModelError)] = &[
            ("short v3 header", row[..71].to_vec(), ModelError::Truncated),
            (
                "f16 with row scales",
                with(&row, |b| put(b, 36, 1)),
                ModelError::UnsupportedEncoding {
                    dtype: 1,
                    scale_mode: 2,
                },
            ),
            (
                "unknown dtype",
                with(&row, |b| put(b, 36, 7)),
                ModelError::UnsupportedEncoding {
                    dtype: 7,
                    scale_mode: 2,
                },
            ),
            (
                "i8 without scales",
                with(&row, |b| put(b, 40, 0)),
                ModelError::UnsupportedEncoding {
                    dtype: 2,
                    scale_mode: 0,
                },
            ),
            (
                "table scale with row-sized scales",
                with(&row, |b| put(b, 40, 1)),
                ModelError::InvalidScales,
            ),
            (
                "row scales too short",
                with(&row, |b| put(b, 48, 4)),
                ModelError::InvalidScales,
            ),
            (
                "negative scale",
                with(&row, |b| put_f32(b, scales, -1.0)),
                ModelError::InvalidScales,
            ),
            (
                "NaN scale",
                with(&row, |b| put_f32(b, scales + 4, f32::NAN)),
                ModelError::InvalidScales,
            ),
            (
                "finite scale beyond the signed code range",
                with(&row, |b| put_f32(b, scales, (f32::MAX / 128.0).next_up())),
                ModelError::InvalidScales,
            ),
            (
                "table_len for f32",
                with(&row, |b| put(b, 56, 16)),
                ModelError::InvalidShape,
            ),
            (
                "misaligned scales",
                with(&row, |b| put(b, 44, get(&row, 44) + 2)),
                ModelError::InvalidShape,
            ),
            (
                "table before scales",
                with(&row, |b| put(b, 52, get(&row, 44))),
                ModelError::InvalidShape,
            ),
            (
                "cut table",
                row[..row.len() - 1].to_vec(),
                ModelError::Truncated,
            ),
        ];
        for (name, bytes, expected) in cases {
            assert_eq!(load(bytes.clone()), Some(*expected), "{name}");
        }
    }

    #[cfg(feature = "int8")]
    #[test]
    fn int8_row_fingerprint_covers_scales_and_vocabulary() {
        let row = image_v3((2, 2), &[0.5, 0.25], &[1, 2, 3, 4]);
        let scales = get(&row, 44) as usize;
        let vocab = get(&row, 28) as usize;
        let token = vocab + get(&row, vocab + 8) as usize + 5;
        assert_eq!(&row[token..token + 2], b"un");

        let changed_scale = with(&row, |b| put_f32(b, scales, 1.0));
        let changed_token = with(&row, |b| b[token + 1] = b'p');

        assert_eq!(load(changed_scale), Some(ModelError::FingerprintMismatch));
        assert_eq!(load(changed_token), Some(ModelError::FingerprintMismatch));
    }

    #[cfg(not(feature = "int8"))]
    #[test]
    fn int8_images_need_the_int8_feature() {
        let bytes = image_v3((2, 2), &[0.5, 0.25], &[1, 2, 3, 4]);
        assert_eq!(
            load(bytes),
            Some(ModelError::EncodingDisabled {
                encoding: Encoding::Int8PerRow
            })
        );
    }

    #[cfg(not(feature = "f16"))]
    #[test]
    fn f16_images_need_the_f16_feature() {
        let bytes = image_v3((1, 0), &[], &[0; 8]);
        assert_eq!(
            load(bytes),
            Some(ModelError::EncodingDisabled {
                encoding: Encoding::F16
            })
        );
    }

    #[cfg(not(feature = "int8"))]
    #[test]
    #[should_panic(expected = "enable the `int8` feature of esp-agent-model")]
    fn from_raw_rejects_a_disabled_encoding() {
        let _model = model(RawModel {
            file: &[0; 4],
            tensor_start: 0,
            tensor_end: 4,
            scales: &[0; 8],
            encoding: Encoding::Int8PerRow,
            vocab: &[0; 4],
            vocab_size: 2,
            dim: 2,
            unk_id: 0,
            max_chars_per_word: 100,
            fingerprint: 0,
        });
    }

    #[cfg(feature = "int8")]
    #[test]
    #[should_panic(expected = "model scales do not match the encoding")]
    fn from_raw_rejects_scales_of_the_wrong_size() {
        let _model = model(RawModel {
            file: &[0; 4],
            tensor_start: 0,
            tensor_end: 4,
            scales: &[0; 4],
            encoding: Encoding::Int8PerRow,
            vocab: &[0; 4],
            vocab_size: 2,
            dim: 2,
            unk_id: 0,
            max_chars_per_word: 100,
            fingerprint: 0,
        });
    }
}
