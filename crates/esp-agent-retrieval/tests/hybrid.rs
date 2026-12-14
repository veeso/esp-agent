//! Checks lexical and hybrid search through a real model folder.

use std::cell::RefCell;

use esp_agent_model::{Embedder, Model, model};
use esp_agent_retrieval::{
    Agent, Component, FusionConfig, Knowledge, LexicalConfig, SearchError, SearchQuery,
    SearchStrategy, TextHit,
};

static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

const WEIGHTED: SearchStrategy = SearchStrategy::Hybrid(FusionConfig::Weighted {
    semantic_weight: 0.7,
});
const RRF: SearchStrategy = SearchStrategy::Hybrid(FusionConfig::ReciprocalRank { k: 60 });

#[derive(Debug, PartialEq)]
struct Passage {
    code: u16,
    revision: u8,
}

/// E43 first, so a semantic tie between the codes favors the wrong one.
fn codes() -> Knowledge<Passage> {
    let mut knowledge =
        Knowledge::new(Embedder::new(TINY_2D)).with_lexical_index(LexicalConfig::default());
    knowledge.insert(
        "hello E43",
        Passage {
            code: 43,
            revision: 1,
        },
    );
    knowledge.insert(
        "hello E42",
        Passage {
            code: 42,
            revision: 1,
        },
    );
    knowledge.insert(
        "hello E41",
        Passage {
            code: 41,
            revision: 2,
        },
    );
    knowledge.insert(
        "fox",
        Passage {
            code: 0,
            revision: 1,
        },
    );
    knowledge
}

fn codes_of(hits: &[TextHit<'_, Passage>]) -> Vec<u16> {
    hits.iter().map(|hit| hit.payload.code).collect()
}

#[test]
fn hybrid_ranks_the_named_code_above_conflicting_codes() {
    let knowledge = codes();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    // Every "hello E4x" passage scores 1.0, so semantic search keeps insertion order.
    let semantic = agent.search(SearchQuery::new("hello E42", 2)).unwrap();
    assert_eq!(codes_of(&semantic), [43, 42]);
    // The code alone: no semantic candidate (cosine 0.0), one lexical match.
    for strategy in [WEIGHTED, RRF, SearchStrategy::Lexical] {
        let hits = agent
            .search(SearchQuery::new("E42", 2).with_strategy(strategy))
            .unwrap();
        assert_eq!(codes_of(&hits), [42], "{strategy:?}");
    }
    // With a shared word, the normalized lexical score separates the semantic tie.
    let hits = agent
        .search(SearchQuery::new("hello E42", 2).with_strategy(WEIGHTED))
        .unwrap();
    assert_eq!(hits[0].payload.code, 42);
}

#[test]
fn paraphrase_without_shared_words_keeps_semantic_candidates() {
    let knowledge = codes();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    // No passage contains "world"; only "fox" is close in meaning.
    let hits = agent
        .search(SearchQuery::new("world", 4).with_strategy(WEIGHTED))
        .unwrap();
    assert_eq!(codes_of(&hits), [0]);
    assert!(hits[0].lexical.is_none());
    assert_eq!(hits[0].semantic.map(|c| c.rank), Some(1));
    let lexical = agent
        .search(SearchQuery::new("world", 4).with_strategy(SearchStrategy::Lexical))
        .unwrap();
    assert!(lexical.is_empty());
}

#[test]
fn neither_branch_returns_filtered_entries() {
    let knowledge = codes();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    for strategy in [WEIGHTED, RRF, SearchStrategy::Lexical] {
        let hits = agent
            .search(
                SearchQuery::new("hello E42", 4)
                    .with_strategy(strategy)
                    .filter(|p: &Passage| p.code != 42),
            )
            .unwrap();
        assert!(
            hits.iter().all(|hit| hit.payload.code != 42),
            "{strategy:?}"
        );
        let none = agent
            .search(
                SearchQuery::new("hello E42", 4)
                    .with_strategy(strategy)
                    .filter(|p: &Passage| p.revision == 9),
            )
            .unwrap();
        assert!(none.is_empty(), "{strategy:?}");
    }
}

#[test]
fn hint_ranks_first_without_widening_the_filter() {
    let mut knowledge =
        Knowledge::new(Embedder::new(TINY_2D)).with_lexical_index(LexicalConfig { candidates: 2 });
    for (code, revision) in [(41, 2), (43, 1), (42, 1), (40, 1)] {
        knowledge.insert(&format!("hello E{code}"), Passage { code, revision });
    }
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    for strategy in [SearchStrategy::Lexical, WEIGHTED, RRF] {
        // Count calls by code, from E40 (beyond the cutoff) to E43.
        let filters = RefCell::new([0; 4]);
        let hints = RefCell::new([0; 4]);
        let query = |top_k| {
            SearchQuery::new("hello E41", top_k)
                .with_strategy(strategy)
                .filter(|p: &Passage| {
                    filters.borrow_mut()[usize::from(p.code - 40)] += 1;
                    p.revision == 1
                })
        };
        let plain = agent.search(query(2)).unwrap();
        assert_eq!(codes_of(&plain), [43, 42], "{strategy:?}");
        assert_eq!(filters.take(), [1; 4], "{strategy:?}");
        // Hint the second hit, the excluded best match and an entry beyond both cutoffs.
        let hinted = |top_k| {
            query(top_k).hint(|p: &Passage| {
                hints.borrow_mut()[usize::from(p.code - 40)] += 1;
                p.code != 43
            })
        };
        assert!(agent.search(hinted(0)).unwrap().is_empty(), "{strategy:?}");
        assert_eq!(filters.take(), [0; 4], "{strategy:?}");
        assert_eq!(hints.take(), [0; 4], "{strategy:?}");
        let hits = agent.search(hinted(2)).unwrap();
        assert_eq!(filters.take(), [1; 4], "{strategy:?}");
        assert_eq!(hints.take(), [1, 0, 1, 1], "{strategy:?}");
        assert_eq!(codes_of(&hits), [42, 43], "{strategy:?}");
        assert_eq!(hits[0], plain[1]);
        assert_eq!(hits[1], plain[0]);
        assert_eq!(hits[0].lexical.unwrap().rank, 2);
        if strategy != SearchStrategy::Lexical {
            assert_eq!(hits[0].semantic.unwrap().rank, 2);
        }
    }
}

fn two_codes(candidates: usize) -> Knowledge<i32> {
    let mut knowledge =
        Knowledge::new(Embedder::new(TINY_2D)).with_lexical_index(LexicalConfig { candidates });
    knowledge.extend([("hello E43", 43), ("hello E42", 42)]);
    knowledge
}

#[test]
fn weighted_fusion_uses_candidates_beyond_top_k() {
    for (candidates, code, semantic, lexical) in [(1, 43, 1, None), (2, 42, 2, Some(1))] {
        let knowledge = two_codes(candidates);
        let agent = Agent::new(TINY_2D, &knowledge).unwrap();
        let hits = agent
            .search(SearchQuery::new("hello E42", 1).with_strategy(WEIGHTED))
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(*hits[0].payload, code, "candidates={candidates}");
        assert_eq!(hits[0].semantic.unwrap().rank, semantic);
        assert_eq!(hits[0].lexical.map(|c| c.rank), lexical);
    }
}

#[test]
fn disjoint_pools_report_only_the_selected_branch() {
    let knowledge = two_codes(1);
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    // Both codes match "hello", but only E42 makes the lexical cutoff.
    for (strategy, code, semantic, lexical, score) in [
        (RRF, 43, Some(1), None, 1.0 / 61.0),
        (RRF, 42, None, Some(1), 1.0 / 61.0),
        (WEIGHTED, 43, Some(1), None, 0.7),
        (WEIGHTED, 42, None, Some(1), 0.3),
    ] {
        let hits = agent
            .search(
                SearchQuery::new("hello E42", 1)
                    .with_strategy(strategy)
                    .hint(|id: &i32| *id == code),
            )
            .unwrap();
        assert_eq!(*hits[0].payload, code);
        assert_eq!(hits[0].semantic.map(|c| c.rank), semantic);
        assert_eq!(hits[0].lexical.map(|c| c.rank), lexical);
        assert!((hits[0].score - score).abs() < 1e-6, "{strategy:?} E{code}");
    }
}

#[test]
fn reciprocal_rank_fusion_sums_reciprocal_ranks() {
    let knowledge = codes();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    // E43 ranks 1st semantically (insertion order) and 2nd lexically; E42 the reverse.
    // Their reciprocal ranks sum to the same score, so insertion order decides.
    for (k, expected) in [
        (0, 1.5),
        (60, 1.0 / 61.0 + 1.0 / 62.0),
        (usize::MAX, 2.0 / usize::MAX as f32),
    ] {
        let strategy = SearchStrategy::Hybrid(FusionConfig::ReciprocalRank { k });
        let hits = agent
            .search(SearchQuery::new("hello E42", 2).with_strategy(strategy))
            .unwrap();
        assert_eq!(codes_of(&hits), [43, 42], "k={k}");
        let ranks = |hit: &TextHit<'_, Passage>| {
            (hit.semantic.map(|c| c.rank), hit.lexical.map(|c| c.rank))
        };
        assert_eq!(ranks(&hits[0]), (Some(1), Some(2)));
        assert_eq!(ranks(&hits[1]), (Some(2), Some(1)));
        for hit in &hits {
            assert!(hit.score.is_finite(), "k={k}");
            assert_eq!(hit.score, expected, "k={k}");
        }
    }
}

#[test]
fn weighted_fusion_normalizes_the_lexical_score() {
    let knowledge = codes();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let query = || SearchQuery::new("hello E42", 2).with_strategy(WEIGHTED);
    let hits = agent.search(query()).unwrap();
    let mut buffered = Vec::new();
    agent.search(query().context_hits(&mut buffered)).unwrap();
    assert_eq!(codes_of(&hits), [42, 43]);
    assert_eq!(buffered.len(), hits.len());

    // Both passages have two terms, each occurring once. The average length is 7/4.
    // Three of four passages contain "hello" and one contains "E42".
    let scale = 2.2 / (1.0 + 1.2 * (0.25 + 0.75 * 2.0 / 1.75));
    let hello = (5.0_f32 / 3.5).ln() * scale;
    let best = hello + (5.0_f32 / 1.5).ln() * scale;
    for (i, bm25) in [best, hello].into_iter().enumerate() {
        let hit = &hits[i];
        assert_eq!(buffered[i].lexical, hit.lexical);
        assert!((hit.lexical.unwrap().score - bm25).abs() < 1e-6);
        assert!((hit.semantic.unwrap().score - 1.0).abs() < 1e-6);
        assert!((hit.score - (0.7 + 0.3 * bm25 / best)).abs() < 1e-6);
    }
}

#[test]
fn weights_at_the_bounds_follow_one_branch() {
    let knowledge = codes();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let only = |w: f32| SearchStrategy::Hybrid(FusionConfig::Weighted { semantic_weight: w });
    let lexical = agent
        .search(SearchQuery::new("hello E42", 1).with_strategy(only(0.0)))
        .unwrap();
    assert_eq!(lexical[0].payload.code, 42);
    let semantic = agent
        .search(SearchQuery::new("hello E42", 1).with_strategy(only(1.0)))
        .unwrap();
    assert_eq!(semantic[0].payload.code, 43);
}

#[test]
fn invalid_weights_are_rejected_before_searching() {
    let knowledge = codes();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    for w in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
        let strategy = SearchStrategy::Hybrid(FusionConfig::Weighted { semantic_weight: w });
        assert_eq!(
            agent.search(SearchQuery::new("hello", 0).with_strategy(strategy)),
            Err(SearchError::InvalidWeight),
            "{w}"
        );
    }
}

#[test]
fn lexical_strategies_need_a_lexical_index() {
    let mut knowledge = Knowledge::new(Embedder::new(TINY_2D));
    knowledge.insert("hello E42", ());
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    for strategy in [SearchStrategy::Lexical, WEIGHTED, RRF] {
        assert_eq!(
            agent.search(SearchQuery::new("E42", 1).with_strategy(strategy)),
            Err(SearchError::MissingLexicalIndex)
        );
    }
    assert_eq!(agent.search(SearchQuery::new("E42", 1)).unwrap().len(), 1);
}

#[test]
fn semantic_strategy_reports_no_components() {
    let knowledge = codes();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let plain = agent.search(SearchQuery::new("hello E42", 4)).unwrap();
    let explicit = agent
        .search(SearchQuery::new("hello E42", 4).with_strategy(SearchStrategy::Semantic))
        .unwrap();
    assert_eq!(plain, explicit);
    assert!(
        plain
            .iter()
            .all(|hit| hit.semantic.is_none() && hit.lexical.is_none())
    );
}

#[test]
fn hybrid_ties_keep_insertion_order_and_repeat_exactly() {
    let mut knowledge =
        Knowledge::new(Embedder::new(TINY_2D)).with_lexical_index(LexicalConfig::default());
    knowledge.extend([("hello E42", 0_u8), ("hello E42", 1), ("hello E42", 2)]);
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let first = agent
        .search(SearchQuery::new("hello E42", 3).with_strategy(RRF))
        .unwrap();
    assert!(first.iter().map(|hit| hit.index).eq([0, 1, 2]));
    assert_eq!(
        first[1].semantic,
        Some(Component {
            rank: 2,
            score: first[1].semantic.unwrap().score
        })
    );
    for _ in 0..3 {
        assert_eq!(
            agent
                .search(SearchQuery::new("hello E42", 3).with_strategy(RRF))
                .unwrap(),
            first
        );
    }
}

#[test]
fn pool_widens_to_top_k() {
    let mut knowledge =
        Knowledge::new(Embedder::new(TINY_2D)).with_lexical_index(LexicalConfig { candidates: 1 });
    knowledge.extend((0..5).map(|id| ("hello E42", id)));
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let hits = agent
        .search(SearchQuery::new("hello E42", 4).with_strategy(RRF))
        .unwrap();
    assert_eq!(hits.len(), 4);
    assert!(
        hits.iter()
            .all(|hit| hit.semantic.is_some() && hit.lexical.is_some())
    );
}
