//! Checks that a corpus stores and searches its texts through a real model folder.

use std::cell::Cell;

use esp_agent_model::{Embedder, Model, Scratch, model};
use esp_agent_ranking::{Query, Ranking};
use esp_agent_retrieval::{Corpus, LexicalConfig, LexicalScratch, SearchError, TextHit};

static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
static TINY_3D: Model = model!("../esp-agent-model/tests/fixtures/tiny-3d");

#[derive(Debug, PartialEq)]
struct Doc {
    id: u32,
}

fn three_docs() -> Corpus<Doc> {
    let mut corpus = Corpus::new(Embedder::new(TINY_2D));
    corpus.insert(&String::from("hello"), Doc { id: 1 });
    corpus.insert("fox", Doc { id: 2 });
    corpus.insert("world", Doc { id: 3 });
    corpus
}

#[test]
fn extend_inserts_every_text() {
    let mut corpus = Corpus::new(Embedder::new(TINY_2D));
    corpus.extend([("hello", 'a'), ("fox", 'b')]);

    assert_eq!(corpus.len(), 2);
    assert!(!corpus.is_empty());
    assert_eq!(corpus.index().dim(), 2);
}

#[test]
fn text_returns_the_original_text() {
    let mut corpus = Corpus::new(Embedder::new(TINY_2D));
    corpus.insert("hello", ());
    corpus.insert("fox", ());

    assert_eq!(corpus.text(0), Some("hello"));
    assert_eq!(corpus.text(corpus.len()), None);
}

#[test]
fn with_capacity_starts_empty() {
    let corpus = Corpus::<()>::with_capacity(Embedder::new(TINY_2D), 4);

    assert_eq!(corpus.len(), 0);
    assert!(corpus.is_empty());
}

#[test]
fn corpora_have_no_lexical_index_by_default() {
    let corpus = Corpus::<()>::new(Embedder::new(TINY_2D));
    assert!(corpus.lexical_index().is_none());
}

#[test]
fn late_lexical_index_backfills_earlier_texts() {
    let mut corpus = Corpus::new(Embedder::new(TINY_2D));
    corpus.insert("hello E42", 'a');
    let mut corpus = corpus.with_lexical_index(LexicalConfig::default());
    corpus.extend([("fox E43", 'b'), ("world E42", 'c')]);

    let lexical = corpus.lexical_index().unwrap();
    assert_eq!(lexical.len(), corpus.len());
    assert_eq!(lexical.terms(), 5); // hello, e42, fox, e43, world
    assert_eq!(lexical.config(), LexicalConfig::default());
    let hits = corpus
        .search(Query::new("hello").with_ranking(Ranking::lexical()), 3)
        .unwrap();
    assert_eq!(hits[0].text, "hello E42");
}

#[test]
fn corpus_returns_closest_texts_first() {
    let corpus = three_docs();
    let hits = corpus.search(Query::new("hello"), usize::MAX).unwrap();

    let docs: Vec<_> = hits.iter().map(|hit| (hit.text, hit.payload.id)).collect();
    let scores: Vec<f32> = hits.iter().map(|hit| hit.score).collect();
    assert_eq!(docs, [("hello", 1), ("fox", 2), ("world", 3)]);
    let expected = [1.0, core::f32::consts::FRAC_1_SQRT_2, 0.0];
    for (score, expected) in scores.iter().zip(expected) {
        assert!((score - expected).abs() < 1e-6, "score was {score}");
    }
}

#[test]
fn search_without_known_words_returns_hits_in_insertion_order() {
    let corpus = three_docs();
    let hits = corpus.search(Query::new("xyz"), 2).unwrap();

    let indices: Vec<usize> = hits.iter().map(|hit| hit.index).collect();
    let scores: Vec<f32> = hits.iter().map(|hit| hit.score).collect();
    assert_eq!(indices, [0, 1]);
    assert_eq!(scores, [0.0, 0.0]);
}

#[test]
fn one_scratch_serves_corpora_of_different_dimensions() {
    let mut flat = Corpus::new(Embedder::new(TINY_2D));
    flat.insert("hello", ());
    let mut deep = Corpus::new(Embedder::new(TINY_3D));
    deep.insert("hello", ());
    let mut scratch = Scratch::new();
    let mut lexical = LexicalScratch::new();
    let mut hits = Vec::new();

    for corpus in [&flat, &deep, &flat] {
        corpus
            .search_into(
                Query::new("hello"),
                1,
                &mut scratch,
                &mut lexical,
                &mut hits,
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        let score = hits[0].score;
        assert!((score - 1.0).abs() < 1e-6, "score was {score}");
    }
}

#[test]
fn empty_search_results_replace_previous_hits() {
    let full = three_docs();
    let empty = Corpus::<Doc>::new(Embedder::new(TINY_2D));
    let mut scratch = Scratch::new();
    let mut lexical = LexicalScratch::new();
    let mut hits = Vec::new();
    for (next, k) in [(&full, 0), (&empty, 1)] {
        full.search_into(
            Query::new("hello"),
            1,
            &mut scratch,
            &mut lexical,
            &mut hits,
        )
        .unwrap();
        assert_eq!(hits.len(), 1);
        next.search_into(
            Query::new("hello"),
            k,
            &mut scratch,
            &mut lexical,
            &mut hits,
        )
        .unwrap();
        assert!(hits.is_empty());
    }
}

#[test]
fn search_into_clears_the_destination_on_zero_results() {
    let corpus = three_docs();
    let mut scratch = Scratch::new();
    let mut lexical = LexicalScratch::new();
    let mut hits = Vec::new();
    corpus
        .search_into(
            Query::new("hello"),
            3,
            &mut scratch,
            &mut lexical,
            &mut hits,
        )
        .unwrap();
    assert_eq!(hits.len(), 3);

    let nothing = Query::new("hello").filter(|_: &Doc| false);
    corpus
        .search_into(nothing, 3, &mut scratch, &mut lexical, &mut hits)
        .unwrap();
    assert!(hits.is_empty());
}

#[test]
fn search_into_leaves_the_destination_untouched_on_errors() {
    let corpus = three_docs();
    let mut scratch = Scratch::new();
    let mut lexical = LexicalScratch::new();
    let mut hits = Vec::new();
    corpus
        .search_into(
            Query::new("hello"),
            2,
            &mut scratch,
            &mut lexical,
            &mut hits,
        )
        .unwrap();

    let query = Query::new("hello").with_ranking(Ranking::lexical());
    assert_eq!(
        corpus.search_into(query, 2, &mut scratch, &mut lexical, &mut hits),
        Err(SearchError::MissingLexicalIndex)
    );
    assert_eq!(hits.len(), 2);
}

#[test]
fn reused_hits_can_read_text_owned_by_the_corpus() {
    let corpus = three_docs();
    let mut scratch = Scratch::new();
    let mut lexical = LexicalScratch::new();
    let mut hits = Vec::new();
    corpus
        .search_into(
            Query::new("hello"),
            1,
            &mut scratch,
            &mut lexical,
            &mut hits,
        )
        .unwrap();

    assert_eq!(corpus.text(hits[0].index), Some("hello"));
    assert_eq!(corpus.text(corpus.len()), None);
}

#[test]
fn search_over_an_empty_corpus_returns_no_hits() {
    let corpus = Corpus::<()>::new(Embedder::new(TINY_2D));

    assert!(corpus.search(Query::new("hello"), 3).unwrap().is_empty());
}

#[test]
fn hits_outlive_the_query_text() {
    let mut corpus = Corpus::new(Embedder::new(TINY_2D));
    corpus.insert("hello", 1);
    let hits = {
        let text = String::from("hello");
        corpus.search(Query::new(&text), 1).unwrap()
    };

    assert_eq!(*hits[0].payload, 1);
}

#[test]
fn configuration_errors_come_before_empty_results() {
    let empty: Corpus<u8> = Corpus::new(Embedder::new(TINY_2D));
    assert_eq!(
        empty.search(Query::new("x").with_ranking(Ranking::lexical()), 3),
        Err(SearchError::MissingLexicalIndex)
    );
    assert_eq!(
        empty.search(Query::new("").with_ranking(Ranking::hybrid(2.0)), 0),
        Err(SearchError::InvalidWeight)
    );
    assert_eq!(
        empty.search(Query::new("x").with_ranking(Ranking::word_overlap()), 1),
        Err(SearchError::UnsupportedRanking)
    );
}

#[test]
fn search_for_zero_results_returns_no_hits() {
    let corpus = three_docs();

    assert!(corpus.search(Query::new("hello"), 0).unwrap().is_empty());
}

#[test]
fn search_keeps_insertion_order_for_equal_nonzero_scores() {
    let mut corpus = Corpus::new(Embedder::new(TINY_2D));
    corpus.insert("hello", Doc { id: 1 });
    corpus.insert("world", Doc { id: 2 });
    corpus.insert("hello", Doc { id: 3 });

    let hits = corpus.search(Query::new("hello"), 2).unwrap();

    let ids: Vec<u32> = hits.iter().map(|hit| hit.payload.id).collect();
    assert_eq!(ids, [1, 3]);
    assert!((hits[0].score - hits[1].score).abs() < 1e-6);
}

#[test]
fn buffered_search_matches_plain_search() {
    let corpus = three_docs();
    let mut scratch = Scratch::new();
    let mut lexical = LexicalScratch::new();
    let mut hits = Vec::new();
    let expected = corpus.search(Query::new("hello fox"), usize::MAX).unwrap();

    corpus
        .search_into(
            Query::new("hello fox"),
            usize::MAX,
            &mut scratch,
            &mut lexical,
            &mut hits,
        )
        .unwrap();

    let got: Vec<_> = hits
        .iter()
        .map(|hit| (hit.index, hit.score, hit.payload.id))
        .collect();
    let want: Vec<_> = expected
        .iter()
        .map(|hit| (hit.index, hit.score, hit.payload.id))
        .collect();
    assert_eq!(got, want);

    corpus
        .search_into(
            Query::new("world"),
            2,
            &mut scratch,
            &mut lexical,
            &mut hits,
        )
        .unwrap();
    assert!(hits.iter().map(|hit| hit.payload.id).eq([3, 2]));
}

#[derive(Debug, PartialEq)]
struct Manual {
    id: u32,
    revision: u8,
    error: u16,
}

/// "hello" scores 1.0, "fox" about 0.707, and "world" 0.0 against "hello".
fn manuals() -> Corpus<Manual> {
    let mut corpus = Corpus::new(Embedder::new(TINY_2D));
    corpus.insert(
        "hello",
        Manual {
            id: 1,
            revision: 2,
            error: 7,
        },
    );
    corpus.insert(
        "fox",
        Manual {
            id: 2,
            revision: 1,
            error: 9,
        },
    );
    corpus.insert(
        "world",
        Manual {
            id: 3,
            revision: 1,
            error: 7,
        },
    );
    corpus
}

fn ids(hits: &[TextHit<'_, Manual>]) -> Vec<u32> {
    hits.iter().map(|hit| hit.payload.id).collect()
}

#[test]
fn filter_keeps_an_eligible_passage_below_closer_ones() {
    let corpus = manuals();
    let (revision, error) = (1, 7);

    let query = Query::new("hello").filter(|m: &Manual| m.revision == revision && m.error == error);
    let hits = corpus.search(query, 1).unwrap();

    assert_eq!(ids(&hits), [3]);
    assert_eq!(hits[0].score, 0.0);
    let all = corpus
        .search(
            Query::new("hello").filter(|m: &Manual| m.revision == 1),
            usize::MAX,
        )
        .unwrap();
    assert_eq!(ids(&all), [2, 3]);
}

#[test]
fn filter_without_eligible_passages_returns_no_hits() {
    let corpus = manuals();
    let none = |m: &Manual| m.revision == 3;

    assert!(
        corpus
            .search(Query::new("hello").filter(none), 3)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn hint_ranks_matching_passages_first() {
    let corpus = manuals();

    let top_two = corpus
        .search(Query::new("hello").hint(|m: &Manual| m.error == 7), 2)
        .unwrap();
    assert_eq!(ids(&top_two), [1, 3]);
    let all = corpus
        .search(Query::new("hello").hint(|m: &Manual| m.error == 9), 3)
        .unwrap();
    assert_eq!(ids(&all), [2, 1, 3]);
    assert!((all[0].score - core::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
}

#[test]
fn hint_cannot_widen_a_strict_filter() {
    let corpus = manuals();

    let query = Query::new("hello")
        .filter(|m: &Manual| m.revision == 1)
        .hint(|m: &Manual| m.revision == 2);

    assert_eq!(ids(&corpus.search(query, 3).unwrap()), [2, 3]);
}

#[test]
fn hint_samples_changing_state_once_per_eligible_entry() {
    let mut corpus = manuals();
    corpus.insert(
        "hello",
        Manual {
            id: 4,
            revision: 1,
            error: 7,
        },
    );
    let error = Cell::new(0);
    let calls = Cell::new(0);
    let query = Query::new("hello")
        .filter(|m: &Manual| m.revision == 1)
        .hint(|m: &Manual| {
            calls.set(calls.get() + 1);
            m.error == error.replace(7)
        });

    assert_eq!(ids(&corpus.search(query, 2).unwrap()), [4, 3]);
    assert_eq!(calls.get(), 3);
}

#[test]
fn latest_filter_and_hint_apply_in_either_order_across_a_tie() {
    let mut corpus = manuals();
    for id in [4, 5] {
        corpus.insert(
            "world",
            Manual {
                id,
                revision: 1,
                error: 7,
            },
        );
    }
    let eligible = |m: &Manual| m.revision == 1;
    let preferred = |m: &Manual| m.error == 7;
    let filter_first = Query::new("hello")
        .filter(eligible)
        .hint(|m: &Manual| m.error == 9)
        .hint(preferred);
    let hint_first = Query::new("hello")
        .hint(preferred)
        .filter(|m: &Manual| m.revision == 2)
        .filter(eligible);

    for query in [filter_first, hint_first] {
        assert_eq!(ids(&corpus.search(query, 2).unwrap()), [3, 4]);
    }
}
