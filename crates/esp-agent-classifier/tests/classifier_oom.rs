//! Exercises reservations for whole example batches on populated classifiers.

use esp_agent_classifier::{ClassifierError, ClassifierLimits, SemanticClassifier};
use esp_agent_model::{Embedder, Model, model};
use esp_agent_ranking::{LexicalConfig, Query, Ranking};

#[path = "../../esp-agent-model/tests/support/refusing_allocator.rs"]
mod refusing_allocator;

use refusing_allocator::with_allowance;

static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

#[test]
fn refused_batch_keeps_vectors_labels_ordinals_and_postings() {
    let embedder = Embedder::new(TINY_2D);
    // U+302E survives normalization and exercises the combining-mark buffer reservation.
    let examples = ["", "world \u{302e} hello", "world world"];
    for label in ["first", "second"] {
        let mut finished = false;
        for allowed in 0..100 {
            let mut classifier = SemanticClassifier::new(&embedder)
                .with_lexical_index(LexicalConfig::default())
                .unwrap();
            classifier
                .add_examples("first", &["hello a b c"; 4])
                .unwrap();
            let query = || Query::new("world").with_ranking(Ranking::hybrid(0.7));
            let hello = || Query::new("hello").with_ranking(Ranking::hybrid(0.7));
            let previous_hits = classifier.classify(hello(), 2).unwrap();
            let previous_fingerprint = classifier.lexical_index().unwrap().fingerprint();

            let result = with_allowance(allowed, || classifier.add_examples(label, &examples));
            let postings = classifier.lexical_index().unwrap();
            match result {
                Ok(()) => {
                    assert_eq!((postings.len(), postings.terms()), (7, 5));
                    let hits = classifier.classify(query(), 2).unwrap();
                    assert_eq!(hits[0].label, label);
                    assert_eq!(hits[0].example_index, if label == "first" { 6 } else { 2 });
                    finished = true;
                    break;
                }
                Err(error) => {
                    assert_eq!(error, ClassifierError::OutOfMemory, "allocation {allowed}");
                    assert_eq!((postings.len(), postings.terms()), (4, 4));
                    assert_eq!(postings.fingerprint(), previous_fingerprint);
                    assert_eq!(classifier.classify(hello(), 2).unwrap(), previous_hits);
                    assert!(classifier.classify(query(), 2).unwrap().is_empty());

                    classifier.add_examples(label, &examples).unwrap();
                    let hits = classifier.classify(query(), 2).unwrap();
                    assert_eq!(hits[0].label, label);
                    assert_eq!(hits[0].example_index, if label == "first" { 6 } else { 2 });
                }
            }
        }
        assert!(finished, "the batch never succeeded for {label}");
    }
}

#[test]
fn prototypes_and_text_batches_share_label_ordinals_after_retry() {
    let embedder = Embedder::new(TINY_2D);
    let fingerprint = embedder.model().fingerprint();
    let world = embedder.embed("world");
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier.add_examples("first", &["hello"; 2]).unwrap();
    classifier.add_examples("second", &["hello"]).unwrap();
    classifier
        .add_prototype("first", fingerprint, &embedder.embed("hello"))
        .unwrap();
    let before = classifier.classify(Query::new("world"), 2).unwrap();
    assert_eq!(
        with_allowance(0, || classifier.add_prototype("first", fingerprint, &world)),
        Err(ClassifierError::OutOfMemory)
    );
    assert_eq!(classifier.classify(Query::new("world"), 2).unwrap(), before);

    classifier
        .add_prototype("first", fingerprint, &world)
        .unwrap();
    classifier.add_examples("second", &["world"]).unwrap();
    classifier.add_examples("first", &["fox"]).unwrap();
    let ranked = classifier.classify(Query::new("world"), 2).unwrap();
    assert_eq!((ranked[0].label, ranked[0].example_index), ("first", 3));
    assert_eq!((ranked[1].label, ranked[1].example_index), ("second", 1));
    let ranked = classifier.classify(Query::new("fox"), 2).unwrap();
    assert_eq!((ranked[0].label, ranked[0].example_index), ("first", 4));
}

#[test]
fn indexed_batch_does_not_reallocate_unrelated_postings() {
    let embedder = Embedder::new(TINY_2D);
    let limits = ClassifierLimits {
        max_labels: 2,
        max_examples: 66,
    };
    let mut classifier = SemanticClassifier::with_limits(&embedder, limits)
        .with_lexical_index(LexicalConfig::default())
        .unwrap();
    for code in 0..64 {
        classifier
            .add_examples(0, &[&format!("error e{code}")])
            .unwrap();
    }

    // This batch touches two known terms and introduces one term. Its allocation budget
    // leaves plenty of room to grow those lists, but cannot cover cloning the old index.
    with_allowance(40, || classifier.add_examples(1, &["error e42", "hello"])).unwrap();
    assert_eq!(classifier.lexical_index().unwrap().len(), 66);
}
