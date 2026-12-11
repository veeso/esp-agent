//! How a model's table stores its weights.

use core::fmt;

/// How a model's table stores its weights.
///
/// Every variant exists in every build, so firmware can read the encoding of an image
/// even when it cannot pool it. [`is_enabled`](Self::is_enabled) tells whether this build
/// can.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Encoding {
    /// Little-endian `f32` weights.
    F32,
    /// Little-endian IEEE binary16 weights. Pooling needs the `f16` feature.
    F16,
    /// Signed 8-bit codes with one `f32` scale for the whole table. Pooling needs the
    /// `int8` feature.
    Int8PerTable,
    /// Signed 8-bit codes with one `f32` scale per row. Pooling needs the `int8`
    /// feature.
    Int8PerRow,
}

impl Encoding {
    /// Returns the bytes each stored weight takes.
    #[must_use]
    pub const fn bytes_per_weight(self) -> usize {
        match self {
            Self::F32 => 4,
            Self::F16 => 2,
            Self::Int8PerTable | Self::Int8PerRow => 1,
        }
    }

    /// Returns whether this build was compiled with the feature that pools this encoding.
    #[must_use]
    pub const fn is_enabled(self) -> bool {
        match self {
            Self::F32 => true,
            Self::F16 => cfg!(feature = "f16"),
            Self::Int8PerTable | Self::Int8PerRow => cfg!(feature = "int8"),
        }
    }

    /// Returns the encoding the `dtype` and `scale_mode` codes of an image header name,
    /// or `None` when a code is unknown or the two do not go together.
    pub(crate) const fn from_codes(dtype: u32, scale_mode: u32) -> Option<Self> {
        match (dtype, scale_mode) {
            (0, 0) => Some(Self::F32),
            (1, 0) => Some(Self::F16),
            (2, 1) => Some(Self::Int8PerTable),
            (2, 2) => Some(Self::Int8PerRow),
            _ => None,
        }
    }
}

impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::F32 => "f32",
            Self::F16 => "f16",
            Self::Int8PerTable => "int8-table",
            Self::Int8PerRow => "int8-row",
        })
    }
}

/// Widens the bits of an IEEE binary16 value to `f32`, which holds every one exactly.
#[cfg(feature = "f16")]
pub(crate) const fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits & 0x8000) as u32) << 16;
    let exponent = ((bits >> 10) & 0x1f) as u32;
    let mantissa = (bits & 0x3ff) as u32;
    let magnitude = match exponent {
        0 if mantissa == 0 => 0,
        // Subnormal: shift the leading one up into the implicit bit of the wider format.
        0 => {
            let shift = mantissa.leading_zeros() - 21;
            ((113 - shift) << 23) | (((mantissa << shift) & 0x3ff) << 13)
        }
        // Infinity and NaN keep the largest exponent.
        0x1f => 0x7f80_0000 | (mantissa << 13),
        _ => ((exponent + 112) << 23) | (mantissa << 13),
    };
    f32::from_bits(sign | magnitude)
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString as _;
    use alloc::vec::Vec;

    use super::Encoding;

    #[test]
    fn from_codes_accepts_only_the_four_layouts() {
        assert_eq!(Encoding::from_codes(0, 0), Some(Encoding::F32));
        assert_eq!(Encoding::from_codes(1, 0), Some(Encoding::F16));
        assert_eq!(Encoding::from_codes(2, 1), Some(Encoding::Int8PerTable));
        assert_eq!(Encoding::from_codes(2, 2), Some(Encoding::Int8PerRow));
        for (dtype, scale) in [(0, 1), (0, 2), (1, 1), (1, 2), (2, 0), (3, 0), (0, 3)] {
            assert_eq!(Encoding::from_codes(dtype, scale), None, "{dtype}/{scale}");
        }
    }

    #[test]
    fn encodings_report_width_and_name() {
        let all = [
            Encoding::F32,
            Encoding::F16,
            Encoding::Int8PerTable,
            Encoding::Int8PerRow,
        ];
        let widths: Vec<_> = all.iter().map(|e| e.bytes_per_weight()).collect();
        assert_eq!(widths, [4, 2, 1, 1]);
        let names: Vec<_> = all.iter().map(|e| e.to_string()).collect();
        assert_eq!(names, ["f32", "f16", "int8-table", "int8-row"]);
    }

    #[test]
    fn feature_flags_decide_enabled_encodings() {
        assert!(Encoding::F32.is_enabled());
        assert_eq!(Encoding::F16.is_enabled(), cfg!(feature = "f16"));
        assert_eq!(Encoding::Int8PerRow.is_enabled(), cfg!(feature = "int8"));
        assert_eq!(Encoding::Int8PerTable.is_enabled(), cfg!(feature = "int8"));
    }

    #[cfg(feature = "f16")]
    #[test]
    fn f16_decoding_matches_half_on_every_value() {
        for bits in 0..=u16::MAX {
            let ours = super::f16_to_f32(bits);
            let theirs = half::f16::from_bits(bits).to_f32();
            assert!(
                ours.to_bits() == theirs.to_bits() || (ours.is_nan() && theirs.is_nan()),
                "{bits:#06x}"
            );
        }
    }
}
