//! Packs a model folder into the single image that `Model::from_bytes` loads.
//!
//! An image is little-endian: a 48-byte header, the vocabulary blob, zero padding up to a
//! multiple of 4 bytes, then the `f32` embedding table.
//!
//! | Offset | Size | Field                                            |
//! | ------ | ---- | ------------------------------------------------ |
//! | 0      | 8    | magic `b"ESPAGENT"`                              |
//! | 8      | 4    | format version, `1`                              |
//! | 12     | 4    | `vocab_size` (table rows)                        |
//! | 16     | 4    | `dim` (table columns)                            |
//! | 20     | 4    | `unk_id`                                         |
//! | 24     | 4    | `max_chars_per_word`                             |
//! | 28     | 4    | `vocab_offset` (from image start)                |
//! | 32     | 4    | `vocab_len`                                      |
//! | 36     | 4    | `table_offset` (from image start, multiple of 4) |
//! | 40     | 4    | `table_len` (`vocab_size * dim * 4`)             |
//! | 44     | 4    | reserved, written as `0`                         |

use std::fmt;
use std::path::Path;

use crate::compile::{CompileError, CompiledModel, compile};

/// The first eight bytes of every model image.
pub const MAGIC: [u8; 8] = *b"ESPAGENT";

/// The format version this crate writes.
pub const VERSION: u32 = 1;

/// Bytes in the image header, which is also the offset of the vocabulary.
pub const HEADER_LEN: usize = 48;

/// Bytes the table is aligned to inside the image.
const TABLE_ALIGN: usize = 4;

/// Why a model folder cannot be packed.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PackError {
    /// The model folder cannot be compiled.
    Compile(CompileError),
    /// A value does not fit its 32-bit header field.
    TooLarge {
        /// The name of the header field.
        field: &'static str,
    },
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Compile(error) => error.fmt(f),
            Self::TooLarge { field } => {
                write!(
                    f,
                    "the model's {field} does not fit the 32-bit image header"
                )
            }
        }
    }
}

impl std::error::Error for PackError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Compile(_) | Self::TooLarge { .. } => None,
        }
    }
}

impl From<CompileError> for PackError {
    fn from(error: CompileError) -> Self {
        Self::Compile(error)
    }
}

/// Packs the model folder at `dir` into one model image.
///
/// `dir` must hold `tokenizer.json` and `model.safetensors`, as for `model!`. The result is
/// what `Model::from_bytes` expects.
///
/// # Errors
///
/// Returns [`PackError::Compile`] when the folder is not a valid model and
/// [`PackError::TooLarge`] when a value does not fit the 32-bit header.
pub fn pack(dir: &Path) -> Result<Vec<u8>, PackError> {
    encode(&compile(dir)?)
}

/// Writes the vocabulary and table from a validated snapshot.
fn encode(model: &CompiledModel) -> Result<Vec<u8>, PackError> {
    let table = &model.model_file[model.tensor_start..model.tensor_end];

    let table_offset = (HEADER_LEN + model.vocab_blob.len()).next_multiple_of(TABLE_ALIGN);
    let mut image = Vec::with_capacity(table_offset + table.len());
    image.extend_from_slice(&MAGIC);
    for value in [
        VERSION,
        to_u32(model.vocab_size, "vocab_size")?,
        to_u32(model.dim, "dim")?,
        model.unk_id,
        to_u32(model.max_chars_per_word, "max_chars_per_word")?,
        to_u32(HEADER_LEN, "vocab_offset")?,
        to_u32(model.vocab_blob.len(), "vocab_len")?,
        to_u32(table_offset, "table_offset")?,
        to_u32(table.len(), "table_len")?,
        0,
    ] {
        image.extend_from_slice(&value.to_le_bytes());
    }
    image.extend_from_slice(&model.vocab_blob);
    image.resize(table_offset, 0);
    image.extend_from_slice(table);
    Ok(image)
}

/// Narrows `value` to a header field, naming the field when it does not fit.
fn to_u32(value: usize, field: &'static str) -> Result<u32, PackError> {
    u32::try_from(value).map_err(|_| PackError::TooLarge { field })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile;
    use crate::test_util::{valid, write_model};

    fn field(image: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(image[at..at + 4].try_into().expect("four bytes"))
    }

    #[test]
    fn pack_writes_the_header() {
        let (tokenizer, header, data) = valid();
        let dir = write_model("pack-header", tokenizer, header, &data);
        let image = pack(dir.path()).expect("the model packs");
        let model = compile(dir.path()).expect("the model compiles");

        assert_eq!(image[..8], MAGIC);
        assert_eq!(field(&image, 8), VERSION);
        assert_eq!(field(&image, 12), 2); // vocab_size
        assert_eq!(field(&image, 16), 2); // dim
        assert_eq!(field(&image, 20), 0); // unk_id
        assert_eq!(field(&image, 24), 100); // max_chars_per_word
        assert_eq!(field(&image, 28), 48); // vocab_offset
        assert_eq!(field(&image, 32) as usize, model.vocab_blob.len());
        let table_offset = field(&image, 36) as usize;
        assert_eq!(table_offset % 4, 0);
        assert!(table_offset >= 48 + model.vocab_blob.len());
        assert_eq!(field(&image, 40), 16); // table_len
        assert_eq!(field(&image, 44), 0); // reserved
        assert_eq!(image.len(), table_offset + 16);
    }

    #[test]
    fn pack_copies_the_vocabulary_and_the_table() {
        let (tokenizer, header, _) = valid();
        let data: Vec<u8> = (1..=16).collect();
        let model = compile(write_model("pack-sections", tokenizer, header, &data).path())
            .expect("the model compiles");
        // The temporary model folder has been removed. Only the validated bytes remain.
        let image = encode(&model).expect("the snapshot packs");

        let vocab_len = field(&image, 32) as usize;
        assert_eq!(image[48..48 + vocab_len], model.vocab_blob[..]);
        let table_offset = field(&image, 36) as usize;
        assert_eq!(image[table_offset..], data[..]);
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
