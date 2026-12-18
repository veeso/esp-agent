//! The rules that keep the context a selected sentence depends on.

use core::ops::Range;

use crate::evidence::SpanContext;
use crate::sentences::{sentences, sentences_from, without_list_marker};
use crate::settings::ContextCues;

/// What the context rules make of a selected sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Expansion {
    /// The byte range to return and how much context it holds.
    Span(Range<usize>, SpanContext),
    /// The visible dependency range also depends on text before its passage.
    Unreliable(Range<usize>),
}

/// Expands the sentence `selected` of `text` to the neighbors it depends on.
///
/// `selected` is a sentence byte range. Scans its neighbors without storing their ranges.
/// Line-leading list markers are ignored when matching openers, not when quoting text.
///
/// 1. *Backward.* A sentence that starts with an opener continues the one before it, so the
///    span starts there. The earliest sentence before the span that holds a qualifier starts
///    it instead, because a prerequisite or prohibition governs what follows. Openers of that
///    sentence extend it again.
/// 2. *Dangling.* A first sentence that still starts with an opener has its context in an
///    earlier passage, so the sentence is [`Unreliable`](Expansion::Unreliable).
/// 3. *Forward.* A following qualifier belongs to the span, along with any intervening openers.
/// 4. *Size.* A span of more than `max` sentences gives the whole text if it does not start
///    with a dangling opener.
pub(crate) fn expand(
    text: &str,
    selected: Range<usize>,
    cues: &ContextCues<'_>,
    max: usize,
) -> Expansion {
    let opens =
        |range: &Range<usize>| matches_start(without_list_marker(text, range), cues.openers);
    let qualifies = |sentence| contains_word(sentence, cues.qualifiers);
    let mut leading_opener = false;
    let mut chain_start = (0, 0);
    let mut prerequisite = None;
    let mut count = 0;
    for range in sentences(&text[..selected.end]) {
        let sentence = &text[range.clone()];
        let opener = opens(&range);
        if range.start == 0 {
            leading_opener = opener;
        }
        if !opener {
            chain_start = (count, range.start);
        }
        if range.start < selected.start && prerequisite.is_none() && qualifies(sentence) {
            prerequisite = Some(chain_start);
        }
        count += 1;
    }
    let (before, start) = prerequisite.unwrap_or(chain_start);

    let selected_count = count - before;
    let mut count = selected_count;
    let mut end = selected.end;
    for (offset, range) in sentences_from(text, end).enumerate() {
        if count > max {
            break;
        }
        let sentence = &text[range.clone()];
        if qualifies(sentence) {
            // Count the intervening continuations only once a qualifier needs them.
            count = selected_count + offset + 1;
            end = range.end;
        } else if !opens(&range) {
            break;
        }
    }

    let range = start..end;
    if leading_opener && (start == 0 || count > max) {
        return Expansion::Unreliable(range);
    }
    let whole = 0..text.len();
    if count > max {
        return Expansion::Span(whole, SpanContext::Passage);
    }
    let context = if range == whole {
        SpanContext::Passage
    } else if range == selected {
        SpanContext::Sentence
    } else {
        SpanContext::Expanded
    };
    Expansion::Span(range, context)
}

/// Returns `true` when `text` starts with one of the `cues` as whole words, ignoring ASCII case
/// and leading whitespace.
fn matches_start(text: &str, cues: &[&str]) -> bool {
    let text = text.trim_start();
    cues.iter().any(|cue| starts_with_word(text, cue))
}

/// Returns `true` when `text` holds one of the `cues` as whole words, ignoring ASCII case.
fn contains_word(text: &str, cues: &[&str]) -> bool {
    let mut boundary = true;
    for (offset, c) in text.char_indices() {
        if boundary
            && cues
                .iter()
                .any(|cue| starts_with_word(&text[offset..], cue))
        {
            return true;
        }
        boundary = !c.is_alphanumeric();
    }
    false
}

/// Returns `true` when `text` starts with the nonempty `cue`, which a letter or digit does
/// not continue.
fn starts_with_word(text: &str, cue: &str) -> bool {
    !cue.is_empty()
        && text.is_char_boundary(cue.len())
        && text
            .get(..cue.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(cue))
        && !text[cue.len()..].starts_with(char::is_alphanumeric)
}
