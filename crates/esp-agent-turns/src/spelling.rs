//! Correction of typing mistakes, by the words that a conversation can hold.
//!
//! A model reads meaning and not letters, so a word such as "lamb" is an animal to it. This
//! module looks for the fewest wrong letters that turn a line into one that the conversation
//! understands.

use alloc::string::String;
use alloc::vec::Vec;

use crate::semantic::MAX_WORDS;

/// The most letters of a word that is corrected.
const MAX_LETTERS: usize = 24;
/// The most mistakes that a line can hold.
const MAX_EDITS: usize = 6;
/// The most corrections tried for one line, which bounds the time of a turn.
const MAX_STEPS: usize = 2048;
/// The most words of a device name that is corrected inside a longer line.
const MAX_NAME_WORDS: usize = 6;
/// A line needs this many letters for each mistake.
const LETTERS_PER_EDIT: usize = 3;

/// Maps a bound selector back to the original words. Spelling substitutes words one for one.
pub(crate) fn original_selector<'a>(
    original: &'a str,
    corrected: &str,
    name: &str,
) -> Option<&'a str> {
    let start = offset(corrected, name)?;
    let end = start + name.len();
    let mut original_start = None;
    for (written, fixed) in original
        .split_whitespace()
        .zip(corrected.split_whitespace())
    {
        let fixed_start = offset(corrected, fixed)?;
        let fixed_end = fixed_start + fixed.len();
        let written_start = offset(original, written)?;
        if (fixed_start..fixed_end).contains(&start) {
            // Keep an attached literal at the selector edge when it was not corrected.
            let prefix = &corrected[fixed_start..start];
            original_start = Some(
                written_start
                    + if written.starts_with(prefix) {
                        prefix.len()
                    } else {
                        0
                    },
            );
        }
        if fixed_start < end && end <= fixed_end {
            let suffix = &corrected[end..fixed_end];
            let original_end = written_start + written.len()
                - if written.ends_with(suffix) {
                    suffix.len()
                } else {
                    0
                };
            return original.get(original_start?..original_end);
        }
    }
    None
}

/// Tests the original selector and the spans that enclose it, not aliases inside it.
/// A handwritten parser may return a selector that does not borrow from its input; without
/// an aligned span, keep the conservative check across the original line.
pub(crate) fn has_selector(
    line: &str,
    aligned: Option<&str>,
    mut recognizes: impl FnMut(&str) -> bool,
) -> bool {
    let range = aligned.and_then(|name| Some((offset(line, name)?, name.len())));
    if aligned.is_some_and(&mut recognizes) {
        return true;
    }
    line.split_whitespace()
        .map(|first| first.as_ptr() as usize - line.as_ptr() as usize)
        .take_while(|start| range.is_none_or(|(aligned_start, _)| *start <= aligned_start))
        .any(|start| {
            line[start..]
                .split_whitespace()
                .take(MAX_WORDS)
                .any(|last| {
                    let end = last.as_ptr() as usize - line.as_ptr() as usize + last.len();
                    range.is_none_or(|(aligned_start, len)| end >= aligned_start + len)
                        && recognizes(&line[start..end])
                })
        })
}

/// Returns the byte offset of a borrowed slice within a line.
pub(crate) fn offset(line: &str, slice: &str) -> Option<usize> {
    let start = (slice.as_ptr() as usize).checked_sub(line.as_ptr() as usize)?;
    (start <= line.len() && slice.len() <= line.len() - start).then_some(start)
}

/// The words that the current vocabulary and devices use.
#[derive(Debug, Default)]
pub(crate) struct Words(Vec<String>);

impl Words {
    /// Adds a word once, unless it holds anything but letters.
    pub(crate) fn add(&mut self, word: &str) {
        if !word.is_empty()
            && word.chars().all(char::is_alphabetic)
            && !self.0.iter().any(|known| known.eq_ignore_ascii_case(word))
        {
            self.0.push(word.to_ascii_lowercase());
        }
    }

    /// Returns the accepted line with the fewest corrected letters.
    ///
    /// The share of correct letters must reach `min_similarity`. Known words, words with
    /// a digit, and separators stay as written in each candidate passed to `accept`. Two
    /// accepted candidates with as many mistakes are a tie, and then nothing is corrected.
    pub(crate) fn correct(
        &self,
        line: &str,
        min_similarity: f32,
        mut accept: impl FnMut(&str) -> Option<String>,
    ) -> Option<String> {
        let mut options = Vec::new();
        let mut end = 0;
        for word in line.split_whitespace() {
            let start = offset(line, word)?;
            options.push((&line[end..start], self.options(word)));
            end = start + word.len();
        }
        let letters = line.chars().filter(|ch| ch.is_alphabetic()).count();
        let mut search = Search {
            options: &options,
            trailing: &line[end..],
            accept: &mut accept,
            steps: MAX_STEPS,
            found: None,
        };
        for edits in 1..=MAX_EDITS.min(letters / LETTERS_PER_EDIT) {
            if 1.0 - edits as f32 / (letters as f32) < min_similarity {
                return None;
            }
            if !search.walk(0, edits, &mut String::new()) {
                return None;
            }
            if search.found.is_some() {
                return search.found;
            }
        }
        None
    }

    /// Returns `line` with one misspelled name of several words corrected, the longest that
    /// `names` takes. A single word could be a value that the user means as written.
    pub(crate) fn correct_part(
        &self,
        line: &str,
        min_similarity: f32,
        mut names: impl FnMut(&str, &str) -> bool,
    ) -> Option<String> {
        let words: Vec<_> = line.split_whitespace().collect();
        (2..=words.len().min(MAX_NAME_WORDS)).rev().find_map(|len| {
            (0..=words.len() - len).find_map(|start| {
                let first = offset(line, words[start])?;
                let last = words[start + len - 1];
                let end = offset(line, last)? + last.len();
                let original = &line[first..end];
                let name = self.correct(original, min_similarity, |name| {
                    names(original, name).then(|| String::from(name))
                })?;
                let before = &line[..first];
                let after = &line[end..];
                Some(alloc::format!("{before}{name}{after}"))
            })
        })
    }

    /// Lists the word as written, then the known words that it can be a misspelling of.
    fn options<'w>(&'w self, word: &'w str) -> Vec<(usize, &'w str)> {
        let mut options = alloc::vec![(0, word)];
        let is_known = self.0.iter().any(|known| known.eq_ignore_ascii_case(word));
        if !is_known && !word.chars().any(char::is_numeric) {
            options.extend(
                self.0
                    .iter()
                    .filter_map(|known| Some((mistakes(word, known)?, known.as_str()))),
            );
        }
        options
    }
}

/// The separator before a word and its possible replacements with their edit costs.
type WordOptions<'s> = (&'s str, Vec<(usize, &'s str)>);

/// A search through the corrections of a line that hold an exact number of mistakes.
struct Search<'s, F> {
    options: &'s [WordOptions<'s>],
    trailing: &'s str,
    accept: &'s mut F,
    steps: usize,
    found: Option<String>,
}

impl<F: FnMut(&str) -> Option<String>> Search<'_, F> {
    /// Extends `line` with the word at `index`. Returns `false` to give up, on a tie or when
    /// the steps run out.
    fn walk(&mut self, index: usize, edits: usize, line: &mut String) -> bool {
        let len = line.len();
        let Some((separator, options)) = self.options.get(index) else {
            if edits == 0 {
                line.push_str(self.trailing);
                if let Some(accepted) = (self.accept)(line) {
                    if self.found.is_some() {
                        return false;
                    }
                    self.found = Some(accepted);
                }
                line.truncate(len);
            }
            return true;
        };
        for &(cost, word) in options.iter().filter(|(cost, _)| *cost <= edits) {
            self.steps = self.steps.saturating_sub(1);
            if self.steps == 0 {
                return false;
            }
            line.push_str(separator);
            line.push_str(word);
            let goes_on = self.walk(index + 1, edits - cost, line);
            line.truncate(len);
            if !goes_on {
                return false;
            }
        }
        true
    }
}

/// Counts the mistakes in `written` if it can be a misspelling of `known`.
///
/// Up to half the letters can be wrong and the lengths differ by one at most. A word with
/// two mistakes must keep its first letter.
fn mistakes(written: &str, known: &str) -> Option<usize> {
    let (a, a_len) = letters(written)?;
    let (b, b_len) = letters(known)?;
    let count = edits(&a[..a_len], &b[..b_len]);
    (count <= 2
        && count * 2 <= a_len.max(b_len)
        && a_len.abs_diff(b_len) <= 1
        && (count < 2 || a[0] == b[0]))
        .then_some(count)
}

/// Returns the characters of `word` in ASCII lowercase, or `None` if it is too long.
fn letters(word: &str) -> Option<([char; MAX_LETTERS], usize)> {
    let mut letters = ['\0'; MAX_LETTERS];
    let mut len = 0;
    for ch in word.chars() {
        *letters.get_mut(len)? = ch.to_ascii_lowercase();
        len += 1;
    }
    Some((letters, len))
}

/// Counts the inserted, missing, wrong, and swapped letters between two words.
fn edits(a: &[char], b: &[char]) -> usize {
    // The rows of the distance table for the previous two letters of `a`.
    let mut before = [0; MAX_LETTERS + 1];
    let mut above: [usize; MAX_LETTERS + 1] = core::array::from_fn(|column| column);
    for i in 1..=a.len() {
        let mut row = [i; MAX_LETTERS + 1];
        for j in 1..=b.len() {
            let wrong = usize::from(a[i - 1] != b[j - 1]);
            row[j] = (above[j] + 1).min(row[j - 1] + 1).min(above[j - 1] + wrong);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(before[j - 2] + 1);
            }
        }
        before = above;
        above = row;
    }
    above[b.len()]
}

#[cfg(test)]
mod tests {
    use super::{Words, mistakes};

    #[test]
    fn mistakes_count_each_kind_once() {
        for (written, count) in [
            ("LAMP", 0),
            ("lamb", 1),
            ("lmap", 1),
            ("lam", 1),
            ("lam;", 1),
        ] {
            assert_eq!(mistakes(written, "lamp"), Some(count), "{written}");
        }
        for (written, known) in [("down", "on"), ("up", "on"), ("door", "floor")] {
            assert_eq!(mistakes(written, known), None, "{written}");
        }
    }

    #[test]
    fn the_fewest_mistakes_win_and_a_tie_corrects_nothing() {
        let mut words = Words::default();
        for word in ["turn", "on", "off", "to"] {
            words.add(word);
        }
        let correct = |line| {
            words.correct(line, 0.2, |candidate| {
                matches!(candidate, "turn on Luna" | "turn off Luna").then(|| candidate.into())
            })
        };
        assert_eq!(correct("tuna no Luna").as_deref(), Some("turn on Luna"));
        assert_eq!(correct("turn of Luna"), None);
        // A known word stays, even where it makes no sense.
        assert_eq!(correct("turn to Luna"), None);
    }

    #[test]
    fn correcting_part_of_a_line_keeps_its_separators() {
        let mut words = Words::default();
        words.add("world");
        let line = "\tplease  use\twrld\u{2003}fox  now\n";
        let corrected = words.correct_part(line, 0.2, |_, name| name == "world\u{2003}fox");
        assert_eq!(
            corrected.as_deref(),
            Some("\tplease  use\tworld\u{2003}fox  now\n")
        );
    }
}
