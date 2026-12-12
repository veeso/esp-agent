//! Checks the decisions of the classifier through a real model folder.

use core::cell::Cell;
use core::f32::consts::FRAC_1_SQRT_2;

use esp_agent_classifier::{
    ClassifiedResult, Evidence, MatchDecision, MatchPolicy, PolicyError, SemanticClassifier,
    UnknownReason,
};
use esp_agent_model::{Embedder, Model, model};

/// `hello` is `[1, 0]`, `world` is `[0, 1]`, `fox` is `[1, 1]`, and `hotdog` is `[0, 0]`.
static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

/// Like `TINY_2D`, but its word limit admits `hotdog`, a known word whose row is `[0, 0]`.
static ZERO_ROW: Model = model!("tests/fixtures/zero-row");

fn labels<K: Copy>(results: &[ClassifiedResult<K>]) -> Vec<K> {
    results.iter().map(|result| result.label).collect()
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "score was {actual}, expected {expected}"
    );
}

fn unknown<K>(decision: MatchDecision<K>) -> (UnknownReason, Evidence) {
    match decision {
        MatchDecision::Unknown(reason, evidence) => (reason, evidence),
        _ => panic!("expected an unknown decision"),
    }
}

fn greetings(embedder: &Embedder) -> SemanticClassifier<'_, &'static str> {
    let mut classifier = SemanticClassifier::new(embedder);
    classifier.add_examples("greeting", &["hello"]).unwrap();
    classifier.add_examples("animal", &["fox"]).unwrap();
    classifier
}

#[test]
fn empty_input_is_unknown_whatever_the_policy() {
    let embedder = Embedder::new(TINY_2D);
    let loose = MatchPolicy::default()
        .min_similarity(0.0)
        .min_margin(0.0)
        .min_known_token_ratio(0.0);
    for input in ["", "   "] {
        let (reason, evidence) = unknown(greetings(&embedder).decide(input, &loose).unwrap());
        assert_eq!(reason, UnknownReason::EmptyInput, "{input:?}");
        assert_eq!(
            evidence,
            Evidence {
                best_score: None,
                runner_up_margin: None,
                known_token_ratio: 0.0
            }
        );
    }
}

#[test]
fn input_without_known_tokens_is_unknown_whatever_the_policy() {
    let embedder = Embedder::new(TINY_2D);
    let loose = MatchPolicy::default().min_known_token_ratio(0.0);
    let (reason, evidence) = unknown(greetings(&embedder).decide("xyz qqq", &loose).unwrap());
    assert_eq!(reason, UnknownReason::NoKnownTokens);
    assert_eq!(evidence.known_token_ratio, 0.0);
    assert_eq!(evidence.best_score, None);
}

#[test]
fn known_token_ratio_is_inclusive() {
    let embedder = Embedder::new(TINY_2D);
    let classifier = greetings(&embedder);
    let policy = MatchPolicy::default();
    // One known token of three is below the default 0.5.
    let (reason, evidence) = unknown(classifier.decide("hello xyz qqq", &policy).unwrap());
    assert_eq!(reason, UnknownReason::TooFewKnownTokens);
    assert_close(evidence.known_token_ratio, 1.0 / 3.0);
    // One of two meets it exactly.
    let decision = classifier.decide("hello xyz", &policy).unwrap();
    assert_close(decision.evidence().known_token_ratio, 0.5);
    assert!(matches!(
        decision,
        MatchDecision::Matched(
            ClassifiedResult {
                label: "greeting",
                ..
            },
            _
        )
    ));
}

#[test]
fn unknown_tokens_count_toward_the_same_limit_as_raw_ranking() {
    let mut embedder = Embedder::new(TINY_2D);
    embedder.config_mut().max_length = 2;
    let classifier = greetings(&embedder);
    let query = "xyz hello world";
    let ranked = classifier.classify(query, 2);
    let MatchDecision::Matched(result, evidence) =
        classifier.decide(query, &MatchPolicy::default()).unwrap()
    else {
        panic!("expected only hello to contribute to the embedding")
    };
    assert_eq!(result, ranked[0]);
    assert_eq!(result.label, "greeting");
    assert_eq!(
        evidence.runner_up_margin,
        Some(ranked[0].score - ranked[1].score)
    );
    assert_eq!(evidence.known_token_ratio, 0.5);
}

#[test]
fn classifier_without_labels_checks_input_before_reporting_no_candidates() {
    let embedder = Embedder::new(TINY_2D);
    let classifier = SemanticClassifier::<u8>::new(&embedder);
    let policy = MatchPolicy::default();
    for (input, expected_reason, known_token_ratio) in [
        ("   ", UnknownReason::EmptyInput, 0.0),
        ("xyz qqq", UnknownReason::NoKnownTokens, 0.0),
        ("hello xyz qqq", UnknownReason::TooFewKnownTokens, 1.0 / 3.0),
        ("hello", UnknownReason::NoCandidates, 1.0),
    ] {
        let (reason, evidence) = unknown(classifier.decide(input, &policy).unwrap());
        assert_eq!(reason, expected_reason, "{input:?}");
        assert_eq!(
            evidence,
            Evidence {
                best_score: None,
                runner_up_margin: None,
                known_token_ratio
            },
            "{input:?}"
        );
    }
}

#[test]
fn no_label_at_min_similarity_is_unknown_with_its_best_score() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier.add_examples("place", &["world"]).unwrap();
    let (reason, evidence) = unknown(classifier.decide("hello", &MatchPolicy::default()).unwrap());
    assert_eq!(reason, UnknownReason::BelowMinSimilarity);
    assert_eq!(evidence.best_score, Some(0.0));
    // A single label has no runner-up.
    assert_eq!(evidence.runner_up_margin, None);
}

#[test]
fn zero_vector_input_is_below_min_similarity() {
    let embedder = Embedder::new(ZERO_ROW);
    let loose = MatchPolicy::default().min_similarity(0.0).min_margin(0.0);
    let (reason, evidence) = unknown(greetings(&embedder).decide("hotdog", &loose).unwrap());
    assert_eq!(reason, UnknownReason::BelowMinSimilarity);
    assert_eq!(evidence.known_token_ratio, 1.0);
    assert_eq!(evidence.best_score, Some(0.0));
}

#[test]
fn single_viable_label_is_matched_with_the_runner_up_margin() {
    let embedder = Embedder::new(TINY_2D);
    let classifier = greetings(&embedder);
    // Scores are 1.0 and 0.707, so the gap of 0.293 is under the margin of 0.5.
    let strict = MatchPolicy::default().min_similarity(0.75).min_margin(0.5);
    let decision = classifier.decide("hello", &strict).unwrap();
    let MatchDecision::Matched(result, evidence) = decision else {
        panic!("{decision:?}")
    };
    assert_eq!(result.label, "greeting");
    assert_close(result.score, 1.0);
    assert_close(evidence.best_score.unwrap(), 1.0);
    assert_close(evidence.runner_up_margin.unwrap(), 1.0 - FRAC_1_SQRT_2);
    let lower = strict.min_similarity(0.7);
    let MatchDecision::Ambiguous(results, _) = classifier.decide("hello", &lower).unwrap() else {
        panic!("expected ambiguity once both labels are viable")
    };
    assert_eq!(labels(&results), ["greeting", "animal"]);
}

#[test]
fn margin_equal_to_min_margin_is_matched() {
    let embedder = Embedder::new(TINY_2D);
    let classifier = greetings(&embedder);
    let base = MatchPolicy::default().min_similarity(0.5).min_margin(0.0);
    let margin = classifier
        .decide("hello", &base)
        .unwrap()
        .evidence()
        .runner_up_margin
        .unwrap();
    assert!(matches!(
        classifier
            .decide("hello", &base.min_margin(margin))
            .unwrap(),
        MatchDecision::Matched(..)
    ));
    let wider = base.min_margin(f32::from_bits(margin.to_bits() + 1));
    assert!(matches!(
        classifier.decide("hello", &wider).unwrap(),
        MatchDecision::Ambiguous(..)
    ));
}

#[test]
fn equal_scores_are_ambiguous_even_without_a_margin() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier.add_examples("zulu", &["hello"]).unwrap();
    classifier.add_examples("alpha", &["hello"]).unwrap();
    let policy = MatchPolicy::default().min_margin(0.0);
    let MatchDecision::Ambiguous(results, evidence) = classifier.decide("hello", &policy).unwrap()
    else {
        panic!("expected ambiguity")
    };
    assert_eq!(labels(&results), ["zulu", "alpha"]);
    assert_eq!(evidence.runner_up_margin, Some(0.0));
}

#[test]
fn ambiguity_holds_only_the_labels_within_the_margin() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = greetings(&embedder);
    classifier.add_examples("place", &["world"]).unwrap();
    classifier
        .add_prototype("near", TINY_2D.fingerprint(), &[2.0, 1.0])
        .unwrap();
    // All four labels are viable. Only the orthogonal "place" falls outside the margin.
    let policy = MatchPolicy::default().min_similarity(0.0).min_margin(0.5);
    let MatchDecision::Ambiguous(results, _) = classifier.decide("hello", &policy).unwrap() else {
        panic!("expected ambiguity")
    };
    assert_eq!(labels(&results), ["greeting", "near", "animal"]);
}

#[test]
fn invalid_thresholds_fail_before_the_input_is_read() {
    let embedder = Embedder::new(TINY_2D);
    let classifier = greetings(&embedder);
    let base = MatchPolicy::default();
    for value in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
        for (policy, error) in [
            (
                base.min_similarity(value),
                PolicyError::InvalidMinSimilarity,
            ),
            (base.min_margin(value), PolicyError::InvalidMinMargin),
            (
                base.min_known_token_ratio(value),
                PolicyError::InvalidMinKnownTokenRatio,
            ),
        ] {
            assert_eq!(classifier.decide("", &policy), Err(error), "{value}");
        }
    }
    let edges = base
        .min_similarity(1.0)
        .min_margin(1.0)
        .min_known_token_ratio(1.0);
    let MatchDecision::Matched(result, _) = classifier.decide("hello", &edges).unwrap() else {
        panic!("expected an exact match at the upper bound")
    };
    assert_eq!(result.label, "greeting");
}

#[test]
fn negative_prototype_scores_are_below_min_similarity() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier
        .add_prototype("opposite", TINY_2D.fingerprint(), &[-1.0, 0.0])
        .unwrap();
    classifier
        .add_prototype("diagonal", TINY_2D.fingerprint(), &[-1.0, 1.0])
        .unwrap();
    let loose = MatchPolicy::default().min_similarity(0.0).min_margin(0.0);
    let (reason, evidence) = unknown(classifier.decide("hello", &loose).unwrap());
    assert_eq!(reason, UnknownReason::BelowMinSimilarity);
    assert_close(evidence.best_score.unwrap(), -FRAC_1_SQRT_2);
    assert_close(evidence.runner_up_margin.unwrap(), 1.0 - FRAC_1_SQRT_2);
}

#[test]
fn decide_clones_only_returned_labels() {
    #[derive(PartialEq, Eq)]
    struct Label<'a>(&'a str, &'a Cell<usize>);

    impl Clone for Label<'_> {
        fn clone(&self) -> Self {
            self.1.set(self.1.get() + 1);
            Self(self.0, self.1)
        }
    }

    let clones = Cell::new(0);
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    for word in ["hello", "fox", "world"] {
        classifier
            .add_examples(Label(word, &clones), &[word])
            .unwrap();
    }

    for (query, policy, expected) in [
        ("hello", MatchPolicy::default(), 1),
        ("hello", MatchPolicy::default().min_margin(0.5), 2),
        ("hello fox", MatchPolicy::default().min_similarity(1.0), 0),
    ] {
        clones.set(0);
        let _decision = classifier.decide(query, &policy).unwrap();
        assert_eq!(clones.get(), expected, "{query}");
    }
}
