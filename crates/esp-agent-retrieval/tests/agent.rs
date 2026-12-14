//! Checks that an agent searches a knowledge store through a real model folder.

use std::cell::Cell;

use esp_agent_model::{Embedder, Model, Scratch, model};
use esp_agent_retrieval::{Agent, AgentError, Knowledge, SearchQuery, TextHit};

static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
static TINY_3D: Model = model!("../esp-agent-model/tests/fixtures/tiny-3d");

#[derive(Debug, PartialEq)]
struct Doc {
    id: u32,
}

#[test]
fn agent_is_copy_with_a_non_copy_payload() {
    fn assert_copy<T: Copy>() {}
    assert_copy::<Agent<'static, Doc>>();
}

fn three_docs() -> Knowledge<Doc> {
    let mut knowledge = Knowledge::new(Embedder::new(TINY_2D));
    knowledge.insert(&String::from("hello"), Doc { id: 1 });
    knowledge.insert("fox", Doc { id: 2 });
    knowledge.insert("world", Doc { id: 3 });
    knowledge
}

#[test]
fn agent_returns_closest_texts_first() {
    let knowledge = three_docs();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let hits = agent.search(SearchQuery::new("hello", usize::MAX)).unwrap();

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
    let knowledge = three_docs();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let hits = agent.search(SearchQuery::new("xyz", 2)).unwrap();

    let indices: Vec<usize> = hits.iter().map(|hit| hit.index).collect();
    let scores: Vec<f32> = hits.iter().map(|hit| hit.score).collect();
    assert_eq!(indices, [0, 1]);
    assert_eq!(scores, [0.0, 0.0]);
}

#[test]
fn one_scratch_serves_agents_of_different_dimensions() {
    let mut flat = Knowledge::new(Embedder::new(TINY_2D));
    flat.insert("hello", ());
    let mut deep = Knowledge::new(Embedder::new(TINY_3D));
    deep.insert("hello", ());
    let flat_agent = Agent::new(TINY_2D, &flat).unwrap();
    let deep_agent = Agent::new(TINY_3D, &deep).unwrap();
    let mut scratch = Scratch::new();
    let mut hits = Vec::new();

    for agent in [&flat_agent, &deep_agent, &flat_agent] {
        agent
            .search(
                SearchQuery::new("hello", 1)
                    .scratch(&mut scratch)
                    .context_hits(&mut hits),
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        let score = hits[0].score;
        assert!((score - 1.0).abs() < 1e-6, "score was {score}");
    }
}

#[test]
fn empty_search_results_replace_previous_hits() {
    let knowledge = three_docs();
    let empty = Knowledge::<Doc>::new(Embedder::new(TINY_2D));
    let full_agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let empty_agent = Agent::new(TINY_2D, &empty).unwrap();
    let mut scratch = Scratch::new();
    let mut hits = Vec::new();
    for (next, k) in [(&full_agent, 0), (&empty_agent, 1)] {
        full_agent
            .search(
                SearchQuery::new("hello", 1)
                    .scratch(&mut scratch)
                    .context_hits(&mut hits),
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        next.search(
            SearchQuery::new("hello", k)
                .scratch(&mut scratch)
                .context_hits(&mut hits),
        )
        .unwrap();
        assert!(hits.is_empty());
    }
}

#[test]
fn reused_hits_can_read_text_owned_by_the_store() {
    let knowledge = three_docs();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let mut scratch = Scratch::new();
    let mut hits = Vec::new();
    agent
        .search(
            SearchQuery::new("hello", 1)
                .scratch(&mut scratch)
                .context_hits(&mut hits),
        )
        .unwrap();

    assert_eq!(agent.knowledge().text(hits[0].index), Some("hello"));
    assert_eq!(agent.knowledge().text(agent.knowledge().len()), None);
}

#[test]
fn agent_rejects_a_store_of_another_model() {
    let mut store = Knowledge::new(Embedder::new(TINY_3D));
    store.insert("hello", ());

    let result = Agent::new(TINY_2D, &store);

    assert_eq!(result.err(), Some(AgentError::ModelMismatch));
}

#[test]
fn agent_rejects_an_empty_store_of_another_model() {
    let store = Knowledge::<()>::new(Embedder::new(TINY_3D));

    let result = Agent::new(TINY_2D, &store);

    assert_eq!(result.err(), Some(AgentError::ModelMismatch));
}

#[test]
fn search_over_an_empty_store_returns_no_hits() {
    let store = Knowledge::<()>::new(Embedder::new(TINY_2D));
    let agent = Agent::new(TINY_2D, &store).unwrap();

    assert!(
        agent
            .search(SearchQuery::new("hello", 3))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn hits_outlive_the_agent() {
    let knowledge = three_docs();
    let hits = {
        let agent = Agent::new(TINY_2D, &knowledge).unwrap();
        agent.search(SearchQuery::new("hello", 1)).unwrap()
    };

    assert_eq!(hits[0].text, "hello");
}

#[test]
fn model_mismatch_displays_a_message() {
    assert!(!AgentError::ModelMismatch.to_string().is_empty());
}

#[test]
fn agent_size_is_independent_of_knowledge_payload_size() {
    assert_eq!(
        size_of::<Agent<'static, [u8; 32768]>>(),
        size_of::<Agent<'static, ()>>(),
    );
}

#[test]
fn search_for_zero_results_returns_no_hits() {
    let knowledge = three_docs();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();

    assert!(
        agent
            .search(SearchQuery::new("hello", 0))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn search_keeps_insertion_order_for_equal_nonzero_scores() {
    let mut knowledge = Knowledge::new(Embedder::new(TINY_2D));
    knowledge.insert("hello", Doc { id: 1 });
    knowledge.insert("world", Doc { id: 2 });
    knowledge.insert("hello", Doc { id: 3 });
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();

    let hits = agent.search(SearchQuery::new("hello", 2)).unwrap();

    let ids: Vec<u32> = hits.iter().map(|hit| hit.payload.id).collect();
    assert_eq!(ids, [1, 3]);
    assert!((hits[0].score - hits[1].score).abs() < 1e-6);
}

#[test]
fn buffered_queries_match_plain_search() {
    let knowledge = three_docs();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let mut scratch = Scratch::new();
    let mut hits = Vec::new();
    let expected = agent
        .search(SearchQuery::new("hello fox", usize::MAX))
        .unwrap();

    let scratch_only = agent
        .search(SearchQuery::new("hello fox", usize::MAX).scratch(&mut scratch))
        .unwrap();
    let returned = agent
        .search(
            SearchQuery::new("hello fox", usize::MAX)
                .scratch(&mut scratch)
                .context_hits(&mut hits),
        )
        .unwrap();

    assert_eq!(scratch_only, expected);
    assert!(returned.is_empty());
    let got: Vec<_> = hits
        .iter()
        .map(|hit| (hit.index, hit.score, hit.payload.id))
        .collect();
    let want: Vec<_> = expected
        .iter()
        .map(|hit| (hit.index, hit.score, hit.payload.id))
        .collect();
    assert_eq!(got, want);

    let returned = agent
        .search(SearchQuery::new("world", 2).context_hits(&mut hits))
        .unwrap();
    assert!(returned.is_empty());
    assert!(hits.iter().map(|hit| hit.payload.id).eq([3, 2]));
}

#[derive(Debug, PartialEq)]
struct Manual {
    id: u32,
    revision: u8,
    error: u16,
}

/// "hello" scores 1.0, "fox" about 0.707, and "world" 0.0 against "hello".
fn manuals() -> Knowledge<Manual> {
    let mut knowledge = Knowledge::new(Embedder::new(TINY_2D));
    knowledge.insert(
        "hello",
        Manual {
            id: 1,
            revision: 2,
            error: 7,
        },
    );
    knowledge.insert(
        "fox",
        Manual {
            id: 2,
            revision: 1,
            error: 9,
        },
    );
    knowledge.insert(
        "world",
        Manual {
            id: 3,
            revision: 1,
            error: 7,
        },
    );
    knowledge
}

fn ids(hits: &[TextHit<'_, Manual>]) -> Vec<u32> {
    hits.iter().map(|hit| hit.payload.id).collect()
}

#[test]
fn filter_keeps_an_eligible_passage_below_closer_ones() {
    let knowledge = manuals();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let (revision, error) = (1, 7);

    let query = SearchQuery::new("hello", 1)
        .filter(|m: &Manual| m.revision == revision && m.error == error);
    let hits = agent.search(query).unwrap();

    assert_eq!(ids(&hits), [3]);
    assert_eq!(hits[0].score, 0.0);
    let all = agent
        .search(SearchQuery::new("hello", usize::MAX).filter(|m: &Manual| m.revision == 1))
        .unwrap();
    assert_eq!(ids(&all), [2, 3]);
}

#[test]
fn filter_without_eligible_passages_returns_no_hits() {
    let knowledge = manuals();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let none = |m: &Manual| m.revision == 3;

    assert!(
        agent
            .search(SearchQuery::new("hello", 3).filter(none))
            .unwrap()
            .is_empty()
    );

    let mut scratch = Scratch::new();
    let mut hits = Vec::new();
    agent
        .search(
            SearchQuery::new("hello", 3)
                .scratch(&mut scratch)
                .context_hits(&mut hits),
        )
        .unwrap();
    assert_eq!(hits.len(), 3);
    agent
        .search(
            SearchQuery::new("hello", 3)
                .filter(none)
                .scratch(&mut scratch)
                .context_hits(&mut hits),
        )
        .unwrap();
    assert!(hits.is_empty());
}

#[test]
fn hint_ranks_matching_passages_first() {
    let knowledge = manuals();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();

    let top_two = agent
        .search(SearchQuery::new("hello", 2).hint(|m: &Manual| m.error == 7))
        .unwrap();
    assert_eq!(ids(&top_two), [1, 3]);
    let all = agent
        .search(SearchQuery::new("hello", 3).hint(|m: &Manual| m.error == 9))
        .unwrap();
    assert_eq!(ids(&all), [2, 1, 3]);
    assert!((all[0].score - core::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
}

#[test]
fn hint_cannot_widen_a_strict_filter() {
    let knowledge = manuals();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();

    let query = SearchQuery::new("hello", 3)
        .filter(|m: &Manual| m.revision == 1)
        .hint(|m: &Manual| m.revision == 2);

    assert_eq!(ids(&agent.search(query).unwrap()), [2, 3]);
}

#[test]
fn hint_samples_changing_state_once_per_eligible_entry() {
    let mut knowledge = manuals();
    knowledge.insert(
        "hello",
        Manual {
            id: 4,
            revision: 1,
            error: 7,
        },
    );
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let error = Cell::new(0);
    let calls = Cell::new(0);
    let query = SearchQuery::new("hello", 2)
        .filter(|m: &Manual| m.revision == 1)
        .hint(|m: &Manual| {
            calls.set(calls.get() + 1);
            m.error == error.replace(7)
        });

    assert_eq!(ids(&agent.search(query).unwrap()), [4, 3]);
    assert_eq!(calls.get(), 3);
}

#[test]
fn latest_filter_and_hint_apply_in_either_order_across_a_tie() {
    let mut knowledge = manuals();
    for id in [4, 5] {
        knowledge.insert(
            "world",
            Manual {
                id,
                revision: 1,
                error: 7,
            },
        );
    }
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let eligible = |m: &Manual| m.revision == 1;
    let preferred = |m: &Manual| m.error == 7;
    let filter_first = SearchQuery::new("hello", 2)
        .filter(eligible)
        .hint(|m: &Manual| m.error == 9)
        .hint(preferred);
    let hint_first = SearchQuery::new("hello", 2)
        .hint(preferred)
        .filter(|m: &Manual| m.revision == 2)
        .filter(eligible);

    for query in [filter_first, hint_first] {
        assert_eq!(ids(&agent.search(query).unwrap()), [3, 4]);
    }
}
