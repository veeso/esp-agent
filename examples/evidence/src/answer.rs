//! Renders one result from the manual without treating abstention as proof of absence.

use core::fmt;

use esp_agent::chunker::Metadata;
use esp_agent::evidence::Evidence;

/// The console's confidence floor for this manual and the shipped model, without score boosts.
const MIN_CONFIDENCE: f32 = 0.66;

// ANCHOR: render
/// Sends each line of the answer and any omissions to the console.
pub fn render(evidence: &Evidence<'_, Metadata<'_>>, mut line: impl FnMut(fmt::Arguments<'_>)) {
    if evidence.is_truncated() || evidence.omitted.unreliable > 0 {
        line(format_args!(
            "Omitted evidence: {omitted:?}",
            omitted = evidence.omitted
        ));
    }
    let mut spans = evidence
        .spans
        .iter()
        .filter(|span| span.score >= MIN_CONFIDENCE)
        .peekable();
    if spans.peek().is_none() {
        line(format_args!("No evidence was returned."));
    }
    for span in spans {
        let source = span.source_range(span.payload.range.start);
        line(format_args!(
            "{score:.3} {tag}, bytes {start}..{end}",
            score = span.score,
            tag = span.payload.tag.unwrap_or("untagged"),
            start = source.start,
            end = source.end,
        ));
        line(format_args!("{text}", text = span.text));
    }
}
// ANCHOR_END: render
