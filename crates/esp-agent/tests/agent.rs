//! Checks the factory without any optional feature: its settings and its heap use.

use std::hint::black_box;

use esp_agent::model::Embedder;
use esp_agent::{Agent, EmbedderConfig, Model, model};

#[path = "../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;

use allocation_counter::allocations_during;

/// `hello` is `[1, 0]`, `world` is `[0, 1]`, and `fox` is `[1, 1]`.
static TINY: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
static AGENT: Agent = Agent::new(TINY);

/// Keeps one token and does not normalize, so results differ from the default settings.
fn custom_config() -> EmbedderConfig {
    let mut config = EmbedderConfig::default();
    config.max_length = 1;
    config.normalize = false;
    config
}

#[test]
fn agent_uses_the_settings_it_was_given() {
    let config = custom_config();
    for agent in [
        Agent::with_config(TINY, config),
        Agent::from(Embedder::with_config(TINY, config)),
    ] {
        assert_eq!(agent.embedder().config(), &config);
        assert_eq!(agent.model().fingerprint(), TINY.fingerprint());
        assert_eq!(agent.embed("fox hello"), [1.0, 1.0]);
        assert_eq!(agent.similarity("hello fox", "hello"), 1.0);
    }
    assert_eq!(AGENT.embedder().config(), &EmbedderConfig::default());
    assert!(AGENT.similarity("hello fox", "hello") < 1.0);
}

#[test]
fn construction_allocates_nothing() {
    let config = custom_config();
    let allocations = allocations_during(|| {
        black_box(Agent::new(TINY));
        black_box(Agent::with_config(TINY, config));
        black_box(Agent::from(Embedder::new(TINY)));
    });
    assert_eq!(allocations, 0);
}
