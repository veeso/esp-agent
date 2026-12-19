//! Splits where the topic changes, comparing each unit with the passage so far.

use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use esp_agent_model::{Embedder, Scratch};

use crate::config::ChunkError;
use crate::ranges::Budget;

/// Cuts `range` into consecutive ranges that fit the budget.
///
/// `embedder` must normalize its vectors, so that every unit weighs the same in the sum.
pub(crate) fn split(
    text: &str,
    range: Range<usize>,
    embedder: &Embedder<&[u8]>,
    budget: &Budget<&[u8]>,
    min: usize,
    threshold: f32,
) -> Result<Vec<Range<usize>>, ChunkError> {
    let mut splitter = Splitter {
        text,
        embedder,
        budget,
        min,
        threshold,
        scratch: Scratch::new(),
        sum: vec![0.0; embedder.dim()],
        active: None,
        cores: Vec::new(),
    };
    let mut start = range.start;
    while start < range.end {
        let end = unit_end(text, start, range.end);
        splitter.push(start..end)?;
        start = end;
    }
    splitter.cores.extend(splitter.active.take());
    Ok(splitter.cores)
}

/// The passage being built and the sum of the vectors of its units.
struct Splitter<'a> {
    text: &'a str,
    embedder: &'a Embedder<&'a [u8]>,
    budget: &'a Budget<&'a [u8]>,
    min: usize,
    threshold: f32,
    scratch: Scratch,
    /// The sum of the vectors of the units in `active`. The cosine similarity with the sum
    /// is that with the mean.
    sum: Vec<f32>,
    active: Option<Range<usize>>,
    cores: Vec<Range<usize>>,
}

impl Splitter<'_> {
    /// Adds a unit, cutting it at words first when it does not fit by itself.
    fn push(&mut self, unit: Range<usize>) -> Result<(), ChunkError> {
        if self.budget.fits(&self.text[unit.clone()]) {
            self.push_fitting(unit);
        } else {
            for piece in self.budget.split_words(self.text, unit)? {
                self.push_fitting(piece);
            }
        }
        Ok(())
    }

    /// Adds a unit that fits, after cutting the passage before it when the budget or the
    /// topic requires it.
    fn push_fitting(&mut self, unit: Range<usize>) {
        let vector = self
            .embedder
            .embed_scratch(&self.text[unit.clone()], &mut self.scratch);
        let known = vector.iter().any(|&x| x != 0.0);
        let cut = self.active.as_ref().is_some_and(|active| {
            !self.budget.fits(&self.text[active.start..unit.end])
                || (known
                    && self.sum.iter().any(|&x| x != 0.0)
                    && (self.min == 0 || self.budget.count(&self.text[active.clone()]) >= self.min)
                    && below_threshold(&self.sum, vector, self.threshold))
        });
        if cut {
            self.cores.extend(self.active.take());
            self.sum.fill(0.0);
        }
        match self.active.as_mut() {
            Some(active) => active.end = unit.end,
            None => self.active = Some(unit),
        }
        if known {
            for (sum, x) in self.sum.iter_mut().zip(vector) {
                *sum += x;
            }
        }
    }
}

/// Compares cosine similarity at the precision of the configured threshold.
fn below_threshold(sum: &[f32], vector: &[f32], threshold: f32) -> bool {
    let (mut dot, mut sum_sq, mut vector_sq) = (0.0, 0.0, 0.0);
    for (&x, &y) in sum.iter().zip(vector) {
        let (x, y) = (f64::from(x), f64::from(y));
        dot += x * y;
        sum_sq += x * x;
        vector_sq += y * y;
    }
    // Values below this midpoint round below the threshold. Compare signed
    // squares to preserve ordering without a double-precision square root.
    let midpoint = f64::from(threshold).midpoint(f64::from(threshold.next_down()));
    let lhs = dot * dot.abs();
    let rhs = midpoint * midpoint.abs() * sum_sq * vector_sq;
    lhs < rhs || (lhs == rhs && threshold.to_bits() & 1 != 0)
}

/// Returns where the unit at `from` ends: after a sentence terminator or a newline and the
/// whitespace that follows it, or at `limit`.
fn unit_end(text: &str, from: usize, limit: usize) -> usize {
    let mut chars = text[from..limit].char_indices().peekable();
    while let Some((offset, c)) = chars.next() {
        let terminator = matches!(c, '.' | '?' | '!')
            && chars.peek().is_none_or(|&(_, next)| next.is_whitespace());
        if c == '\n' || terminator {
            let mut end = from + offset + c.len_utf8();
            while let Some(&(next_offset, next)) = chars.peek()
                && next.is_whitespace()
            {
                end = from + next_offset + next.len_utf8();
                chars.next();
            }
            return end;
        }
    }
    limit
}

#[cfg(test)]
mod tests {
    use super::below_threshold;

    #[test]
    fn small_nonzero_embeddings_keep_their_direction() {
        let sum = [1e-8, 0.0];
        assert!(!below_threshold(&sum, &sum, 0.5));
        assert!(below_threshold(&sum, &[0.0, 1e-8], 0.5));
        assert!(below_threshold(&sum, &[-1e-8, 0.0], -0.5));
    }
}
