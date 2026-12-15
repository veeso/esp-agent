//! Checks classification and routing through a real model folder.

use core::f32::consts::FRAC_1_SQRT_2;
use std::cell::{Cell, RefCell};

use esp_agent_classifier::{
    ClassifierError, ClassifierLimits, MatchDecision, MatchPolicy, RankedLabel, SemanticClassifier,
};
use esp_agent_model::{Embedder, Model, model};
use esp_agent_ranking::{LexicalConfig, Query, Ranking, SearchError};

#[path = "../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;

use allocation_counter::peak_heap_during;

/// `hello` is `[1, 0]`, `world` is `[0, 1]`, `fox` is `[1, 1]`, and `hotdog` is `[0, 0]`.
static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

#[test]
fn constructors_can_build_classifiers_in_constants() {
    static EMBEDDER: Embedder = Embedder::new(TINY_2D);
    const DEFAULT: SemanticClassifier<u16> = SemanticClassifier::new(&EMBEDDER);
    const LIMITED: SemanticClassifier<u16> =
        SemanticClassifier::with_limits(&EMBEDDER, ClassifierLimits::DEFAULT);
    assert!(DEFAULT.classify(Query::new("hello"), 1).unwrap().is_empty());
    assert!(LIMITED.classify(Query::new("hello"), 1).unwrap().is_empty());
}

fn labels<K: Copy>(results: &[RankedLabel<K>]) -> Vec<K> {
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

    let ranked = classifier.classify(Query::new("hello fox"), 2).unwrap();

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

    let ranked = classifier
        .classify(Query::new("hello"), usize::MAX)
        .unwrap();

    // Averaging the examples of `a` would score it 0.5 and rank it below `b`.
    assert_eq!(labels(&ranked), ["a", "b"]);
    assert_close(ranked[0].score, 1.0);
    assert_close(ranked[1].score, FRAC_1_SQRT_2);
    assert_eq!(
        labels(&classifier.classify(Query::new("hello"), 1).unwrap()),
        ["a"]
    );
}

#[test]
fn semantic_query_heap_does_not_grow_with_examples_per_label() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::with_limits(
        &embedder,
        ClassifierLimits {
            max_labels: 2,
            max_examples: 4096,
        },
    );
    let fingerprint = embedder.model().fingerprint();
    let expected = RankedLabel {
        label: "winner",
        score: 1.0,
        example_index: 3,
        semantic: None,
        lexical: None,
    };
    let peaks = |classifier: &SemanticClassifier<&str>| {
        let classify = peak_heap_during(|| {
            let results = classifier.classify(Query::new("hello"), 1).unwrap();
            assert_eq!(results, [expected]);
        });
        let decide = peak_heap_during(|| {
            let result = classifier
                .decide(Query::new("hello"), &MatchPolicy::default())
                .unwrap();
            let MatchDecision::Matched(label, evidence) = result else {
                panic!("expected a match, got {result:?}");
            };
            assert_eq!(label, expected);
            assert_eq!(evidence.best_score, Some(1.0));
            assert_eq!(evidence.runner_up_margin, Some(2.0));
        });
        [classify, decide]
    };

    classifier.add_examples("winner", &["fox"; 3]).unwrap();
    classifier
        .add_prototype("runner-up", fingerprint, &[-1.0, 0.0])
        .unwrap();
    classifier.add_examples("winner", &["hello"; 60]).unwrap();
    let small = peaks(&classifier);

    classifier.add_examples("winner", &["hello"; 4032]).unwrap();
    let large = peaks(&classifier);

    assert_eq!(small, large, "query heap at 64 and 4096 examples");
    assert!(large.into_iter().all(|peak| peak <= 512), "{large:?}");
}

#[test]
fn stateful_hint_only_prefers_the_label_after_its_best_example_is_chosen() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder)
        .with_lexical_index(LexicalConfig::default())
        .unwrap();
    classifier.add_examples("a", &["fox", "hello"]).unwrap();
    classifier.add_examples("b", &["world"]).unwrap();

    for ranking in [Ranking::semantic(), Ranking::hybrid(0.7)] {
        let query = || Query::new("hello").with_ranking(ranking);
        let plain = classifier.classify(query(), 2).unwrap();
        let calls = Cell::new(0);
        let hinted = classifier
            .classify(
                query().hint(|label: &&str| {
                    if *label == "a" {
                        calls.replace(calls.get() + 1) == 0
                    } else {
                        false
                    }
                }),
                2,
            )
            .unwrap();
        assert_eq!(hinted[0].example_index, 1);
        assert_eq!(hinted[0], plain[0]);
        assert_eq!(calls.get(), 1);
    }
}

#[test]
fn semantic_hint_visits_winners_in_example_order_for_equal_scores() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier.add_examples('A', &["world"]).unwrap();
    classifier.add_examples('B', &["hello"]).unwrap();
    classifier.add_examples('C', &["hello"]).unwrap();
    classifier.add_examples('A', &["hello"]).unwrap();
    let calls = RefCell::new(Vec::new());

    let query = Query::new("hello")
        .filter(|&label: &char| {
            calls.borrow_mut().push(("filter", label));
            label != 'C'
        })
        .hint(|&label: &char| {
            calls.borrow_mut().push(("hint", label));
            false
        });
    let ranked = classifier.classify(query, 2).unwrap();

    assert_eq!(labels(&ranked), ['A', 'B']);
    assert_eq!((ranked[0].example_index, ranked[1].example_index), (1, 0));
    assert_eq!(
        calls.into_inner(),
        [
            ("filter", 'A'),
            ("filter", 'B'),
            ("filter", 'C'),
            ("hint", 'B'),
            ("hint", 'A'),
        ]
    );
}

#[test]
fn non_finite_example_cannot_displace_a_valid_match() {
    use esp_agent_model::_private::{Encoding, RawModel, compile_model, model};

    // Keep the tiny fixture's tokenizer and replace its fox row with a NaN.
    #[repr(align(4))]
    struct AlignedTable([[u8; 4]; 10]);
    const ZERO: [u8; 4] = 0.0_f32.to_le_bytes();
    const ONE: [u8; 4] = 1.0_f32.to_le_bytes();
    static TABLE: AlignedTable = AlignedTable([
        ZERO,
        ZERO,
        ONE,
        ZERO,
        ZERO,
        ONE,
        f32::NAN.to_le_bytes(),
        ONE,
        ZERO,
        ZERO,
    ]);
    let raw = compile_model!("../esp-agent-model/tests/fixtures/tiny-2d");
    let embedder = Embedder::new(model(RawModel {
        file: TABLE.0.as_flattened(),
        ..raw
    }));
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier.add_examples("invalid", &["fox"]).unwrap();
    classifier.add_examples("valid", &["hello"]).unwrap();
    let best = &classifier.classify(Query::new("hello"), 1).unwrap()[0];
    assert_eq!(best.label, "valid");
    assert_close(best.score, 1.0);
    let decision = classifier
        .decide(Query::new("hello"), &MatchPolicy::default())
        .unwrap();
    let MatchDecision::Matched(matched, evidence) = decision else {
        panic!("expected a match, got {decision:?}");
    };
    assert_eq!(matched, *best);
    assert_eq!(evidence.best_score, Some(1.0));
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

    let ranked = classifier.classify(Query::new("hello"), 2).unwrap();

    assert_eq!(labels(&ranked), ["diagonal", "opposite"]);
    assert_close(ranked[0].score, -FRAC_1_SQRT_2);
    assert_close(ranked[1].score, -1.0);
    assert_eq!(
        labels(&classifier.classify(Query::new("hello"), 1).unwrap()),
        ["diagonal"]
    );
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
            labels(&classifier.classify(Query::new("hello"), 3).unwrap()),
            ["zulu", "alpha", "mike"]
        );
    }
    let unknown = classifier.classify(Query::new("hotdog"), 3).unwrap();
    assert_eq!(labels(&unknown), ["zulu", "alpha", "mike"]);
    assert!(unknown.iter().all(|result| result.score == 0.0));
}

#[test]
fn empty_label_sets_and_zero_k_return_no_results() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::<&str>::new(&embedder);
    assert!(
        classifier
            .classify(Query::new("hello"), 3)
            .unwrap()
            .is_empty()
    );

    classifier.add_examples("silent", &[]).unwrap();
    assert!(
        classifier
            .classify(Query::new("hello"), 3)
            .unwrap()
            .is_empty()
    );

    classifier.add_examples("greeting", &["hello"]).unwrap();
    assert!(
        classifier
            .classify(Query::new("hello"), 0)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        labels(
            &classifier
                .classify(Query::new("hello"), usize::MAX)
                .unwrap()
        ),
        ["greeting"]
    );
}

#[test]
fn classifier_keeps_the_settings_it_was_built_with() {
    let mut embedder = Embedder::new(TINY_2D);
    embedder.config_mut().max_length = 1;
    let mut classifier = SemanticClassifier::new(&embedder);
    embedder.config_mut().max_length = 0;
    classifier.add_examples("greeting", &["hello fox"]).unwrap();

    assert_eq!(classifier.similarity("hello fox", "hello"), 1.0);
    assert_eq!(classifier.similarity("hello fox", "world"), 0.0);
    let ranked = classifier.classify(Query::new("hello"), 1).unwrap();
    assert_eq!(ranked[0].score, 1.0);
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
    let ranked = classifier.classify(Query::new("hello"), 2).unwrap();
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
    assert!(
        classifier
            .classify(Query::new("hello"), 1)
            .unwrap()
            .is_empty()
    );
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
    assert!(
        classifier
            .classify(Query::new("world"), 3)
            .unwrap()
            .is_empty()
    );

    classifier
        .add_prototype("place", TINY_2D.fingerprint(), &[0.0, 2.0])
        .unwrap();
    classifier.add_examples("greeting", &["hello"]).unwrap();
    let ranked = classifier.classify(Query::new("world"), 2).unwrap();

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
    let ranked = classifier.classify(Query::new("world"), 2).unwrap();
    assert_eq!(labels(&ranked), ["a"]);
    assert_close(ranked[0].score, 0.0);

    classifier.add_examples("a", &["world"]).unwrap();
    assert_eq!(
        classifier.add_prototype("a", TINY_2D.fingerprint(), &[1.0, 1.0]),
        Err(ClassifierError::TooManyExamples)
    );
    assert_close(
        classifier.classify(Query::new("world"), 1).unwrap()[0].score,
        1.0,
    );
}

#[test]
fn duplicate_examples_never_crowd_out_the_next_label() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier.add_examples('A', &["hello", "hello"]).unwrap();
    classifier.add_examples('B', &["fox"]).unwrap();

    let ranked = classifier.classify(Query::new("hello"), 2).unwrap();

    assert_eq!(labels(&ranked), ['A', 'B']);
    // Equal scores keep the earliest example.
    assert_eq!(ranked[0].example_index, 0);
    assert_eq!(ranked[1].example_index, 0);
}

#[test]
fn example_index_counts_the_examples_of_the_label_in_the_order_they_were_added() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier.add_examples("a", &["world"]).unwrap();
    classifier.add_examples("b", &["fox"]).unwrap();
    classifier.add_examples("a", &["fox"]).unwrap();
    classifier
        .add_prototype("a", TINY_2D.fingerprint(), &[1.0, 0.0])
        .unwrap();

    let ranked = classifier.classify(Query::new("hello"), 2).unwrap();

    assert_eq!(labels(&ranked), ["a", "b"]);
    assert_eq!(ranked[0].example_index, 2);
    assert_eq!(ranked[1].example_index, 0);
    assert_eq!((ranked[0].semantic, ranked[0].lexical), (None, None));
}

fn three_labels(embedder: &Embedder) -> SemanticClassifier<char> {
    let mut classifier = SemanticClassifier::new(embedder);
    classifier.add_examples('A', &["hello"]).unwrap();
    classifier.add_examples('B', &["world"]).unwrap();
    classifier.add_examples('C', &["fox"]).unwrap();
    classifier
}

#[test]
fn excluded_labels_never_appear_and_an_empty_filter_returns_nothing() {
    let embedder = Embedder::new(TINY_2D);
    let classifier = three_labels(&embedder);

    let query = Query::new("hello").filter(|label: &char| *label != 'A');
    assert_eq!(labels(&classifier.classify(query, 3).unwrap()), ['C', 'B']);

    let nothing = Query::new("hello").filter(|_: &char| false);
    assert!(classifier.classify(nothing, 3).unwrap().is_empty());
}

#[test]
fn hinted_labels_rank_first_without_widening_the_filter() {
    let embedder = Embedder::new(TINY_2D);
    let classifier = three_labels(&embedder);

    let query = Query::new("hello")
        .filter(|label: &char| *label != 'A')
        .hint(|label: &char| *label == 'B');
    let ranked = classifier.classify(query, 3).unwrap();

    assert_eq!(labels(&ranked), ['B', 'C']);
    assert_close(ranked[0].score, 0.0);
    // Truncation comes last, so a hinted label with a low score still fits in the top one.
    let query = Query::new("hello").hint(|label: &char| *label == 'B');
    assert_eq!(labels(&classifier.classify(query, 1).unwrap()), ['B']);
}

fn lexical_classifier(embedder: &Embedder) -> SemanticClassifier<char> {
    let mut classifier = SemanticClassifier::new(embedder)
        .with_lexical_index(LexicalConfig::default())
        .unwrap();
    classifier.add_examples('A', &["world", "hello"]).unwrap();
    classifier.add_examples('B', &["fox"]).unwrap();
    classifier
}

#[test]
fn lexical_miss_returns_no_labels() {
    let embedder = Embedder::new(TINY_2D);
    let classifier = lexical_classifier(&embedder);

    let miss = Query::new("zzz").with_ranking(Ranking::lexical());
    assert!(classifier.classify(miss, 2).unwrap().is_empty());
    let hit = Query::new("fox").with_ranking(Ranking::lexical());
    assert_eq!(labels(&classifier.classify(hit, 2).unwrap()), ['B']);
}

#[test]
fn the_postings_of_an_indexed_classifier_hold_one_row_per_example() {
    let embedder = Embedder::new(TINY_2D);
    let classifier = lexical_classifier(&embedder);
    let postings = classifier.lexical_index().unwrap();
    assert_eq!(postings.len(), 3);
    assert!(postings.heap_size() > 0);
    assert!(
        SemanticClassifier::<char>::new(&embedder)
            .lexical_index()
            .is_none()
    );
}

#[test]
fn lexical_index_must_come_before_the_first_example() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = SemanticClassifier::new(&embedder);
    classifier.add_examples('A', &["hello"]).unwrap();

    let late = classifier.with_lexical_index(LexicalConfig::default());

    assert_eq!(late.err(), Some(ClassifierError::LateLexicalIndex));
}

#[test]
fn lexical_classifiers_refuse_vector_only_prototypes() {
    let embedder = Embedder::new(TINY_2D);
    let mut classifier = lexical_classifier(&embedder);
    let before = classifier.classify(Query::new("hello"), 2).unwrap();

    assert_eq!(
        classifier.add_prototype('Z', TINY_2D.fingerprint(), &[1.0, 0.0]),
        Err(ClassifierError::PrototypeWithoutText)
    );

    assert_eq!(classifier.classify(Query::new("hello"), 2).unwrap(), before);
    let hybrid = Query::new("hello").with_ranking(Ranking::hybrid(0.5));
    assert_eq!(labels(&classifier.classify(hybrid, 2).unwrap()), ['A', 'B']);
}

#[test]
fn configuration_errors_precede_zero_limits_and_empty_classifiers() {
    let embedder = Embedder::new(TINY_2D);
    let classifier = SemanticClassifier::<char>::new(&embedder);

    let weight = Query::new("x").with_ranking(Ranking::hybrid(f32::NAN));
    assert_eq!(
        classifier.classify(weight, 0).err(),
        Some(SearchError::InvalidWeight)
    );
    let postings = Query::new("x").with_ranking(Ranking::lexical());
    assert_eq!(
        classifier.classify(postings, 1).err(),
        Some(SearchError::MissingLexicalIndex)
    );
    let overlap = Query::new("x").with_ranking(Ranking::word_overlap());
    assert_eq!(
        classifier.classify(overlap, 1).err(),
        Some(SearchError::UnsupportedRanking)
    );
    // An empty classifier with a valid configuration returns nothing.
    assert!(classifier.classify(Query::new("x"), 1).unwrap().is_empty());
}

#[test]
fn ranked_labels_report_their_example_and_components() {
    let embedder = Embedder::new(TINY_2D);
    let classifier = lexical_classifier(&embedder);

    let query = Query::new("hello").with_ranking(Ranking::hybrid(0.5));
    let ranked = classifier.classify(query, 2).unwrap();

    assert_eq!(labels(&ranked), ['A', 'B']);
    assert_eq!(ranked[0].example_index, 1);
    assert!(ranked[0].semantic.is_some() && ranked[0].lexical.is_some());
    // `fox` shares no term with the query, so only its semantic branch kept it.
    assert!(ranked[1].semantic.is_some() && ranked[1].lexical.is_none());
}

#[test]
fn a_refused_batch_leaves_the_postings_aligned_with_the_examples() {
    let embedder = Embedder::new(TINY_2D);
    let limits = ClassifierLimits {
        max_labels: 4,
        max_examples: 2,
    };
    let mut classifier = SemanticClassifier::with_limits(&embedder, limits)
        .with_lexical_index(LexicalConfig::default())
        .unwrap();
    classifier.add_examples('A', &["hello"]).unwrap();
    assert_eq!(
        classifier.add_examples('B', &["world", "fox"]),
        Err(ClassifierError::TooManyExamples)
    );

    classifier.add_examples('B', &["world"]).unwrap();

    let query = Query::new("world").with_ranking(Ranking::lexical());
    assert_eq!(labels(&classifier.classify(query, 2).unwrap()), ['B']);
}
