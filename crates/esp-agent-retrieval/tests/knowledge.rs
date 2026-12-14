//! Checks the store side of a knowledge base through a real model folder.

use esp_agent_model::{Embedder, Model, model};
use esp_agent_retrieval::{Knowledge, LexicalConfig};

static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

#[test]
fn extend_inserts_every_text() {
    let mut knowledge = Knowledge::new(Embedder::new(TINY_2D));
    knowledge.extend([("hello", 'a'), ("fox", 'b')]);

    assert_eq!(knowledge.len(), 2);
    assert!(!knowledge.is_empty());
    assert_eq!(knowledge.index().dim(), 2);
}

#[test]
fn text_returns_the_original_text() {
    let mut knowledge = Knowledge::new(Embedder::new(TINY_2D));
    knowledge.insert("hello", ());
    knowledge.insert("fox", ());

    assert_eq!(knowledge.text(0), Some("hello"));
    assert_eq!(knowledge.text(knowledge.len()), None);
}

#[test]
fn with_capacity_starts_empty() {
    let knowledge = Knowledge::<()>::with_capacity(Embedder::new(TINY_2D), 4);

    assert_eq!(knowledge.len(), 0);
    assert!(knowledge.is_empty());
}

#[test]
fn stores_have_no_lexical_index_by_default() {
    let knowledge = Knowledge::<()>::new(Embedder::new(TINY_2D));
    assert!(knowledge.lexical_index().is_none());
}

#[test]
fn with_lexical_index_indexes_texts_already_stored() {
    let mut knowledge = Knowledge::new(Embedder::new(TINY_2D));
    knowledge.insert("hello E42", 'a');
    let mut knowledge = knowledge.with_lexical_index(LexicalConfig::default());
    knowledge.extend([("fox E43", 'b'), ("world E42", 'c')]);

    let lexical = knowledge.lexical_index().unwrap();
    assert_eq!(lexical.len(), knowledge.len());
    assert_eq!(lexical.terms(), 5); // hello, e42, fox, e43, world
    assert_eq!(lexical.config(), LexicalConfig::default());
}
