//! Checks that a model packed by `esp-agent-pack` loads at run time and behaves like the
//! same model embedded with `model!`.

use std::path::Path;

use esp_agent_model::{Embedder, Model, model};
use esp_agent_retrieval::{Agent, AgentError, Knowledge, SearchQuery};

static EMBEDDED: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

fn packed() -> Vec<u8> {
    esp_agent_pack::pack(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../esp-agent-model/tests/fixtures/tiny-2d"
    )))
    .unwrap()
}

#[test]
fn packed_model_matches_the_embedded_model() {
    let loaded = Model::from_bytes(packed().leak()).unwrap();
    assert_eq!(
        (loaded.dim(), loaded.vocab_size()),
        (EMBEDDED.dim(), EMBEDDED.vocab_size())
    );
    for text in ["hello", "hello hotdog", "unknown words only", ""] {
        assert_eq!(
            Embedder::new(loaded).embed(text),
            Embedder::new(EMBEDDED).embed(text),
            "{text}"
        );
    }
    assert_eq!(
        Embedder::new(loaded)
            .tokenizer()
            .encode_with_unk("hello hotdog"),
        [1, 4]
    );
}

#[test]
fn packed_model_loads_from_an_erased_partition() {
    let mut partition = packed();
    partition.resize(partition.len() + 4096, 0xFF);
    let loaded = Model::from_bytes(partition.leak()).unwrap();

    let mut knowledge = Knowledge::new(Embedder::new(loaded));
    knowledge.insert("hello", 1);
    knowledge.insert("world", 2);
    let agent = Agent::new(loaded, &knowledge).unwrap();
    let hits = agent.search(SearchQuery::new("hello", 1)).unwrap();
    assert_eq!(*hits[0].payload, 1);
    assert!(matches!(
        Agent::new(EMBEDDED, &knowledge),
        Err(AgentError::ModelMismatch)
    ));
}

#[test]
fn packed_model_reads_unaligned_bytes() {
    let image = packed();
    let mut shifted = vec![0u8; image.len() + 1];
    shifted[1..].copy_from_slice(&image);
    let shifted: &'static [u8] = shifted.leak();
    let loaded = Model::from_bytes(&shifted[1..]).unwrap();
    assert_eq!(
        Embedder::new(loaded).embed("hello hotdog"),
        Embedder::new(EMBEDDED).embed("hello hotdog")
    );
}
