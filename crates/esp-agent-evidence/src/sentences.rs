//! Sentence segmentation with byte ranges.

use core::ops::Range;

/// Splits `text` into sentences and returns their byte ranges.
///
/// A sentence ends after `.`, `?`, or `!` that is followed by whitespace or the end of the
/// text. A newline without a terminator may be a line wrap, so it stays inside the sentence.
/// The whitespace after the terminator stays in the sentence. The
/// ranges are on character boundaries, in order, and cover `text` exactly, so a decimal
/// number such as `2.5`, a version such as `v1.2`, a numbered reference such as `Fig. 3`,
/// or a line-leading list marker such as `1. ` never ends one at its period.
pub(crate) fn sentences(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    sentences_from(text, 0)
}

/// Resumes at a sentence boundary without losing the original line start.
pub(crate) fn sentences_from(
    text: &str,
    mut start: usize,
) -> impl Iterator<Item = Range<usize>> + '_ {
    core::iter::from_fn(move || {
        if start == text.len() {
            return None;
        }
        let end = sentence_end(text, start);
        let range = start..end;
        start = end;
        Some(range)
    })
}

/// Returns where the sentence starting at `from` ends.
fn sentence_end(text: &str, from: usize) -> usize {
    let mut chars = text[from..].char_indices().peekable();
    while let Some((offset, c)) = chars.next() {
        let terminator = matches!(c, '.' | '?' | '!')
            && chars.peek().is_none_or(|&(_, next)| next.is_whitespace());
        if terminator {
            let mut end = from + offset + c.len_utf8();
            if c == '.'
                && (is_numbered_reference(&text[from..end - 1], &text[end..])
                    || is_list_marker(text, from, end))
            {
                continue;
            }
            while let Some(&(next_offset, next)) = chars.peek()
                && next.is_whitespace()
            {
                end = from + next_offset + next.len_utf8();
                chars.next();
            }
            return end;
        }
    }
    text.len()
}

/// Returns the sentence after its line-leading list marker, if present.
pub(crate) fn without_list_marker<'a>(text: &'a str, range: &Range<usize>) -> &'a str {
    let sentence = &text[range.clone()];
    let tail = sentence
        .trim_start()
        .trim_start_matches(|c: char| c.is_ascii_digit());
    if let Some(after) = tail.strip_prefix('.')
        && is_list_marker(text, range.start, range.end - after.len())
    {
        return after;
    }
    sentence
}

/// Recognizes decimal digits at the start of a line, followed by a period and item text.
fn is_list_marker(text: &str, from: usize, end: usize) -> bool {
    let digits = text[from..end - 1].trim_start();
    let after = &text[end..];
    !digits.is_empty()
        && digits.bytes().all(|digit| digit.is_ascii_digit())
        && after.starts_with(is_horizontal_space)
        && after
            .trim_start_matches(is_horizontal_space)
            .starts_with(|c: char| !c.is_whitespace())
        && (from == 0
            || text[..from]
                .trim_end_matches(is_horizontal_space)
                .ends_with(is_vertical_space))
}

/// Matches whitespace that stays on the same line.
fn is_horizontal_space(c: char) -> bool {
    c.is_whitespace() && !is_vertical_space(c)
}

/// Matches Unicode whitespace that ends a line or paragraph.
fn is_vertical_space(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{000b}' | '\u{000c}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
    )
}

/// Recognizes a technical reference abbreviation followed by a number.
fn is_numbered_reference(before: &str, after: &str) -> bool {
    let name = before
        .rsplit(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or("");
    ["fig", "figs", "eq", "eqs", "sec", "ref", "no"]
        .iter()
        .any(|abbreviation| name.eq_ignore_ascii_case(abbreviation))
        && after.trim_start().starts_with(|c: char| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::sentences;

    fn collect(text: &str) -> Vec<&str> {
        sentences(text).map(|range| &text[range]).collect()
    }

    #[test]
    fn segments_cover_the_text_in_order() {
        assert_eq!(
            collect("One. Two? Three!\nFour"),
            ["One. ", "Two? ", "Three!\n", "Four"]
        );
        assert!(collect("").is_empty());
    }

    #[test]
    fn decimals_do_not_end_sentences() {
        assert_eq!(
            collect("Set 2.5 bar on v1.2 now. Done."),
            ["Set 2.5 bar on v1.2 now. ", "Done."]
        );
    }

    #[test]
    fn line_leading_list_markers_stay_with_their_text() {
        assert_eq!(
            collect("1. Stop.\n  10. Wait.\nContinue to step 2. Resume."),
            [
                "1. Stop.\n  ",
                "10. Wait.\n",
                "Continue to step 2. ",
                "Resume."
            ]
        );
        assert_eq!(collect("Stop. 2. Wait."), ["Stop. ", "2. ", "Wait."]);
    }

    #[test]
    fn list_markers_accept_unicode_horizontal_whitespace() {
        assert_eq!(
            collect("1.\u{00a0}Stop.\r\n\t\u{2003}2. Wait."),
            ["1.\u{00a0}Stop.\r\n\t\u{2003}", "2. Wait."]
        );
    }

    #[test]
    fn list_markers_require_item_text_on_the_same_line() {
        for line_break in [
            "\n", "\r", "\r\n", "\u{000b}", "\u{000c}", "\u{0085}", "\u{2028}", "\u{2029}",
        ] {
            let marker = alloc::format!("2.\u{00a0}{line_break}\u{2003}");
            let text = alloc::format!("{marker}Wait.");
            assert_eq!(collect(&text), [marker.as_str(), "Wait."], "{text:?}");
        }
        assert_eq!(
            collect("Stop.\u{2003}2.\u{00a0}Wait."),
            ["Stop.\u{2003}", "2.\u{00a0}", "Wait."]
        );
    }

    #[test]
    fn segments_keep_multibyte_boundaries() {
        let text = "Stop at 85°C. Wait 5 µs.";
        assert_eq!(collect(text), ["Stop at 85°C. ", "Wait 5 µs."]);
    }

    #[test]
    fn line_wrap_does_not_split_a_condition() {
        let text = "Press hello only if\nworld is connected.\nStop.";
        assert_eq!(
            collect(text),
            ["Press hello only if\nworld is connected.\n", "Stop."]
        );
    }
}
