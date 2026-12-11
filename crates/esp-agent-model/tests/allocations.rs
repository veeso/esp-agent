//! Checks the allocation contracts of the reusable-buffer paths of the model.

#[path = "support/allocation_counter.rs"]
mod allocation_counter;

use allocation_counter::allocations_during;
use esp_agent_model::{Embedder, Model, Scratch, model};

static TINY_2D: Model = model!("tests/fixtures/tiny-2d");
#[cfg(feature = "int8")]
static TINY_3D_INT8: Model = model!("tests/fixtures/tiny-3d", encoding = "int8-row");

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

/// Counts the allocations of an `embed_with` call after a first call warmed the scratch.
fn warm_embed_allocations(model: Model) -> usize {
    let embedder = Embedder::new(model);
    let mut scratch = Scratch::new();
    let mut out = vec![0.0f32; model.dim()];
    embedder.embed_with("hello world fox dog", &mut scratch, &mut out);

    allocations_during(|| {
        embedder.embed_with("fox hello", &mut scratch, &mut out);
    })
}

#[test]
fn embed_with_a_warm_scratch_does_not_allocate() {
    assert_eq!(warm_embed_allocations(TINY_2D), 0);
    #[cfg(feature = "int8")]
    assert_eq!(warm_embed_allocations(TINY_3D_INT8), 0);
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
