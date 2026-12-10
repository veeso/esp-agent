//! Indexes the field guide to the SQLite shell.

use alloc::vec::Vec;

use esp_agent::chunker::{ChunkConfig, Chunker, Metadata, Section};
use esp_agent::model::{Embedder, Model};
use esp_agent::search::Knowledge;

/// The complete source, stored in flash. A blank pair of lines separates chapters.
pub const TEXT: &str = include_str!("sqlite-guide.txt");
pub const QUERY: &str = "How do I export a CSV report with column headers?";

// ANCHOR: limits
// Large enough to keep the commands of a procedure with the sentence that introduces them.
const MIN_TOKENS: usize = 56;
const MAX_TOKENS: usize = 96;
const OVERLAP_TOKENS: usize = 8;
// ANCHOR_END: limits

// ANCHOR: payload
/// Each hit identifies its excerpt and links to the upstream command reference.
#[derive(Debug)]
pub struct Payload {
    pub metadata: Metadata<'static>,
    pub reference: &'static str,
}
// ANCHOR_END: payload

/// Builds a searchable index over chapters of the embedded guide.
pub fn index(model: Model) -> Knowledge<Payload> {
    let mut sections = Vec::new();
    let mut start = 0;
    for chapter in TEXT.split_inclusive("\n\n\n") {
        let end = start + chapter.len();
        sections.push(Section {
            range: start..end,
            tag: chapter.lines().next(),
        });
        start = end;
    }

    // ANCHOR: split_and_index
    let mut knowledge = Knowledge::new(Embedder::new(model));
    let config = ChunkConfig::Semantic {
        min_tokens: MIN_TOKENS,
        max_tokens: MAX_TOKENS,
        overlap_tokens: OVERLAP_TOKENS,
        threshold: 0.8,
    };
    let chunker = Chunker::new(knowledge.embedder(), config).expect("the limits fit the model");
    let passages = chunker
        .split_sections(1, TEXT, &sections)
        .expect("the chapters cover the guide");
    for passage in passages {
        let payload = Payload {
            metadata: passage.metadata,
            reference: "https://www.sqlite.org/cli.html",
        };
        knowledge.insert(passage.text, payload);
    }
    // ANCHOR_END: split_and_index
    knowledge
}
