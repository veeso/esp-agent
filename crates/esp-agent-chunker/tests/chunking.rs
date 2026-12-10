//! Checks document splitting through a real model folder.

#[path = "../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;

use esp_agent_chunker::{ChunkConfig, ChunkError, Chunker, Passage, Section};
use esp_agent_model::{Embedder, Model, model};

/// `hello` is `[1, 0]`, `world` is `[0, 1]`, `fox` is `[1, 1]`, and `hotdog` is `[0, 0]`.
static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

fn recursive<'a>(
    min_tokens: usize,
    max_tokens: usize,
    overlap_tokens: usize,
    separators: &'a [&'a str],
) -> ChunkConfig<'a> {
    ChunkConfig::Recursive {
        min_tokens,
        max_tokens,
        overlap_tokens,
        separators,
    }
}

fn semantic(
    min_tokens: usize,
    max_tokens: usize,
    overlap_tokens: usize,
    threshold: f32,
) -> ChunkConfig<'static> {
    ChunkConfig::Semantic {
        min_tokens,
        max_tokens,
        overlap_tokens,
        threshold,
    }
}

#[test]
fn chunk_config_rejects_invalid_limits_before_splitting() {
    let embedder = Embedder::new(TINY_2D);
    let limit = embedder.config().max_length;
    let rejected: [(ChunkConfig<'_>, ChunkError); 11] = [
        (recursive(0, 0, 0, &[]), ChunkError::ZeroMaxTokens),
        (recursive(4, 3, 0, &[]), ChunkError::MinAboveMax),
        (recursive(0, 3, 3, &[]), ChunkError::OverlapNotBelowMax),
        (
            recursive(0, limit + 1, 0, &[]),
            ChunkError::MaxAboveEmbedderLimit,
        ),
        (recursive(0, 3, 0, &["\n", ""]), ChunkError::EmptySeparator),
        (semantic(0, 0, 0, 0.0), ChunkError::ZeroMaxTokens),
        (semantic(4, 3, 0, 0.0), ChunkError::MinAboveMax),
        (semantic(0, 3, 3, 0.0), ChunkError::OverlapNotBelowMax),
        (semantic(0, 3, 0, f32::NAN), ChunkError::InvalidThreshold),
        (
            semantic(0, 3, 0, f32::INFINITY),
            ChunkError::InvalidThreshold,
        ),
        (semantic(0, 3, 0, -1.01), ChunkError::InvalidThreshold),
    ];
    for (config, error) in rejected {
        assert_eq!(Chunker::new(&embedder, config).unwrap_err(), error);
    }
    assert_eq!(
        Chunker::new(&embedder, semantic(0, 3, 0, 1.01)).unwrap_err(),
        ChunkError::InvalidThreshold
    );
}

#[test]
fn chunk_config_accepts_the_boundary_values() {
    let embedder = Embedder::new(TINY_2D);
    let limit = embedder.config().max_length;
    let accepted = [
        recursive(0, 3, 0, &[]),
        recursive(3, 3, 2, &["\n\n", " "]),
        recursive(0, limit, 0, &[]),
        semantic(0, 3, 0, -1.0),
        semantic(3, 3, 2, 1.0),
    ];
    for config in accepted {
        assert!(Chunker::new(&embedder, config).is_ok(), "{config:?}");
    }
}

fn ranges(passages: &[Passage<'_>]) -> Vec<(usize, usize)> {
    passages
        .iter()
        .map(|p| (p.metadata.range.start, p.metadata.range.end))
        .collect()
}

/// Counts tokens with a tokenizer that does not truncate, independently of the chunker.
fn tokens(text: &str) -> usize {
    let mut embedder = Embedder::new(TINY_2D);
    embedder.config_mut().max_length = usize::MAX;
    embedder.tokenizer().encode_with_unk(text).len()
}

/// Splits twice and checks the guarantees that every strategy shares.
fn split_and_check<'s>(
    config: ChunkConfig<'_>,
    max: usize,
    overlap: usize,
    source: &'s str,
) -> Vec<Passage<'s>> {
    let chunker = Chunker::new(&Embedder::new(TINY_2D), config).unwrap();
    let passages = chunker.split(7, source).unwrap();
    assert_eq!(passages, chunker.split(7, source).unwrap());
    assert_eq!(passages.first().unwrap().metadata.range.start, 0);
    assert_eq!(passages.last().unwrap().metadata.range.end, source.len());
    let mut previous: Option<&Passage<'_>> = None;
    for (ordinal, p) in passages.iter().enumerate() {
        let range = p.metadata.range.clone();
        assert_eq!(p.text, &source[range.clone()]);
        assert_eq!((p.metadata.doc_id, p.metadata.ordinal), (7, ordinal));
        assert!(tokens(p.text) <= max, "{:?} overflows", p.text);
        if let Some(previous) = previous {
            let before = &previous.metadata.range;
            assert!(range.end > before.end, "ends must advance");
            assert!(range.start >= before.start && range.start <= before.end);
            assert!(tokens(&source[range.start..before.end]) <= overlap);
        }
        previous = Some(p);
    }
    passages
}

#[test]
fn recursive_prefers_the_higher_priority_separator() {
    let embedder = Embedder::new(TINY_2D);
    let config = recursive(1, 3, 0, &["\n\n", " "]);
    let chunker = Chunker::new(&embedder, config).unwrap();

    let passages = chunker.split(1, "hello world\n\nhello world").unwrap();

    assert_eq!(ranges(&passages), [(0, 13), (13, 24)]);
}

#[test]
fn recursive_merges_pieces_until_the_minimum_is_reached() {
    let embedder = Embedder::new(TINY_2D);
    let text = "hello\n\nworld\n\nfox\n\nhello";
    let separators = ["\n\n"];

    let eager = Chunker::new(&embedder, recursive(1, 3, 0, &separators)).unwrap();
    assert_eq!(
        ranges(&eager.split(1, text).unwrap()),
        [(0, 7), (7, 14), (14, 19), (19, 24)]
    );

    let patient = Chunker::new(&embedder, recursive(3, 3, 0, &separators)).unwrap();
    assert_eq!(
        ranges(&patient.split(1, text).unwrap()),
        [(0, 19), (19, 24)]
    );
}

#[test]
fn recursive_counts_unknown_words_against_the_budget() {
    let mut embedder = Embedder::new(TINY_2D);
    embedder.config_mut().max_length = 2;
    let chunker = Chunker::new(&embedder, recursive(0, 2, 0, &[])).unwrap();

    let passages = chunker.split(1, "hello xx world").unwrap();

    assert_eq!(ranges(&passages), [(0, 9), (9, 14)]);
}

#[test]
fn recursive_covers_text_that_matches_no_separator() {
    let source = "h\u{e9}llo   w\u{f6}rld fox\n\n  hello fox \u{fc}n\u{ef} w\u{f6}rld  \n";
    for overlap in [0, 1, 2] {
        split_and_check(recursive(0, 3, overlap, &["\r\n"]), 3, overlap, source);
    }
}

#[test]
fn recursive_repeats_whole_words_when_overlap_fits() {
    let config = recursive(0, 3, 1, &[]);

    let passages = split_and_check(config, 3, 1, "hello world fox hello");

    assert_eq!(ranges(&passages), [(0, 16), (12, 21)]);
    assert_eq!(passages[1].text, "fox hello");
}

#[test]
fn recursive_cuts_a_word_the_model_cannot_hold_at_characters() {
    let source = "北京";
    assert_eq!(tokens(source), 2);
    let passages = split_and_check(recursive(0, 1, 0, &[]), 1, 0, source);
    assert_eq!(ranges(&passages), [(0, 3), (3, 6)]);
    assert_eq!([passages[0].text, passages[1].text], ["北", "京"]);
}

#[test]
fn empty_text_has_no_passage_and_whitespace_is_content() {
    let chunker = Chunker::new(&Embedder::new(TINY_2D), recursive(0, 3, 0, &[])).unwrap();
    assert!(chunker.split(1, "").unwrap().is_empty());
    assert_eq!(ranges(&chunker.split(1, " \n ").unwrap()), [(0, 3)]);
}

fn section<'a>(start: usize, end: usize, tag: Option<&'a str>) -> Section<'a> {
    Section {
        range: start..end,
        tag,
    }
}

#[test]
fn sections_tag_passages_and_never_share_overlap() {
    let chunker = Chunker::new(&Embedder::new(TINY_2D), recursive(0, 4, 2, &[])).unwrap();
    let sections = [section(0, 3, Some("a")), section(3, 6, Some("b"))];

    let passages = chunker.split_sections(1, "\u{e9}\nfox", &sections).unwrap();

    assert_eq!(ranges(&passages), [(0, 3), (3, 6)]);
    let tags: Vec<_> = passages.iter().map(|p| p.metadata.tag).collect();
    assert_eq!(tags, [Some("a"), Some("b")]);
    let ordinals: Vec<_> = passages.iter().map(|p| p.metadata.ordinal).collect();
    assert_eq!(ordinals, [0, 1]);
}

#[test]
fn sections_must_partition_the_text() {
    let chunker = Chunker::new(&Embedder::new(TINY_2D), recursive(0, 4, 0, &[])).unwrap();
    let text = "\u{e9}\nfox";
    let invalid = |sections: &[Section<'_>], index| {
        let error = chunker.split_sections(1, text, sections).unwrap_err();
        assert_eq!(error, ChunkError::InvalidSection { index });
        assert_eq!(
            error.to_string(),
            format!("invalid section partition at index {index}")
        );
    };

    invalid(&[section(0, 1, None), section(1, 6, None)], 0);
    invalid(&[section(0, 3, None), section(4, 6, None)], 1);
    invalid(&[section(0, 4, None), section(3, 6, None)], 1);
    invalid(&[section(0, 3, None), section(6, 3, None)], 1);
    invalid(&[section(0, 0, None), section(0, 6, None)], 0);
    invalid(&[section(0, 3, None)], 1);
    invalid(&[section(0, 7, None)], 0);
    invalid(&[], 0);
    assert!(chunker.split_sections(1, "", &[]).unwrap().is_empty());
}

#[test]
fn semantic_cuts_where_the_topic_changes_after_the_minimum() {
    let embedder = Embedder::new(TINY_2D);
    let text = "hello\nhello\nzzzzz\nworld";

    let split = Chunker::new(&embedder, semantic(2, 8, 0, 0.5)).unwrap();
    let passages = split.split(1, text).unwrap();
    assert_eq!(passages[0].text, "hello\nhello\nzzzzz\n");
    assert_eq!(passages[1].text, "world");
    assert_eq!(passages.len(), 2);

    let together = Chunker::new(&embedder, semantic(4, 8, 0, 0.5)).unwrap();
    assert_eq!(together.split(1, text).unwrap().len(), 1);
}

#[test]
fn semantic_cuts_at_topic_changes_between_sentences_on_one_line() {
    for source in ["hello. \tworld", "hello? \tworld", "hello! \tworld"] {
        let passages = split_and_check(semantic(1, 8, 0, 0.5), 8, 0, source);
        assert_eq!(ranges(&passages), [(0, 8), (8, 13)], "{source:?}");
    }
}

#[test]
fn semantic_enforces_the_maximum_within_one_topic() {
    let config = semantic(0, 2, 0, -1.0);

    let passages = split_and_check(config, 2, 0, "hello\nhello\nhello");

    assert_eq!(ranges(&passages), [(0, 12), (12, 17)]);
}

#[test]
fn semantic_splits_an_oversized_unit_before_embedding() {
    let source = "hello hello hello";
    let passages = split_and_check(semantic(0, 2, 0, -1.0), 2, 0, source);
    assert_eq!(ranges(&passages), [(0, 12), (12, 17)]);
}

#[test]
fn semantic_keeps_text_equal_to_the_threshold_together() {
    let config = semantic(1, 8, 0, 1.0);

    let passages = split_and_check(config, 8, 0, "hello\nhello\nhello");

    assert_eq!(passages.len(), 1);
}

#[test]
fn semantic_keeps_unknown_only_text() {
    let passages = split_and_check(semantic(0, 8, 0, 0.5), 8, 0, "zzzzz\nzzzzz");

    assert_eq!(passages.len(), 1);
}

#[test]
fn semantic_compares_with_the_whole_passage_not_the_previous_unit() {
    let text = "hello\nhello world\nworld";
    for overlap in [0, 1] {
        let passages = split_and_check(semantic(1, 8, overlap, 0.5), 8, overlap, text);

        let ends: Vec<_> = passages.iter().map(|p| p.metadata.range.end).collect();
        assert_eq!(ends, [18, 23]);
    }
}

#[test]
fn recursive_split_bounds_allocations_for_a_flash_sized_guide() {
    let source = "hello world fox.\n\n".repeat(4800);
    let embedder = Embedder::new(TINY_2D);
    let chunker = Chunker::new(&embedder, recursive(90, 96, 0, &["\n\n"])).unwrap();
    let largest = allocation_counter::largest_allocation_during(|| {
        let passages = chunker.split(7, &source).unwrap();
        assert_eq!(passages.len(), 209);
        assert_eq!(passages.last().unwrap().metadata.range.end, source.len());
    });
    assert!(
        largest < 64 * 1024,
        "largest allocation was {largest} bytes"
    );
}
