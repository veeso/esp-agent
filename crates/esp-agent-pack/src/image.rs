//! Packs a model folder into the single image that `Model::from_bytes` loads.
//!
//! An image is little-endian: a 72-byte header, the vocabulary blob, the scales, and the
//! embedding table, with zero padding up to a multiple of 4 bytes before the last two.
//!
//! | Offset | Size | Field                                                   |
//! | ------ | ---- | ------------------------------------------------------- |
//! | 0      | 8    | magic `b"ESPAGENT"`                                     |
//! | 8      | 4    | format version, `3`                                     |
//! | 12     | 4    | `vocab_size` (table rows)                               |
//! | 16     | 4    | `dim` (table columns)                                   |
//! | 20     | 4    | `unk_id`                                                |
//! | 24     | 4    | `max_chars_per_word`                                    |
//! | 28     | 4    | `vocab_offset` (from image start)                       |
//! | 32     | 4    | `vocab_len`                                             |
//! | 36     | 4    | `dtype`: 0 `f32`, 1 `f16`, 2 `i8`                       |
//! | 40     | 4    | `scale_mode`: 0 none, 1 one per table, 2 one per row    |
//! | 44     | 4    | `scales_offset` (from image start, multiple of 4)       |
//! | 48     | 4    | `scales_len` (bytes of `f32` scales)                    |
//! | 52     | 4    | `table_offset` (from image start, multiple of 4)        |
//! | 56     | 4    | `table_len` (`vocab_size * dim * bytes per weight`)     |
//! | 60     | 8    | `fingerprint` (FNV-1a 64 of the model's content)        |
//! | 68     | 4    | reserved, written as `0`                                |
//!
//! The reference page `Model Image Format` of the documentation defines the fingerprint.

use std::fmt;
use std::path::Path;

use crate::compile::{CompileError, CompiledModel, compile};
use crate::encode::{EncodedTable, Encoding, encode_table};

/// The first eight bytes of every model image.
pub const MAGIC: [u8; 8] = *b"ESPAGENT";

/// The format version this crate writes.
pub const VERSION: u32 = 3;

/// Bytes in the image header, which is also the offset of the vocabulary.
pub const HEADER_LEN: usize = 72;

/// Bytes the scales and the table are aligned to inside the image.
const SECTION_ALIGN: usize = 4;

/// The FNV-1a 64 offset basis.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// The FNV-1a 64 prime.
const FNV_PRIME: u64 = 0x100_0000_01b3;

/// Folds `bytes` into an FNV-1a 64 `hash`.
fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME)
    })
}

/// Returns the 64-bit FNV-1a fingerprint of a model's content.
///
/// It hashes `vocab_size`, `dim`, `unk_id`, `max_chars_per_word`, `dtype`, and `scale_mode`, each
/// as a little-endian `u64`, then the vocabulary blob, the scales, and the table. It leaves
/// out offsets and padding, so a packed image and a `model!` expansion of the same folder
/// and encoding get the same value. `Model::from_bytes` recomputes it.
#[doc(hidden)]
#[must_use]
pub fn fingerprint(model: &CompiledModel, table: &EncodedTable<'_>) -> u64 {
    let (dtype, scale_mode) = table.encoding.codes();
    let fields = [
        model.vocab_size as u64,
        model.dim as u64,
        u64::from(model.unk_id),
        model.max_chars_per_word as u64,
        u64::from(dtype),
        u64::from(scale_mode),
    ];
    let hash = fields
        .iter()
        .fold(FNV_OFFSET, |hash, field| fnv1a(hash, &field.to_le_bytes()));
    let hash = fnv1a(hash, &model.vocab_blob);
    let hash = fnv1a(hash, &table.scales);
    fnv1a(hash, &table.weights)
}

/// Why a model folder cannot be packed.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PackError {
    /// The model folder cannot be compiled.
    Compile(CompileError),
    /// An `f32` weight would round to infinity in `f16`.
    F16WeightOutOfRange {
        /// The row of the offending weight.
        row: usize,
        /// The column of the offending weight.
        column: usize,
    },
    /// An 8-bit scale would decode a signed byte to infinity.
    Int8ScaleOutOfRange {
        /// The affected row, or `None` if the whole table shares the scale.
        row: Option<usize>,
    },
    /// A value does not fit its 32-bit header field.
    TooLarge {
        /// The name of the header field.
        field: &'static str,
    },
    /// The name of a table encoding is not known.
    UnknownEncoding {
        /// The name that was given.
        found: String,
    },
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Compile(error) => error.fmt(f),
            Self::F16WeightOutOfRange { row, column } => {
                write!(f, "the weight at row {row}, column {column} overflows f16")
            }
            Self::Int8ScaleOutOfRange { row: Some(row) } => {
                write!(f, "the 8-bit scale for row {row} is out of range")
            }
            Self::Int8ScaleOutOfRange { row: None } => {
                f.write_str("the 8-bit table scale is out of range")
            }
            Self::TooLarge { field } => {
                write!(
                    f,
                    "the model's {field} does not fit the 32-bit image header"
                )
            }
            Self::UnknownEncoding { found } => write!(
                f,
                "unknown encoding {found:?}: use f32, f16, int8-table, or int8-row"
            ),
        }
    }
}

impl std::error::Error for PackError {}

impl From<CompileError> for PackError {
    fn from(error: CompileError) -> Self {
        Self::Compile(error)
    }
}

/// Packs the model folder at `dir` into one model image with an `f32` table.
///
/// `dir` must hold `tokenizer.json` and `model.safetensors`, as for `model!`. The result is
/// what `Model::from_bytes` expects.
///
/// # Errors
///
/// Returns [`PackError::Compile`] when the folder is not a valid model and
/// [`PackError::TooLarge`] when a value does not fit the 32-bit header.
pub fn pack(dir: &Path) -> Result<Vec<u8>, PackError> {
    pack_with(dir, Encoding::F32)
}

/// Packs the model folder at `dir` into one model image with its table stored as `encoding`.
///
/// # Errors
///
/// Returns [`PackError::Compile`] when the folder is not a valid model,
/// [`PackError::TooLarge`] when a value does not fit the 32-bit header,
/// [`PackError::F16WeightOutOfRange`] when a weight rounds to infinity in `f16`, and
/// [`PackError::Int8ScaleOutOfRange`] when a scale is too large for 8-bit decoding.
pub fn pack_with(dir: &Path, encoding: Encoding) -> Result<Vec<u8>, PackError> {
    encode(&compile(dir)?, encoding)
}

/// Writes the vocabulary and the encoded table of a validated snapshot.
fn encode(model: &CompiledModel, encoding: Encoding) -> Result<Vec<u8>, PackError> {
    let table = encode_table(model, encoding)?;
    let (dtype, scale_mode) = table.encoding.codes();

    let scales_offset = (HEADER_LEN + model.vocab_blob.len()).next_multiple_of(SECTION_ALIGN);
    let table_offset = (scales_offset + table.scales.len()).next_multiple_of(SECTION_ALIGN);
    let mut image = Vec::with_capacity(table_offset + table.weights.len());
    image.extend_from_slice(&MAGIC);
    for value in [
        VERSION,
        to_u32(model.vocab_size, "vocab_size")?,
        to_u32(model.dim, "dim")?,
        model.unk_id,
        to_u32(model.max_chars_per_word, "max_chars_per_word")?,
        to_u32(HEADER_LEN, "vocab_offset")?,
        to_u32(model.vocab_blob.len(), "vocab_len")?,
        dtype,
        scale_mode,
        to_u32(scales_offset, "scales_offset")?,
        to_u32(table.scales.len(), "scales_len")?,
        to_u32(table_offset, "table_offset")?,
        to_u32(table.weights.len(), "table_len")?,
    ] {
        image.extend_from_slice(&value.to_le_bytes());
    }
    image.extend_from_slice(&fingerprint(model, &table).to_le_bytes());
    image.extend_from_slice(&0_u32.to_le_bytes());
    image.extend_from_slice(&model.vocab_blob);
    image.resize(scales_offset, 0);
    image.extend_from_slice(&table.scales);
    image.resize(table_offset, 0);
    image.extend_from_slice(&table.weights);
    Ok(image)
}

/// Narrows `value` to a header field, naming the field when it does not fit.
fn to_u32(value: usize, field: &'static str) -> Result<u32, PackError> {
    u32::try_from(value).map_err(|_| PackError::TooLarge { field })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{valid, write_model};
    use crate::{Encoding, compile};

    fn field(image: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(image[at..at + 4].try_into().expect("four bytes"))
    }

    #[test]
    fn packing_rejects_weights_outside_the_selected_encoding() {
        let cases = [
            (Encoding::F16, 65_520.0, "row 1, column 0"),
            (Encoding::Int8PerTable, f32::MAX, "table scale"),
            (Encoding::Int8PerRow, f32::MAX, "scale for row 1"),
        ];
        for (encoding, weight, context) in cases {
            let (tokenizer, header, mut data) = valid();
            data[8..12].copy_from_slice(&weight.to_le_bytes());
            let folder = write_model("pack-weight-limit", tokenizer, header, &data);

            pack(folder.path()).expect("the f32 table can be packed");
            let error = pack_with(folder.path(), encoding)
                .expect_err("the weights exceed the selected encoding")
                .to_string();
            assert!(error.contains(context), "{encoding:?}: {error}");
        }
    }

    #[test]
    fn pack_writes_the_header() {
        let (tokenizer, header, data) = valid();
        let dir = write_model("pack-header", tokenizer, header, &data);
        let image = pack(dir.path()).expect("the model packs");
        let model = compile(dir.path()).expect("the model compiles");

        assert_eq!(image[..8], MAGIC);
        assert_eq!(field(&image, 8), 3); // version
        assert_eq!(field(&image, 12), 2); // vocab_size
        assert_eq!(field(&image, 16), 2); // dim
        assert_eq!(field(&image, 20), 0); // unk_id
        assert_eq!(field(&image, 24), 100); // max_chars_per_word
        assert_eq!(field(&image, 28), 72); // vocab_offset
        assert_eq!(field(&image, 32) as usize, model.vocab_blob.len());
        assert_eq!(field(&image, 36), 0); // dtype
        assert_eq!(field(&image, 40), 0); // scale_mode
        let table_offset = (72 + model.vocab_blob.len()).next_multiple_of(4);
        assert_eq!(field(&image, 44) as usize, table_offset); // scales_offset
        assert_eq!(field(&image, 48), 0); // scales_len
        assert_eq!(field(&image, 52) as usize, table_offset);
        assert_eq!(field(&image, 56), 16); // table_len
        let table = encode_table(&model, Encoding::F32).expect("the table encodes");
        assert_eq!(
            u64::from_le_bytes(image[60..68].try_into().unwrap()),
            fingerprint(&model, &table)
        );
        assert_eq!(field(&image, 68), 0); // reserved
        assert_eq!(image.len(), table_offset + 16);
    }

    #[test]
    fn fnv1a_matches_the_published_vectors() {
        assert_eq!(fnv1a(FNV_OFFSET, b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(FNV_OFFSET, b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(FNV_OFFSET, b"foobar"), 0x8594_4171_f739_67e8);
        // Hashing in two parts equals hashing the whole.
        assert_eq!(
            fnv1a(fnv1a(FNV_OFFSET, b"foo"), b"bar"),
            0x8594_4171_f739_67e8
        );
    }

    #[test]
    fn fingerprint_tells_weights_and_encodings_apart() {
        let (tokenizer, header, data) = valid();
        let base =
            compile(write_model("fp-a", tokenizer.clone(), header.clone(), &data).path()).unwrap();
        let mut changed = data.clone();
        changed[0] ^= 1;
        let other = compile(write_model("fp-b", tokenizer, header, &changed).path()).unwrap();
        let f32_table = encode_table(&base, Encoding::F32).unwrap();
        let row_table = encode_table(&base, Encoding::Int8PerRow).unwrap();
        let a = fingerprint(&base, &f32_table);
        assert_ne!(
            a,
            fingerprint(&other, &encode_table(&other, Encoding::F32).unwrap())
        );
        assert_ne!(a, fingerprint(&base, &row_table));
    }

    #[test]
    fn pack_copies_the_vocabulary_and_the_table() {
        let (tokenizer, header, _) = valid();
        let data: Vec<u8> = (1..=16).collect();
        let model = compile(write_model("pack-sections", tokenizer, header, &data).path())
            .expect("the model compiles");
        // The temporary model folder has been removed. Only the validated bytes remain.
        let image = encode(&model, Encoding::F32).expect("the snapshot packs");

        let vocab_len = field(&image, 32) as usize;
        assert_eq!(image[72..72 + vocab_len], model.vocab_blob[..]);
        let table_offset = field(&image, 52) as usize;
        assert_eq!(image[table_offset..], data[..]);
    }

    #[test]
    fn pack_writes_int8_row_sections() {
        let (tokenizer, header, _) = valid();
        let data: Vec<u8> = [127.0f32, -127.0, 254.0, 2.0]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        let dir = write_model("pack-int8", tokenizer, header, &data);
        let image = pack_with(dir.path(), Encoding::Int8PerRow).expect("the model packs");

        assert_eq!(field(&image, 36), 2); // dtype
        assert_eq!(field(&image, 40), 2); // scale_mode
        let scales_offset = field(&image, 44) as usize;
        assert_eq!(field(&image, 48), 8); // scales_len
        let table_offset = field(&image, 52) as usize;
        assert_eq!(table_offset, scales_offset + 8);
        assert_eq!(field(&image, 56), 4); // table_len
        assert_eq!(
            image[scales_offset..table_offset],
            [1.0f32.to_le_bytes(), 2.0f32.to_le_bytes()].concat()
        );
        assert_eq!(image[table_offset..], [127, 129, 127, 1]);
    }

    #[test]
    fn pack_reports_compile_errors() {
        let dir = tempfile::tempdir().expect("the temporary folder can be created");
        assert!(matches!(pack(dir.path()), Err(PackError::Compile(_))));
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn header_fields_beyond_u32_are_too_large() {
        assert_eq!(
            to_u32(1 << 32, "dim"),
            Err(PackError::TooLarge { field: "dim" })
        );
        assert_eq!(to_u32(7, "dim"), Ok(7));
    }
}
