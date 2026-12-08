//! Checks the allocation contracts of the search paths.

#[path = "../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;

use allocation_counter::allocations_during;
use esp_agent_model::{Embedder, Model, Scratch, model};
use esp_agent_retrieval::{Agent, Index, Knowledge};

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

#[test]
fn agent_search_with_a_warm_scratch_does_not_allocate() {
    let mut knowledge = Knowledge::with_capacity(Embedder::new(TINY_2D), 3);
    knowledge.extend([("hello", ()), ("world", ()), ("dog", ())]);
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let mut scratch = Scratch::new();
    let mut hits = Vec::with_capacity(3);
    agent.search_with("hello world fox dog", 3, &mut scratch, &mut hits);

    let allocations = allocations_during(|| {
        agent.search_with("fox dog", 3, &mut scratch, &mut hits);
    });

    assert_eq!(allocations, 0);
    assert_eq!(hits.len(), 3);
}

#[test]
fn repeated_unicode_embedding_and_search_do_not_allocate() {
    let embedder = Embedder::new(TINY_2D);
    let expected = embedder.embed("hello");
    let mut knowledge = Knowledge::new(embedder);
    knowledge.insert("hello", ());
    let agent = Agent::new(TINY_2D, &knowledge).unwrap();
    let mut out = [0.0; 2];
    let mut hits = Vec::with_capacity(1);
    let mut scratch = Scratch::new();
    let text = "hel\u{0301}\u{0301}\u{0301}\u{0301}lo \u{302e}\u{1b44}";
    agent.search_with(text, 1, &mut scratch, &mut hits);

    let allocations = allocations_during(|| {
        for _ in 0..2 {
            knowledge
                .embedder()
                .embed_with(text, &mut scratch, &mut out);
            agent.search_with(text, 1, &mut scratch, &mut hits);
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
