//! Checks classification and routing through a real model folder.

use core::f32::consts::FRAC_1_SQRT_2;

use esp_agent_classifier::{
    ClassifiedResult, ClassifierError, ClassifierLimits, SemanticClassifier,
};
use esp_agent_model::{Embedder, Model, model};

/// `hello` is `[1, 0]`, `world` is `[0, 1]`, `fox` is `[1, 1]`, and `hotdog` is `[0, 0]`.
static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

fn labels<K: Copy>(results: &[ClassifiedResult<K>]) -> Vec<K> {
    results.iter().map(|result| result.label).collect()
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "score was {actual}, expected {expected}"
    );
}

#[test]
fn known_paraphrase_ranks_its_label_first_with_its_score() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier.add_examples("greeting", &["hello"]).unwrap();
    classifier.add_examples("place", &["world"]).unwrap();

    let ranked = classifier.classify("hello fox", 2);

    assert_eq!(labels(&ranked), ["greeting", "place"]);
    assert_close(ranked[0].score, 2.0 / 5f32.sqrt());
    assert_close(ranked[1].score, 1.0 / 5f32.sqrt());
}

#[test]
fn labels_score_by_their_best_example_and_appear_once() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier.add_examples("a", &["world"]).unwrap();
    classifier.add_examples("b", &["fox"]).unwrap();
    classifier.add_examples("a", &["hello"]).unwrap();

    let ranked = classifier.classify("hello", usize::MAX);

    // Averaging the examples of `a` would score it 0.5 and rank it below `b`.
    assert_eq!(labels(&ranked), ["a", "b"]);
    assert_close(ranked[0].score, 1.0);
    assert_close(ranked[1].score, FRAC_1_SQRT_2);
    assert_eq!(labels(&classifier.classify("hello", 1)), ["a"]);
}

#[test]
fn negative_scores_rank_the_closer_label_first() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier
        .add_prototype("opposite", TINY_2D.fingerprint(), &[-1.0, 0.0])
        .unwrap();
    classifier
        .add_prototype("diagonal", TINY_2D.fingerprint(), &[-1.0, 1.0])
        .unwrap();

    let ranked = classifier.classify("hello", 2);

    assert_eq!(labels(&ranked), ["diagonal", "opposite"]);
    assert_close(ranked[0].score, -FRAC_1_SQRT_2);
    assert_close(ranked[1].score, -1.0);
    assert_eq!(labels(&classifier.classify("hello", 1)), ["diagonal"]);
}

#[test]
fn tied_labels_keep_the_order_they_were_first_added() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier.add_examples("zulu", &["hello"]).unwrap();
    classifier
        .add_examples("alpha", &["hello", "world"])
        .unwrap();
    classifier.add_examples("mike", &["world"]).unwrap();

    for _ in 0..2 {
        assert_eq!(
            labels(&classifier.classify("hello", 3)),
            ["zulu", "alpha", "mike"]
        );
    }
    let unknown = classifier.classify("hotdog", 3);
    assert_eq!(labels(&unknown), ["zulu", "alpha", "mike"]);
    assert!(unknown.iter().all(|result| result.score == 0.0));
}

#[test]
fn empty_label_sets_and_zero_k_return_no_results() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::<&str>::new(&embedder);
    assert!(classifier.classify("hello", 3).is_empty());

    classifier.add_examples("silent", &[]).unwrap();
    assert!(classifier.classify("hello", 3).is_empty());

    classifier.add_examples("greeting", &["hello"]).unwrap();
    assert!(classifier.classify("hello", 0).is_empty());
    assert_eq!(
        labels(&classifier.classify("hello", usize::MAX)),
        ["greeting"]
    );
}

#[test]
fn similarity_compares_two_texts_through_the_model() {
    let embedder = Embedder::new(TINY_2D);
    let classifier = SemanticClassifier::<&str>::new(&embedder);

    assert_eq!(classifier.similarity("fox", "fox"), 1.0);
    assert_close(classifier.similarity("hello", "fox"), FRAC_1_SQRT_2);
    assert_close(classifier.similarity("hello", "world"), 0.0);
    assert_eq!(classifier.similarity("hotdog", "hello"), 0.0);
}

#[test]
fn extreme_finite_prototypes_rank_by_direction() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier
        .add_prototype("perpendicular", TINY_2D.fingerprint(), &[0.0, 1.0])
        .unwrap();
    classifier
        .add_prototype("parallel", TINY_2D.fingerprint(), &[f32::MAX, 0.0])
        .unwrap();
    let ranked = classifier.classify("hello", 2);
    assert_eq!(labels(&ranked), ["parallel", "perpendicular"]);
    assert_eq!(ranked[0].score, 1.0);
}

#[test]
fn prototypes_of_another_model_are_refused_first() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    let fingerprint = TINY_2D.fingerprint();
    for foreign in [fingerprint - 1, fingerprint + 1] {
        let err = classifier
            .add_prototype("a", foreign, &[1.0, 0.0])
            .unwrap_err();
        assert_eq!(err, ClassifierError::ModelMismatch);
        let message = err.to_string();
        assert!(message.contains("another model"), "{message}");
        // The model check comes before the length check.
        assert_eq!(
            classifier.add_prototype("a", foreign, &[1.0, 0.0, 0.0]),
            Err(ClassifierError::ModelMismatch)
        );
    }
    assert!(classifier.classify("hello", 1).is_empty());
}

#[test]
fn prototypes_must_match_the_model_dimension_and_be_finite() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    assert_eq!(
        classifier.add_prototype("a", TINY_2D.fingerprint(), &[1.0, 0.0, 0.0]),
        Err(ClassifierError::DimensionMismatch)
    );
    assert_eq!(
        classifier.add_prototype("a", TINY_2D.fingerprint(), &[]),
        Err(ClassifierError::DimensionMismatch)
    );
    assert_eq!(
        classifier.add_prototype("a", TINY_2D.fingerprint(), &[f32::NAN, 0.0]),
        Err(ClassifierError::NonFiniteVector)
    );
    assert_eq!(
        classifier.add_prototype("a", TINY_2D.fingerprint(), &[f32::INFINITY, 0.0]),
        Err(ClassifierError::NonFiniteVector)
    );
    assert!(classifier.classify("world", 3).is_empty());

    classifier
        .add_prototype("place", TINY_2D.fingerprint(), &[0.0, 2.0])
        .unwrap();
    classifier.add_examples("greeting", &["hello"]).unwrap();
    let ranked = classifier.classify("world", 2);

    assert_eq!(labels(&ranked), ["place", "greeting"]);
    assert_close(ranked[0].score, 1.0);
}

#[test]
fn limits_refuse_labels_and_examples_without_changing_the_classifier() {
    assert_eq!(
        ClassifierLimits::default(),
        ClassifierLimits {
            max_labels: 16,
            max_examples: 64
        }
    );
    let embedder = Embedder::new(TINY_2D);
    let limits = ClassifierLimits {
        max_labels: 1,
        max_examples: 2,
    };
    let mut classifier = SemanticClassifier::with_limits(&embedder, limits);
    classifier.add_examples("a", &["hello"]).unwrap();

    assert_eq!(
        classifier.add_examples("b", &["world"]),
        Err(ClassifierError::TooManyLabels)
    );
    assert_eq!(
        classifier.add_prototype("b", TINY_2D.fingerprint(), &[0.0, 1.0]),
        Err(ClassifierError::TooManyLabels)
    );
    assert_eq!(
        classifier.add_examples("a", &["world", "fox"]),
        Err(ClassifierError::TooManyExamples)
    );
    // Storing `world` from the refused batch would score 1.0 here.
    let ranked = classifier.classify("world", 2);
    assert_eq!(labels(&ranked), ["a"]);
    assert_close(ranked[0].score, 0.0);

    classifier.add_examples("a", &["world"]).unwrap();
    assert_eq!(
        classifier.add_prototype("a", TINY_2D.fingerprint(), &[1.0, 1.0]),
        Err(ClassifierError::TooManyExamples)
    );
    assert_close(classifier.classify("world", 1)[0].score, 1.0);
}
