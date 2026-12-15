//! Checks the allocation contracts of the search paths.

#[path = "../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;

use allocation_counter::{allocations_during, largest_allocation_during};
use esp_agent_model::{Embedder, Model, Scratch, model};
use esp_agent_ranking::{Query, Ranking};
use esp_agent_retrieval::{
    Corpus, FusionConfig, Index, LexicalConfig, LexicalScratch, SearchStrategy,
};

static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

#[test]
fn search_into_with_enough_capacity_does_not_allocate() {
    let mut index = Index::new(2);
    for (payload, vector) in [[1.0, 0.0], [0.0, 1.0], [1.0, 1.0], [-1.0, 0.0], [1.0, -1.0]]
        .iter()
        .enumerate()
    {
        index.insert(vector, payload as u8);
    }
    let mut hits = Vec::with_capacity(3);

    let allocations = allocations_during(|| {
        index.search_into(&[1.0, 0.0], 3, &mut hits);
    });

    assert_eq!(allocations, 0);
    assert_eq!(hits.len(), 3);
}

const RANKINGS: [SearchStrategy; 4] = [
    SearchStrategy::Semantic,
    SearchStrategy::Lexical,
    SearchStrategy::Hybrid(FusionConfig::Weighted {
        semantic_weight: 0.7,
    }),
    SearchStrategy::Hybrid(FusionConfig::ReciprocalRank { k: 60 }),
];

#[test]
fn corpus_search_into_with_warm_buffers_does_not_allocate() {
    let mut corpus = Corpus::with_capacity(Embedder::new(TINY_2D), 4)
        .with_lexical_index(LexicalConfig::default());
    corpus.extend([("hello", 0_u8), ("hello", 1), ("fox", 2), ("world", 3)]);
    let mut scratch = Scratch::new();
    let mut lexical = LexicalScratch::new();
    let mut hits = Vec::with_capacity(2);
    let (excluded, wanted) = (0_u8, 3_u8);
    for strategy in RANKINGS {
        corpus
            .search_into(
                Query::new("hello world fox dog").with_ranking(Ranking::from(strategy)),
                2,
                &mut scratch,
                &mut lexical,
                &mut hits,
            )
            .unwrap();
    }

    for strategy in RANKINGS {
        let allocations = allocations_during(|| {
            corpus
                .search_into(
                    Query::new("hello")
                        .with_ranking(Ranking::from(strategy))
                        .filter(|id: &u8| *id != excluded)
                        .hint(|id: &u8| *id == wanted),
                    2,
                    &mut scratch,
                    &mut lexical,
                    &mut hits,
                )
                .unwrap();
        });

        assert_eq!(allocations, 0, "{strategy:?}");
        assert!(hits.iter().all(|hit| *hit.payload != excluded));
    }
}

#[test]
fn hits_stay_usable_while_the_scratch_buffers_serve_the_next_search() {
    let mut corpus = Corpus::new(Embedder::new(TINY_2D));
    corpus.extend([("hello", 0_u8), ("fox", 1)]);
    let mut scratch = Scratch::new();
    let mut lexical = LexicalScratch::new();
    let mut first = Vec::new();
    let mut second = Vec::new();
    corpus
        .search_into(
            Query::new("hello"),
            1,
            &mut scratch,
            &mut lexical,
            &mut first,
        )
        .unwrap();
    corpus
        .search_into(
            Query::new("fox"),
            1,
            &mut scratch,
            &mut lexical,
            &mut second,
        )
        .unwrap();

    assert_eq!((first[0].payload, second[0].payload), (&0, &1));
}

#[test]
fn repeated_unicode_embedding_and_search_do_not_allocate() {
    let embedder = Embedder::new(TINY_2D);
    let expected = embedder.embed("hello");
    let mut corpus = Corpus::new(embedder);
    corpus.insert("hello", ());
    let mut out = [0.0; 2];
    let mut hits = Vec::with_capacity(1);
    let mut scratch = Scratch::new();
    let mut lexical = LexicalScratch::new();
    let text = "hel\u{0301}\u{0301}\u{0301}\u{0301}lo \u{302e}\u{1b44}";
    corpus
        .search_into(Query::new(text), 1, &mut scratch, &mut lexical, &mut hits)
        .unwrap();

    let allocations = allocations_during(|| {
        for _ in 0..2 {
            corpus.embedder().embed_with(text, &mut scratch, &mut out);
            corpus
                .search_into(Query::new(text), 1, &mut scratch, &mut lexical, &mut hits)
                .unwrap();
        }
    });
    assert_eq!(allocations, 0);
    assert_eq!(out.as_slice(), expected);
    assert_eq!(hits[0].index, 0);
}

#[test]
fn search_into_ranks_increasing_scores_in_reused_storage() {
    let mut index = Index::new(2);
    for i in 0..1024 {
        index.insert(&[i as f32 / 1024.0, 1.0], ());
    }
    let mut hits = Vec::with_capacity(index.len());
    for k in [1024, 513, 2] {
        let allocations = allocations_during(|| index.search_into(&[1.0, 0.0], k, &mut hits));
        assert_eq!(allocations, 0);
        assert!(hits.iter().map(|hit| hit.index).eq((1024 - k..1024).rev()));
    }
}

#[test]
fn lexical_and_hybrid_buffers_are_bounded_and_reusable_across_queries() {
    const ENTRIES: usize = 1024;
    let mut corpus = Corpus::with_capacity(Embedder::new(TINY_2D), ENTRIES)
        .with_lexical_index(LexicalConfig { candidates: 1 });
    corpus.extend((0..ENTRIES).map(|id| ("hello a b c d e f g h", id)));
    let mut scratch = Scratch::new();
    let mut lexical = LexicalScratch::new();
    let mut hits = Vec::with_capacity(1);
    let warmup = "hello x x x x x x x x";
    corpus.embedder().embed_scratch(warmup, &mut scratch);
    let mut run = |strategy, text, limit| {
        corpus
            .search_into(
                Query::new(text)
                    .with_ranking(Ranking::from(strategy))
                    .filter(|id: &usize| *id < limit),
                1,
                &mut scratch,
                &mut lexical,
                &mut hits,
            )
            .unwrap();
        assert_eq!(hits[0].index, 0);
        assert_eq!(hits[0].lexical.map(|c| c.rank), Some(1));
        let semantic = (strategy != SearchStrategy::Lexical).then_some(1);
        assert_eq!(hits[0].semantic.map(|c| c.rank), semantic, "{strategy:?}");
    };
    run(SearchStrategy::Lexical, warmup, 1);
    for strategy in [
        SearchStrategy::Lexical,
        SearchStrategy::Hybrid(FusionConfig::Weighted {
            semantic_weight: 0.7,
        }),
        SearchStrategy::Hybrid(FusionConfig::ReciprocalRank { k: 60 }),
        SearchStrategy::Lexical,
    ] {
        for limit in [1, ENTRIES] {
            assert_eq!(
                allocations_during(|| run(strategy, "hello a b c d e f g h", limit)),
                0,
                "{strategy:?}, limit={limit}"
            );
        }
    }
}

#[test]
fn one_candidate_per_branch_needs_only_one_full_length_score_buffer() {
    const ENTRIES: usize = 1024;
    let mut corpus = Corpus::with_capacity(Embedder::new(TINY_2D), ENTRIES)
        .with_lexical_index(LexicalConfig { candidates: 1 });
    corpus.extend((0..ENTRIES).map(|id| ("hello", id)));
    for strategy in [
        SearchStrategy::Lexical,
        SearchStrategy::Hybrid(FusionConfig::ReciprocalRank { k: 60 }),
    ] {
        let largest = largest_allocation_during(|| {
            let hits = corpus
                .search(Query::new("hello").with_ranking(Ranking::from(strategy)), 1)
                .unwrap();
            assert_eq!(hits[0].index, 0);
        });
        assert_eq!(largest, ENTRIES * size_of::<f32>(), "{strategy:?}");
    }
}
