//! Splits at separators in priority order, without embedding anything.

use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use crate::config::ChunkError;
use crate::ranges::Budget;

/// Cuts `range` into consecutive ranges that fit the budget.
pub(crate) fn split(
    text: &str,
    range: Range<usize>,
    separators: &[&str],
    budget: &Budget<&[u8]>,
    min: usize,
) -> Result<Vec<Range<usize>>, ChunkError> {
    if budget.fits(&text[range.clone()]) {
        return Ok(vec![range]);
    }
    for (level, separator) in separators.iter().enumerate() {
        let mut parts = text[range.clone()].split_inclusive(*separator);
        let Some(first) = parts.next() else { continue };
        if first.len() < range.len() {
            let mut merged = Vec::new();
            let mut start = range.start;
            for part in core::iter::once(first).chain(parts) {
                let end = start + part.len();
                let pieces = split(text, start..end, &separators[level + 1..], budget, min)?;
                merge(text, budget, min, &mut merged, pieces);
                start = end;
            }
            return Ok(merged);
        }
    }
    budget.split_words(text, range)
}

/// Appends `pieces` to `merged`, joining the first one to the last range already there while
/// that range is under the minimum and the joined range still fits.
fn merge(
    text: &str,
    budget: &Budget<&[u8]>,
    min: usize,
    merged: &mut Vec<Range<usize>>,
    pieces: Vec<Range<usize>>,
) {
    let mut pieces = pieces.into_iter();
    if let Some(first) = pieces.next() {
        match merged.last_mut() {
            Some(last)
                if budget.count(&text[last.clone()]) < min.max(1)
                    && budget.fits(&text[last.start..first.end]) =>
            {
                last.end = first.end;
            }
            _ => merged.push(first),
        }
    }
    merged.extend(pieces);
}
