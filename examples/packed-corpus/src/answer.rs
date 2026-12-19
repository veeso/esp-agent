//! Renders the evidence of one question with the manual it was cut from.

use core::fmt;

use esp_agent::evidence::Evidence;
use esp_agent::search::{PackedCorpus, PackedPassage};

// ANCHOR: render
/// Sends one line per span, or a line that says no evidence was returned, to the console.
pub fn render(
    corpus: &PackedCorpus<'_>,
    evidence: &Evidence<'_, PackedPassage>,
    mut line: impl FnMut(fmt::Arguments<'_>),
) {
    if evidence.is_abstention() {
        line(format_args!("No evidence in the manuals."));
    }
    for span in &evidence.spans {
        let name = corpus
            .documents()
            .get(span.payload.document as usize)
            .map_or("unknown document", |document| document.name);
        let source = span.source_range(span.payload.start as usize);
        line(format_args!(
            "{name} bytes {start}..{end}: {text}",
            start = source.start,
            end = source.end,
            text = span.text,
        ));
    }
}
// ANCHOR_END: render
