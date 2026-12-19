//! Static (Model2Vec-style) text embeddings: tokenize, look up rows, mean-pool.

use alloc::collections::TryReserveError;
use alloc::vec;
use alloc::vec::Vec;

use crate::encoding::Encoding;
use crate::model::Model;
use crate::scratch::Scratch;
use crate::tokenizer::{NormalizedText, WordPieceTokenizer};

/// Smallest norm used as a divisor, so that zero vectors never divide by zero.
const NORM_EPSILON: f32 = 1e-12;

/// Settings that decide how an [`Embedder`] turns text into a vector.
///
/// Change them at any time through [`Embedder::config_mut`]; the next call uses them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct EmbedderConfig {
    /// Truncation, in tokens, counting `[UNK]` tokens. Zero embeds everything to the zero
    /// vector.
    pub max_length: usize,
    /// Divides the pooled vector by its L2 norm, using a minimum divisor of `1e-12`.
    pub normalize: bool,
}

impl EmbedderConfig {
    const DEFAULT: Self = Self {
        max_length: Self::DEFAULT_MAX_LENGTH,
        normalize: true,
    };

    /// Default truncation, in tokens (same default as the `statembed` crate).
    pub const DEFAULT_MAX_LENGTH: usize = 512;
}

impl Default for EmbedderConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Embeds text by averaging the rows of a static embedding table.
///
/// The text is split into WordPiece tokens, the row of every token is looked up in the
/// [`Model`]'s table, and the rows are mean-pooled into one vector of [`dim`](Self::dim)
/// floats.
///
/// The table is read in place, so an embedder never copies it and each lookup
/// touches only the rows of the tokens in the text. An embedder is `Copy`: embedders that
/// share one [`Model`] keep their own [`EmbedderConfig`].
#[derive(Debug, Clone, Copy)]
pub struct Embedder<B: AsRef<[u8]> = &'static [u8]> {
    model: Model<B>,
    config: EmbedderConfig,
}

impl<'a> Embedder<&'a [u8]> {
    /// Creates an embedder over `model` with the default [`EmbedderConfig`].
    #[must_use]
    pub const fn new(model: Model<&'a [u8]>) -> Self {
        Self::with_config(model, EmbedderConfig::DEFAULT)
    }

    /// Creates an embedder over `model` with `config`.
    #[must_use]
    pub const fn with_config(model: Model<&'a [u8]>, config: EmbedderConfig) -> Self {
        Self { model, config }
    }

    /// Returns the model this embedder reads.
    #[must_use]
    pub const fn model(&self) -> &Model<&'a [u8]> {
        &self.model
    }

    /// Returns the current configuration.
    #[must_use]
    pub const fn config(&self) -> &EmbedderConfig {
        &self.config
    }

    /// Returns the configuration for changes that apply from the next call on.
    pub fn config_mut(&mut self) -> &mut EmbedderConfig {
        &mut self.config
    }

    /// Returns the number of floats in every embedding.
    #[must_use]
    pub const fn dim(&self) -> usize {
        self.model.dim()
    }

    /// Returns a tokenizer over the model's vocabulary that truncates at the configured
    /// [`max_length`](EmbedderConfig::max_length).
    #[must_use]
    pub fn tokenizer(&self) -> WordPieceTokenizer<&'a [u8]> {
        self.model.tokenizer(self.config.max_length)
    }

    /// Embeds `text` into a new vector of [`dim`](Self::dim) floats.
    #[must_use]
    pub fn embed(&self, text: &str) -> Vec<f32> {
        let mut out = vec![0f32; self.dim()];
        self.embed_into(text, &mut out);
        out
    }

    /// Returns the cosine similarity of the embeddings of two texts.
    ///
    /// The result is `0.0` when either text has no known words.
    #[must_use]
    pub fn similarity(&self, a: &str, b: &str) -> f32 {
        cosine_similarity(&self.embed(a), &self.embed(b))
    }

    /// Embeds `text` into `out`, which must hold exactly [`dim`](Self::dim) floats.
    ///
    /// Text with no known tokens gives a zero vector.
    ///
    /// # Panics
    ///
    /// Panics if `out.len()` is not equal to [`dim`](Self::dim).
    pub fn embed_into(&self, text: &str, out: &mut [f32]) {
        self.embed_with(text, &mut Scratch::new(), out);
    }

    /// Embeds `text` into `out` using the buffers of `scratch`.
    ///
    /// Like [`embed_into`](Self::embed_into), but a warm `scratch` makes the call
    /// allocation-free. `out` must hold exactly [`dim`](Self::dim) floats.
    ///
    /// # Panics
    ///
    /// Panics if `out.len()` is not equal to [`dim`](Self::dim).
    pub fn embed_with(&self, text: &str, scratch: &mut Scratch, out: &mut [f32]) {
        let Scratch {
            normalized, ids, ..
        } = scratch;
        self.embed_parts(text, normalized, ids, out);
    }

    /// Embeds `text` into `out` like [`embed_with`](Self::embed_with), with fallible reservations.
    ///
    /// # Errors
    ///
    /// Returns the [`TryReserveError`] of the first scratch reservation that fails.
    ///
    /// # Panics
    ///
    /// Panics if `out.len()` is not equal to [`dim`](Self::dim).
    #[doc(hidden)]
    pub fn try_embed_with(
        &self,
        text: &str,
        scratch: &mut Scratch,
        out: &mut [f32],
    ) -> Result<(), TryReserveError> {
        assert_eq!(
            out.len(),
            self.dim(),
            "output buffer must hold `dim` floats"
        );
        self.tokenizer()
            .try_encode_parts(text, &mut scratch.normalized, &mut scratch.ids)?;
        self.pool(&scratch.ids, out);
        Ok(())
    }

    /// Embeds `text` into the vector buffer of `scratch` and returns it.
    ///
    /// The returned slice holds exactly [`dim`](Self::dim) floats and stays borrowed from
    /// `scratch` until the next call. With a warm `scratch` the call is allocation-free,
    /// so a search can embed a query without a vector of its own.
    pub fn embed_scratch<'s>(&self, text: &str, scratch: &'s mut Scratch) -> &'s [f32] {
        let Scratch {
            normalized,
            ids,
            query,
        } = scratch;
        query.resize(self.dim(), 0.0);
        self.embed_parts(text, normalized, ids, query);
        query
    }

    /// Embeds `text` into `out` through the given buffers, which are cleared first.
    ///
    /// Takes the buffers of a [`Scratch`] separately, so a caller can keep another of its
    /// fields borrowed as `out`.
    pub(crate) fn embed_parts(
        &self,
        text: &str,
        normalized: &mut NormalizedText,
        ids: &mut Vec<u32>,
        out: &mut [f32],
    ) {
        assert_eq!(
            out.len(),
            self.dim(),
            "output buffer must hold `dim` floats"
        );
        self.tokenizer().encode_parts(text, normalized, ids, false);
        self.pool(ids, out);
    }

    /// Returns the `f32` scale at `index` of the model's scales.
    #[cfg(feature = "int8")]
    fn scale(&self, index: usize) -> f32 {
        f32::from_le_bytes(self.model.scales().as_chunks::<4>().0[index])
    }

    /// Writes the mean of the rows of `ids` into the zeroed `out`.
    ///
    /// `decode` turns a row index and the bytes of that row into its values, and `factor`
    /// multiplies every column sum once. Every caller gets its own copy of the loop, with
    /// its decoder inlined.
    fn mean_rows<R>(
        &self,
        ids: &[u32],
        out: &mut [f32],
        factor: f32,
        decode: impl Fn(usize, &'a [u8]) -> R,
    ) where
        R: Iterator<Item = f32>,
    {
        let table = self.model.table();
        let vocab_size = self.model.vocab_size();
        let row_bytes = self.dim() * self.model.encoding().bytes_per_weight();
        // Ids outside the table cannot happen with a vocab built against it: skip them.
        let rows = ids.iter().filter_map(|&id| {
            let id = id as usize;
            (id < vocab_size).then_some(id)
        });
        let row = |id: usize| decode(id, &table[id * row_bytes..(id + 1) * row_bytes]);
        for id in rows.clone() {
            for (acc, value) in out.iter_mut().zip(row(id)) {
                *acc += value;
            }
        }
        for (column, sum) in out.iter_mut().enumerate() {
            let scaled = *sum * factor;
            if scaled.is_finite() {
                *sum = scaled / ids.len() as f32;
            } else {
                // Retry just the overflowing column, keeping ordinary rows on the f32 fast path.
                let wide_sum: f64 = rows
                    .clone()
                    .filter_map(|id| row(id).nth(column))
                    .map(f64::from)
                    .sum();
                *sum = (wide_sum * f64::from(factor) / ids.len() as f64) as f32;
            }
        }
    }

    /// Mean-pools the rows of `ids` into `out`, then optionally L2-normalizes.
    ///
    /// Supply an output buffer of [`dim`](Self::dim) floats for the full embedding.
    /// Every id counts toward the mean, including out-of-table ids, which contribute
    /// a zero row. When [`normalize`](EmbedderConfig::normalize) is enabled, a pooled
    /// vector with L2 norm below `1e-12` has length below one after normalization.
    pub fn pool(&self, ids: &[u32], out: &mut [f32]) {
        out.fill(0.0);
        if ids.is_empty() {
            return;
        }
        match self.model.encoding() {
            Encoding::F32 => self.mean_rows(ids, out, 1.0, |_, row| {
                let values = row.as_chunks::<4>().0.iter();
                values.map(|bytes| f32::from_le_bytes(*bytes))
            }),
            #[cfg(feature = "f16")]
            Encoding::F16 => self.mean_rows(ids, out, 1.0, |_, row| {
                let values = row.as_chunks::<2>().0.iter();
                values.map(|bytes| crate::encoding::f16_to_f32(u16::from_le_bytes(*bytes)))
            }),
            // One scale covers the table, so the codes are summed and scaled once.
            #[cfg(feature = "int8")]
            Encoding::Int8PerTable => self.mean_rows(ids, out, self.scale(0), |_, row| {
                row.iter().map(|code| f32::from(code.cast_signed()))
            }),
            #[cfg(feature = "int8")]
            Encoding::Int8PerRow => self.mean_rows(ids, out, 1.0, |id, row| {
                let scale = self.scale(id);
                row.iter()
                    .map(move |code| f32::from(code.cast_signed()) * scale)
            }),
            // `from_raw` and `from_bytes` reject a table whose feature is off.
            #[cfg(not(feature = "f16"))]
            Encoding::F16 => unreachable!("an f16 model needs the `f16` feature"),
            #[cfg(not(feature = "int8"))]
            Encoding::Int8PerTable | Encoding::Int8PerRow => {
                unreachable!("an 8-bit model needs the `int8` feature")
            }
        }
        if self.config.normalize {
            // Scale first so that squaring a finite component cannot overflow.
            let scale = out.iter().map(|x| x.abs()).fold(NORM_EPSILON, f32::max);
            for x in out.iter_mut() {
                *x /= scale;
            }
            let norm =
                libm::sqrtf(out.iter().map(|v| v * v).sum::<f32>()).max(NORM_EPSILON / scale);
            for x in out.iter_mut() {
                *x /= norm;
            }
        }
    }
}

/// Returns the cosine similarity of two equal-length vectors.
///
/// The dot product is divided by the product of the L2 norms, with a minimum
/// divisor of `1e-12`. For finite inputs, the result is `0.0` when either vector
/// is all zeros.
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    let norm_a_squared: f32 = a.iter().map(|x| x * x).sum();
    let norm_b_squared: f32 = b.iter().map(|x| x * x).sum();
    if norm_a_squared.is_normal() && norm_b_squared.is_normal() {
        let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        let divisor = libm::sqrtf(norm_a_squared) * libm::sqrtf(norm_b_squared);
        return (dot / divisor.max(NORM_EPSILON)).clamp(-1.0, 1.0);
    }

    // Unknown text embeds to an all-zero vector. Distinguish it from underflow.
    if (norm_a_squared == 0.0 && norm_b_squared.is_finite() && a.iter().all(|&x| x == 0.0))
        || (norm_b_squared == 0.0 && norm_a_squared.is_finite() && b.iter().all(|&x| x == 0.0))
    {
        return 0.0;
    }

    // Squaring tiny or large components can lose the direction in single precision.
    cosine_similarity_wide(a, b)
}

#[cold]
fn cosine_similarity_wide(a: &[f32], b: &[f32]) -> f32 {
    let a = a.iter().copied().map(f64::from);
    let b = b.iter().copied().map(f64::from);
    let dot: f64 = a.clone().zip(b.clone()).map(|(x, y)| x * y).sum();
    let na = libm::sqrt(a.map(|x| x * x).sum());
    let nb = libm::sqrt(b.map(|x| x * x).sum());
    (dot / (na * nb).max(f64::from(NORM_EPSILON))).clamp(-1.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::{Embedder, EmbedderConfig, cosine_similarity};
    use crate::{Scratch, test_util};

    const ZERO: &[f32] = &[0.0, 0.0];

    /// An embedder over a 10-row, 2-dimensional table.
    ///
    /// Row 1 (`un`) is `[3, 4]`, row 4 (`hello`) is `[1, 0]`, row 6 (`world`) is
    /// `[0, 1]`, and every other row is zero.
    fn embedder(normalize: bool) -> Embedder {
        let rows: [&[f32]; 10] = [
            ZERO,
            &[3.0, 4.0],
            ZERO,
            ZERO,
            &[1.0, 0.0],
            ZERO,
            &[0.0, 1.0],
            ZERO,
            ZERO,
            ZERO,
        ];
        Embedder::with_config(
            test_util::model(&rows),
            EmbedderConfig {
                normalize,
                ..EmbedderConfig::default()
            },
        )
    }

    #[test]
    fn debug_summarizes_the_vocab_and_omits_the_table() {
        let marker = f32::from_le_bytes([149, 193, 211, 239]);
        let embedder = Embedder::new(test_util::model(&[&[marker]]));
        let debug = alloc::format!("{embedder:?}");
        assert!(debug.contains("blob_bytes"));
        assert!(!debug.contains("149, 193, 211, 239"));
        assert!(debug.contains("table_bytes: 4"));
        assert!(debug.contains("vocab_size: 1"));
        assert!(debug.contains("dim: 1"));
        assert!(debug.contains("normalize: true"));
    }

    #[test]
    fn default_config_truncates_at_512_tokens_and_normalizes() {
        let config = EmbedderConfig::default();
        assert_eq!(config.max_length, 512);
        assert!(config.normalize);
    }

    #[test]
    fn max_length_change_applies_to_the_next_call() {
        let mut embedder = embedder(false);
        embedder.config_mut().max_length = 1;
        assert_eq!(embedder.tokenizer().max_length(), 1);
        assert_eq!(embedder.tokenizer().encode("hello world"), [4]);
        assert_eq!(embedder.embed("hello world"), [1.0, 0.0]);
        embedder.config_mut().max_length = 2;
        assert_eq!(embedder.tokenizer().encode("hello world"), [4, 6]);
        assert_eq!(embedder.embed("hello world"), [0.5, 0.5]);
    }

    #[test]
    fn normalize_can_be_switched_off_and_on_at_run_time() {
        let mut embedder = embedder(true);
        embedder.config_mut().normalize = false;
        assert_eq!(embedder.embed("un"), [3.0, 4.0]);
        embedder.config_mut().normalize = true;
        assert_eq!(embedder.embed("un"), [0.6, 0.8]);
    }

    #[test]
    fn embedders_sharing_a_model_keep_their_own_config() {
        let model = *embedder(true).model();
        let raw = Embedder::with_config(
            model,
            EmbedderConfig {
                normalize: false,
                ..EmbedderConfig::default()
            },
        );
        let unit = Embedder::new(model);

        assert_eq!(raw.embed("un"), [3.0, 4.0]);
        let vector = unit.embed("un");
        assert!((vector[0] - 0.6).abs() < 1e-6);
        assert!((vector[1] - 0.8).abs() < 1e-6);
        assert!(!raw.config().normalize);
        assert!(unit.config().normalize);
    }

    #[test]
    fn zero_max_length_embeds_to_zero() {
        let mut embedder = embedder(true);
        let mut scratch = Scratch::new();
        let mut out = [0.0; 2];
        embedder.embed_with("hello", &mut scratch, &mut out);
        assert_eq!(out, [1.0, 0.0]);

        embedder.config_mut().max_length = 0;
        embedder.embed_with("hello world", &mut scratch, &mut out);
        assert_eq!(out, [0.0, 0.0]);
    }

    #[test]
    fn embed_mean_pools_rows() {
        assert_eq!(embedder(false).embed("hello world"), [0.5, 0.5]);
    }

    #[test]
    fn embed_into_clears_the_buffer_for_unknown_text() {
        let mut out = [9.0; 2];
        embedder(true).embed_into("xyz", &mut out);
        assert_eq!(out, [0.0, 0.0]);
    }

    #[test]
    fn zero_mean_vector_stays_zero_when_normalized() {
        let vector = embedder(true).embed(",");
        assert_eq!(vector, [0.0, 0.0]);
    }

    #[test]
    fn embed_into_matches_embed() {
        let embedder = embedder(true);
        let mut out = [9.0; 2];
        embedder.embed_into("hello world", &mut out);
        assert_eq!(out.as_slice(), embedder.embed("hello world"));
    }

    #[test]
    fn reused_scratch_does_not_leak_between_calls() {
        let embedder = embedder(true);
        let mut scratch = Scratch::new();
        let mut out = [9.0; 2];
        embedder.embed_with("hello world hello world un", &mut scratch, &mut out);
        embedder.embed_with("hello", &mut scratch, &mut out);
        assert_eq!(out, [1.0, 0.0]);
        assert_eq!(out.as_slice(), embedder.embed("hello"));
    }

    #[test]
    #[should_panic(expected = "output buffer must hold `dim` floats")]
    fn embed_into_rejects_wrong_buffer_length() {
        embedder(true).embed_into("hello", &mut [0.0; 3]);
    }

    #[test]
    fn pool_skips_ids_outside_the_table() {
        let mut out = [0.0; 2];
        let embedder = embedder(false);
        embedder.pool(&[4, 10], &mut out);
        assert_eq!(out, [0.5, 0.0]);
        embedder.pool(&[10, 4], &mut out);
        assert_eq!(out, [0.5, 0.0]);
    }

    /// An embedder that returns the plain mean of the rows of `model`.
    #[cfg(any(feature = "f16", feature = "int8"))]
    fn raw(model: crate::Model) -> Embedder {
        Embedder::with_config(
            model,
            EmbedderConfig {
                normalize: false,
                ..EmbedderConfig::default()
            },
        )
    }

    #[cfg(feature = "int8")]
    #[test]
    fn int8_per_row_pools_scaled_codes() {
        // Rows are [2, -4] * 0.5 and [127, -128] * 0.25: -128 is outside the symmetric range.
        let weights = [2, (-4i8) as u8, 127, (-128i8) as u8];
        let model = test_util::model_with(crate::Encoding::Int8PerRow, &[0.5, 0.25], &weights, 2);
        let mut out = [0.0; 2];
        raw(model).pool(&[0, 1], &mut out);
        assert_eq!(out, [(1.0 + 31.75) / 2.0, (-2.0 - 32.0) / 2.0]);
    }

    #[cfg(feature = "int8")]
    #[test]
    fn int8_zero_rows_pool_to_zero() {
        let model =
            test_util::model_with(crate::Encoding::Int8PerRow, &[0.0, 1.0], &[0, 0, 3, 3], 2);
        let mut out = [9.0; 2];
        Embedder::new(model).pool(&[0, 0], &mut out);
        assert_eq!(out, [0.0, 0.0]);
    }

    #[cfg(feature = "int8")]
    #[test]
    fn int8_per_table_applies_the_scale_once() {
        let weights = [8, 16, 24, (-8i8) as u8];
        let model = test_util::model_with(crate::Encoding::Int8PerTable, &[0.125], &weights, 2);
        let mut out = [0.0; 2];
        // Id 5 is outside the table and counts as a zero row.
        raw(model).pool(&[0, 1, 5], &mut out);
        assert_eq!(out, [32.0 * 0.125 / 3.0, 8.0 * 0.125 / 3.0]);
    }

    #[cfg(feature = "f16")]
    #[test]
    fn f16_pools_decoded_halves() {
        let halves = [1.0f32, -2.0, 0.5, 4.0]
            .map(|value| half::f16::from_f32(value).to_bits().to_le_bytes())
            .concat();
        let model = test_util::model_with(crate::Encoding::F16, &[], &halves, 2);
        let mut out = [0.0; 2];
        raw(model).pool(&[0, 1], &mut out);
        assert_eq!(out, [0.75, 1.0]);
    }

    #[test]
    fn repeated_large_rows_have_a_finite_mean() {
        let mut embedder = Embedder::new(test_util::model(&[&[0.0], &[3e38]]));
        embedder.config_mut().normalize = false;
        assert_eq!(embedder.embed("un un"), [3e38]);
        embedder.config_mut().normalize = true;
        assert_eq!(embedder.embed("un un"), [1.0]);
    }

    #[test]
    fn normalized_pool_handles_large_rows() {
        let embedder = Embedder::new(test_util::model(&[&[1e20, 0.0, 0.0]]));
        let mut out = [0.0; 3];
        embedder.pool(&[0], &mut out);
        assert_eq!(out, [1.0, 0.0, 0.0]);
    }

    #[test]
    fn normalized_pool_uses_a_minimum_divisor_for_tiny_rows() {
        let embedder = Embedder::new(test_util::model(&[&[1e-13]]));
        let mut out = [0.0];
        embedder.pool(&[0], &mut out);
        assert!((out[0] - 0.1).abs() < 1e-6);
    }

    #[test]
    fn cosine_similarity_uses_a_minimum_divisor_for_tiny_norm_products() {
        let similarity = cosine_similarity(&[1e-7], &[1e-7]);
        assert!((similarity - 0.01).abs() < 1e-6);
    }

    #[test]
    fn cosine_similarity_handles_underflowing_squared_norms() {
        let similarity = cosine_similarity(&[1e-25], &[1e15]);
        assert!((similarity - 1.0).abs() < 1e-6);
    }

    #[test]
    fn cosine_similarity_of_parallel_orthogonal_and_opposite_vectors() {
        assert_eq!(cosine_similarity(&[1.0, 0.0], &[2.0, 0.0]), 1.0);
        assert_eq!(cosine_similarity(&[1.0, 0.0], &[0.0, 3.0]), 0.0);
        assert_eq!(cosine_similarity(&[1.0, 0.0], &[-1.0, 0.0]), -1.0);
    }

    #[test]
    fn cosine_similarity_with_a_zero_vector_is_zero() {
        assert_eq!(cosine_similarity(&[0.0, 0.0], &[1.0, 0.0]), 0.0);
    }
}
