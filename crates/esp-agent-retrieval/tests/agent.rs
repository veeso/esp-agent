//! Checks that an agent searches a knowledge store through a real model folder.

use esp_agent_model::{Embedder, Model, Scratch, model};
use esp_agent_retrieval::{Agent, AgentError, Knowledge};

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
    let hits = agent.search("hello", usize::MAX);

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
    let hits = agent.search("xyz", 2);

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
        agent.search_with("hello", 1, &mut scratch, &mut hits);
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
        full_agent.search_with("hello", 1, &mut scratch, &mut hits);
        assert_eq!(hits.len(), 1);
        next.search_with("hello", k, &mut scratch, &mut hits);
        assert!(hits.is_empty());
    }
}

#[test]
fn reused_hits_can_read_text_owned_by_the_store() {
    let knowledge = three_docs();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let mut scratch = Scratch::new();
    let mut hits = Vec::new();
    agent.search_with("hello", 1, &mut scratch, &mut hits);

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

    assert!(agent.search("hello", 3).is_empty());
}

#[test]
fn hits_outlive_the_agent() {
    let knowledge = three_docs();
    let hits = {
        let agent = Agent::new(TINY_2D, &knowledge).unwrap();
        agent.search("hello", 1)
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

    assert!(agent.search("hello", 0).is_empty());
}

#[test]
fn search_keeps_insertion_order_for_equal_nonzero_scores() {
    let mut knowledge = Knowledge::new(Embedder::new(TINY_2D));
    knowledge.insert("hello", Doc { id: 1 });
    knowledge.insert("world", Doc { id: 2 });
    knowledge.insert("hello", Doc { id: 3 });
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();

    let hits = agent.search("hello", 2);

    let ids: Vec<u32> = hits.iter().map(|hit| hit.payload.id).collect();
    assert_eq!(ids, [1, 3]);
    assert!((hits[0].score - hits[1].score).abs() < 1e-6);
}

#[test]
fn search_with_returns_the_hits_of_search() {
    let knowledge = three_docs();
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let mut scratch = Scratch::new();
    let mut hits = Vec::new();

    agent.search_with("hello fox", usize::MAX, &mut scratch, &mut hits);
    let expected = agent.search("hello fox", usize::MAX);

    let got: Vec<_> = hits
        .iter()
        .map(|hit| (hit.index, hit.score, hit.payload.id))
        .collect();
    let want: Vec<_> = expected
        .iter()
        .map(|hit| (hit.index, hit.score, hit.payload.id))
        .collect();
    assert_eq!(got, want);
}
