//! Checks that a search hit leads back to the section of the source it came from.

extern crate alloc;

use esp_agent::chunker::{ChunkConfig, ChunkError, Chunker, Metadata, Section};
use esp_agent::model::{Embedder, Model, model};
use esp_agent::search::{Agent, Knowledge, SearchQuery};

/// `hello` is `[1, 0]`, `world` is `[0, 1]`, `fox` is `[1, 1]`, and `hotdog` is `[0, 0]`.
static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
static POTION: Model = model!("../../examples/common/model");

#[test]
fn semantic_keeps_repeated_potion_vectors_together_at_the_threshold() {
    let embedder = Embedder::new(POTION);
    let config = ChunkConfig::Semantic {
        min_tokens: 0,
        max_tokens: 96,
        overlap_tokens: 0,
        threshold: 1.0,
    };
    let chunker = Chunker::new(&embedder, config).unwrap();
    let text = "station\n".repeat(6);
    let passages = chunker.split(1, &text).unwrap();
    assert_eq!(passages.len(), 1);
    assert_eq!(passages[0].text, text);
}

#[test]
fn one_token_budget_checks_longer_prefixes_before_reporting_an_offset() {
    let embedder = Embedder::new(POTION);
    let config = ChunkConfig::Recursive {
        min_tokens: 0,
        max_tokens: 1,
        overlap_tokens: 0,
        separators: &[],
    };
    let chunker = Chunker::new(&embedder, config).unwrap();
    assert_eq!(
        chunker.split(1, "ok 가").unwrap_err(),
        ChunkError::Unsplittable { offset: 3 }
    );

    let passages = chunker.split(1, "가🫠!").unwrap();
    let texts: Vec<_> = passages.iter().map(|passage| passage.text).collect();
    assert_eq!(texts, ["가🫠", "!"]);
}

/// What the application stores next to each passage.
#[derive(Debug, PartialEq)]
struct Payload<'s> {
    metadata: Metadata<'s>,
    page: u32,
}

#[test]
fn search_hit_traces_back_to_its_section() {
    let manual = "hello\nworld\n";
    let sections = [
        Section {
            range: 0..6,
            tag: Some("greeting"),
        },
        Section {
            range: 6..12,
            tag: Some("place"),
        },
    ];
    let mut knowledge = Knowledge::new(Embedder::new(TINY_2D));
    let config = ChunkConfig::Recursive {
        min_tokens: 0,
        max_tokens: 2,
        overlap_tokens: 0,
        separators: &["\n"],
    };
    let chunker = Chunker::new(knowledge.embedder(), config).unwrap();
    for (page, passage) in (1..).zip(chunker.split_sections(9, manual, &sections).unwrap()) {
        let payload = Payload {
            metadata: passage.metadata,
            page,
        };
        knowledge.insert(passage.text, payload);
    }

    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let hit = &agent.search(SearchQuery::new("world", 1))[0];

    let Payload { metadata, page } = hit.payload;
    assert_eq!(
        (metadata.doc_id, metadata.ordinal, metadata.tag, *page),
        (9, 1, Some("place"), 2)
    );
    assert_eq!(metadata.range, 6..12);
    assert_eq!(hit.text, &manual[metadata.range.clone()]);
}

#[path = "../../../examples/chunker/src/manual.rs"]
mod manual;

#[test]
fn sqlite_export_query_traces_to_the_procedure_within_its_chapter() {
    let knowledge = manual::index(POTION);
    let agent = Agent::new(POTION, &knowledge).unwrap();
    let hits = agent.search(SearchQuery::new(manual::QUERY, 1));
    let hit = &hits[0];
    assert_eq!(hit.payload.metadata.tag, Some("Export a CSV report"));
    assert!(hit.text.contains(".once report.csv"), "{hit:?}");
    assert_eq!(hit.text, &manual::TEXT[hit.payload.metadata.range.clone()]);
    assert!(hit.payload.metadata.range.start > manual::TEXT.find("Export a CSV report").unwrap());
    assert_eq!(hit.payload.reference, "https://www.sqlite.org/cli.html");
}

#[test]
fn chapter_filter_keeps_the_sqlite_lookup_inside_one_chapter() {
    let knowledge = manual::index(POTION);
    let agent = Agent::new(POTION, &knowledge).unwrap();
    // ANCHOR: chapter_filter
    let backup = Some("Make and check a backup");

    let hits = agent.search(
        SearchQuery::new(manual::QUERY, 3).filter(|p: &manual::Payload| p.metadata.tag == backup),
    );
    let missing = agent.search(
        SearchQuery::new(manual::QUERY, 3)
            .filter(|p: &manual::Payload| p.metadata.tag == Some("Calibrate the sensor")),
    );

    assert!(missing.is_empty());
    // ANCHOR_END: chapter_filter

    assert!(!hits.is_empty());
    assert!(
        hits.iter().all(|hit| hit.payload.metadata.tag == backup),
        "{hits:?}"
    );
}
