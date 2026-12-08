//! Checks the allocation contracts of the reusable-buffer paths of the model.

#[path = "support/allocation_counter.rs"]
mod allocation_counter;

use allocation_counter::allocations_during;
use esp_agent_model::{Embedder, Model, Scratch, model};

static TINY_2D: Model = model!("tests/fixtures/tiny-2d");

#[test]
fn encode_with_a_warm_scratch_does_not_allocate() {
    let tokenizer = Embedder::new(TINY_2D).tokenizer();
    let mut scratch = Scratch::new();
    tokenizer.encode_with("hello world fox dog", &mut scratch);

    let allocations = allocations_during(|| {
        std::hint::black_box(tokenizer.encode_with("dog hello", &mut scratch));
    });

    assert_eq!(allocations, 0);
}

#[test]
fn embed_with_a_warm_scratch_does_not_allocate() {
    let embedder = Embedder::new(TINY_2D);
    let mut scratch = Scratch::new();
    let mut out = [0.0f32; 2];
    embedder.embed_with("hello world fox dog", &mut scratch, &mut out);

    let allocations = allocations_during(|| {
        embedder.embed_with("fox hello", &mut scratch, &mut out);
    });

    assert_eq!(allocations, 0);
}

#[test]
fn embed_scratch_with_a_warm_scratch_does_not_allocate() {
    let embedder = Embedder::new(TINY_2D);
    let mut scratch = Scratch::new();
    let _ = embedder.embed_scratch("hello world fox dog", &mut scratch);

    let allocations = allocations_during(|| {
        std::hint::black_box(embedder.embed_scratch("fox hello", &mut scratch));
    });

    assert_eq!(allocations, 0);
}
