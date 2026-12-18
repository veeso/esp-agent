//! Checks the embedder without any optional feature: its settings and its heap use.

use std::hint::black_box;

use esp_agent::{Embedder, EmbedderConfig, Model, model};

#[path = "../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;

use allocation_counter::allocations_during;

/// `hello` is `[1, 0]`, `world` is `[0, 1]`, and `fox` is `[1, 1]`.
static TINY: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
static EMBEDDER: Embedder = Embedder::new(TINY);

/// Keeps one token and does not normalize, so results differ from the default settings.
fn custom_config() -> EmbedderConfig {
    let mut config = EmbedderConfig::default();
    config.max_length = 1;
    config.normalize = false;
    config
}

#[test]
fn embedder_uses_the_settings_it_was_given() {
    let config = custom_config();
    let e = Embedder::with_config(TINY, config);
    assert_eq!(e.config(), &config);
    assert_eq!(e.model().fingerprint(), TINY.fingerprint());
    assert_eq!(e.embed("fox hello"), [1.0, 1.0]);
    assert_eq!(e.similarity("hello fox", "hello"), 1.0);
    assert_eq!(EMBEDDER.config(), &EmbedderConfig::default());
    assert!(EMBEDDER.similarity("hello fox", "hello") < 1.0);
}

#[test]
fn construction_allocates_nothing() {
    let config = custom_config();
    let allocations = allocations_during(|| {
        black_box(Embedder::new(TINY));
        black_box(Embedder::with_config(TINY, config));
    });
    assert_eq!(allocations, 0);
}
