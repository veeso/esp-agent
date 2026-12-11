//! Turns the `f32` table of a compiled model into the form an image stores.

use std::borrow::Cow;
use std::str::FromStr;

use half::f16;

use crate::compile::CompiledModel;
use crate::image::PackError;

/// Largest magnitude of an 8-bit code: the codes are symmetric, so -128 is never written.
const MAX_CODE: f32 = 127.0;

/// Largest scale that decodes any signed byte to a finite weight.
///
/// The loader accepts the full `i8` range, including -128, which this packer does not write.
const MAX_SCALE: f32 = f32::MAX / 128.0;

/// How a table stores its weights.
///
/// Selects the weight representation used by [`crate::pack_with`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// Little-endian `f32` weights.
    F32,
    /// Little-endian IEEE binary16 weights.
    F16,
    /// Signed 8-bit codes with one `f32` scale for the whole table.
    Int8PerTable,
    /// Signed 8-bit codes with one `f32` scale per row.
    Int8PerRow,
}

impl Encoding {
    /// Returns the data type and scale layout codes of the image header.
    pub(crate) const fn codes(self) -> (u32, u32) {
        match self {
            Self::F32 => (0, 0),
            Self::F16 => (1, 0),
            Self::Int8PerTable => (2, 1),
            Self::Int8PerRow => (2, 2),
        }
    }
}

impl FromStr for Encoding {
    type Err = PackError;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "f32" => Ok(Self::F32),
            "f16" => Ok(Self::F16),
            "int8-table" => Ok(Self::Int8PerTable),
            "int8-row" => Ok(Self::Int8PerRow),
            _ => Err(PackError::UnknownEncoding {
                found: name.to_owned(),
            }),
        }
    }
}

/// A table in its stored form.
#[doc(hidden)]
#[derive(Debug)]
pub struct EncodedTable<'a> {
    /// How `weights` stores the table.
    pub encoding: Encoding,
    /// Little-endian `f32` scales: none, one, or one per row.
    pub scales: Vec<u8>,
    /// The weights, row-major.
    pub weights: Cow<'a, [u8]>,
}

/// Stores the table of `model` as `encoding`.
///
/// An 8-bit scale is the largest magnitude it covers divided by 127, in `f32`, and a code
/// is the weight divided by the scale, rounded to the nearest even integer and clamped to
/// -127..=127. A scale of zero gives codes of zero. `f16` weights are rounded to the
/// nearest even value.
///
/// # Errors
///
/// Returns an error if an `f16` weight rounds to infinity or an 8-bit scale is too large
/// to decode the full range of signed bytes as finite weights.
#[doc(hidden)]
pub fn encode_table(
    model: &CompiledModel,
    encoding: Encoding,
) -> Result<EncodedTable<'_>, PackError> {
    let table = &model.model_file[model.tensor_start..model.tensor_end];
    let (scales, weights) = match encoding {
        Encoding::F32 => (Vec::new(), Cow::Borrowed(table)),
        Encoding::F16 => {
            let mut weights = Vec::with_capacity(table.len() / 2);
            for (index, value) in values(table).enumerate() {
                let half = f16::from_f32(value);
                if !half.is_finite() {
                    return Err(PackError::F16WeightOutOfRange {
                        row: index / model.dim,
                        column: index % model.dim,
                    });
                }
                weights.extend_from_slice(&half.to_bits().to_le_bytes());
            }
            (Vec::new(), Cow::Owned(weights))
        }
        Encoding::Int8PerTable => {
            let scale = scale_of(table).ok_or(PackError::Int8ScaleOutOfRange { row: None })?;
            (
                scale.to_le_bytes().to_vec(),
                Cow::Owned(codes(table, scale).collect()),
            )
        }
        Encoding::Int8PerRow => {
            let mut scales = Vec::with_capacity(model.vocab_size * size_of::<f32>());
            let mut weights = Vec::with_capacity(table.len() / size_of::<f32>());
            for (index, row) in table.chunks_exact(model.dim * size_of::<f32>()).enumerate() {
                let scale =
                    scale_of(row).ok_or(PackError::Int8ScaleOutOfRange { row: Some(index) })?;
                scales.extend_from_slice(&scale.to_le_bytes());
                weights.extend(codes(row, scale));
            }
            (scales, Cow::Owned(weights))
        }
    };
    Ok(EncodedTable {
        encoding,
        scales,
        weights,
    })
}

/// Reads the source weights from their little-endian `f32` bytes.
fn values(bytes: &[u8]) -> impl Iterator<Item = f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
}

/// Returns the scale that maps the largest magnitude to the largest code, if it fits.
fn scale_of(bytes: &[u8]) -> Option<f32> {
    let scale = values(bytes).map(f32::abs).fold(0.0, f32::max) / MAX_CODE;
    (scale <= MAX_SCALE).then_some(scale)
}

/// Quantizes the source weights with `scale`, one byte per value.
fn codes(bytes: &[u8], scale: f32) -> impl Iterator<Item = u8> {
    values(bytes).map(move |value| {
        if scale == 0.0 {
            return 0;
        }
        let code = (value / scale).round_ties_even();
        (code.clamp(-MAX_CODE, MAX_CODE) as i8).cast_unsigned()
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Encoding, encode_table};
    use crate::{CompiledModel, PackError};

    /// Builds a compiled model containing `rows`.
    fn model_with_rows(rows: &[&[f32]]) -> CompiledModel {
        let model_file: Vec<u8> = rows
            .iter()
            .flat_map(|row| row.iter())
            .flat_map(|value| value.to_le_bytes())
            .collect();
        CompiledModel {
            tensor_end: model_file.len(),
            model_file,
            model_path: PathBuf::new(),
            tokenizer_path: PathBuf::new(),
            vocab_blob: Vec::new(),
            vocab_size: rows.len(),
            dim: rows[0].len(),
            tensor_start: 0,
            unk_id: 0,
            max_chars_per_word: 100,
        }
    }

    fn f32s(bytes: &[u8]) -> Vec<f32> {
        let values = bytes.as_chunks::<4>().0.iter();
        values.map(|value| f32::from_le_bytes(*value)).collect()
    }

    fn i8s(bytes: &[u8]) -> Vec<i8> {
        bytes.iter().map(|byte| byte.cast_signed()).collect()
    }

    fn u16s(bytes: &[u8]) -> Vec<u16> {
        let values = bytes.as_chunks::<2>().0.iter();
        values.map(|value| u16::from_le_bytes(*value)).collect()
    }

    #[test]
    fn f32_borrows_the_validated_weights() {
        let model = model_with_rows(&[&[1.0, 2.0]]);
        let table = encode_table(&model, Encoding::F32).unwrap();
        assert!(core::ptr::eq(
            &table.weights[..],
            &model.model_file[model.tensor_start..model.tensor_end]
        ));
    }

    #[test]
    fn int8_rows_use_symmetric_codes_and_ties_to_even() {
        // The scale of row 0 is exactly 1, so 0.5, 1.5, and -2.5 are ties. Row 1 is zeros.
        let model = model_with_rows(&[&[-127.0, 0.5, 1.5, -2.5], &[0.0, 0.0, 0.0, 0.0]]);
        let table = encode_table(&model, Encoding::Int8PerRow).unwrap();
        assert_eq!(f32s(&table.scales), [1.0, 0.0]);
        assert_eq!(i8s(&table.weights), [-127, 0, 2, -2, 0, 0, 0, 0]);
    }

    #[test]
    fn int8_table_uses_the_largest_weight() {
        let model = model_with_rows(&[&[1.0, -2.0], &[0.5, 4.0]]);
        let table = encode_table(&model, Encoding::Int8PerTable).unwrap();
        assert_eq!(f32s(&table.scales), [4.0f32 / 127.0]);
        assert_eq!(i8s(&table.weights), [32, -64, 16, 127]);
    }

    #[test]
    fn f16_rounds_to_nearest_even() {
        let model = model_with_rows(&[&[1.0 + f32::EPSILON, 65_520.0_f32.next_down()]]);
        let table = encode_table(&model, Encoding::F16).unwrap();
        assert_eq!(u16s(&table.weights), [0x3c00, 0x7bff]);
        assert!(table.scales.is_empty());
    }

    #[test]
    fn encoding_names_parse() {
        assert_eq!("f32".parse(), Ok(Encoding::F32));
        assert_eq!("f16".parse(), Ok(Encoding::F16));
        assert_eq!("int8-table".parse(), Ok(Encoding::Int8PerTable));
        assert_eq!("int8-row".parse(), Ok(Encoding::Int8PerRow));
        assert_eq!(
            "int4".parse::<Encoding>(),
            Err(PackError::UnknownEncoding {
                found: "int4".into()
            })
        );
    }
}
