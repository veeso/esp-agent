//! Correction of typing mistakes, by the words that a conversation can hold.
//!
//! A model reads meaning and not letters, so a word such as "lamb" is an animal to it. This
//! module looks for the fewest wrong letters that turn a line into one that the conversation
//! understands.

use alloc::string::String;
use alloc::vec::Vec;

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

    /// Returns `line` with the fewest corrected letters that `accepts` takes.
    ///
    /// The share of correct letters must reach `min_similarity`. Known words and words with
    /// a digit stay as written. Two accepted lines with as many mistakes are a tie, and
    /// then nothing is corrected.
    pub(crate) fn correct(
        &self,
        line: &str,
        min_similarity: f32,
        mut accepts: impl FnMut(&str) -> bool,
    ) -> Option<String> {
        let options: Vec<_> = line.split_whitespace().map(|w| self.options(w)).collect();
        let letters = line.chars().filter(|ch| ch.is_alphabetic()).count();
        let mut search = Search {
            options: &options,
            accepts: &mut accepts,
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
        mut names: impl FnMut(&str) -> bool,
    ) -> Option<String> {
        let words: Vec<_> = line.split_whitespace().collect();
        (2..=words.len().min(MAX_NAME_WORDS)).rev().find_map(|len| {
            (0..=words.len() - len).find_map(|start| {
                let (before, rest) = words.split_at(start);
                let (part, after) = rest.split_at(len);
                let name = self.correct(&part.join(" "), min_similarity, &mut names)?;
                Some([before, &[name.as_str()], after].concat().join(" "))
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

/// A search through the corrections of a line that hold an exact number of mistakes.
struct Search<'s, F> {
    options: &'s [Vec<(usize, &'s str)>],
    accepts: &'s mut F,
    steps: usize,
    found: Option<String>,
}

impl<F: FnMut(&str) -> bool> Search<'_, F> {
    /// Extends `line` with the word at `index`. Returns `false` to give up, on a tie or when
    /// the steps run out.
    fn walk(&mut self, index: usize, edits: usize, line: &mut String) -> bool {
        let Some(options) = self.options.get(index) else {
            if edits == 0 && (self.accepts)(line) {
                if self.found.is_some() {
                    return false;
                }
                self.found = Some(line.clone());
            }
            return true;
        };
        let len = line.len();
        for &(cost, word) in options.iter().filter(|(cost, _)| *cost <= edits) {
            self.steps = self.steps.saturating_sub(1);
            if self.steps == 0 {
                return false;
            }
            if index > 0 {
                line.push(' ');
            }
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
        let accepts = |line: &str| line == "turn on Luna" || line == "turn off Luna";
        let correct = |line| words.correct(line, 0.2, accepts);
        assert_eq!(correct("tuna no Luna").as_deref(), Some("turn on Luna"));
        assert_eq!(correct("turn of Luna"), None);
        // A known word stays, even where it makes no sense.
        assert_eq!(correct("turn to Luna"), None);
    }
}
