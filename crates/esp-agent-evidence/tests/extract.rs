//! Checks the scoring, selection, deduplication, and budgeting of evidence.

use esp_agent_evidence::{
    EvidenceError, EvidenceExtractor, EvidenceLimits, EvidencePolicy, ExtractorLimits, SpanContext,
};
use esp_agent_model::{Embedder, Model, model};
use esp_agent_ranking::Query;
use esp_agent_retrieval::{Corpus, TextHit};

#[path = "../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;

/// `hello` is `[1, 0]`, `world` is `[0, 1]`, and `fox` is `[1, 1]`.
static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

/// Stores each text with the payload `10 * (position + 1)`.
fn corpus(texts: &[&str]) -> Corpus<u8> {
    let mut corpus = Corpus::new(Embedder::new(TINY_2D));
    for (position, text) in texts.iter().enumerate() {
        corpus.insert(text, 10 * (position as u8 + 1));
    }
    corpus
}

fn extractor() -> EvidenceExtractor {
    EvidenceExtractor::new(&Embedder::new(TINY_2D))
}

#[test]
fn relevant_sentence_is_returned_verbatim_with_provenance() {
    let corpus = corpus(&["world world. hello at 85°C. world.", "world."]);
    let hits = corpus.search(Query::new("hello"), 2).unwrap();
    let evidence = extractor()
        .extract("hello", &hits, EvidenceLimits::new(2, 256))
        .unwrap();
    assert_eq!(evidence.spans.len(), 1);
    let span = &evidence.spans[0];
    assert_eq!(span.text, "hello at 85°C.");
    assert_eq!(&hits[span.hit].text[span.range.clone()], span.text);
    assert_eq!(span.index, 0);
    assert_eq!(*span.payload, 10);
    assert_eq!(span.context, SpanContext::Sentence);
    assert!(!evidence.is_truncated());
}

#[test]
fn no_acceptable_sentence_abstains() {
    let corpus = corpus(&["world.", "world world."]);
    let hits = corpus.search(Query::new("hello"), 2).unwrap();
    let limits = EvidenceLimits::new(2, 256);
    assert!(
        extractor()
            .extract("hello", &hits, limits)
            .unwrap()
            .is_abstention()
    );
    let none: &[TextHit<'_, u8>] = &[];
    assert!(
        extractor()
            .extract("hello", none, limits)
            .unwrap()
            .is_abstention()
    );
}

#[test]
fn zero_query_vectors_abstain_at_zero_threshold() {
    let corpus = corpus(&["hello."]);
    let hits = corpus.search(Query::new("hello"), 1).unwrap();
    let policy = EvidencePolicy {
        min_similarity: 0.0,
        ..EvidencePolicy::DEFAULT
    };
    let extractor =
        EvidenceExtractor::with_settings(&Embedder::new(TINY_2D), policy, ExtractorLimits::DEFAULT)
            .unwrap();
    for query in ["", "zzzz"] {
        assert!(
            extractor
                .extract(query, &hits, EvidenceLimits::new(1, 32))
                .unwrap()
                .is_abstention()
        );
    }
}

#[test]
fn zero_sentence_vectors_never_qualify_or_free_up_scoring_budget() {
    let corpus = corpus(&["zzzz. hello."]);
    let hits = corpus.search(Query::new("hello"), 1).unwrap();
    let policy = EvidencePolicy {
        min_similarity: -0.1,
        ..EvidencePolicy::DEFAULT
    };
    let limits = ExtractorLimits {
        max_sentences: 1,
        ..ExtractorLimits::DEFAULT
    };
    let extractor =
        EvidenceExtractor::with_settings(&Embedder::new(TINY_2D), policy, limits).unwrap();
    let evidence = extractor
        .extract("hello", &hits, EvidenceLimits::new(1, 32))
        .unwrap();
    assert!(evidence.is_abstention());
    assert_eq!(evidence.omitted.sentences, 1);
}

#[test]
fn invalid_limits_fail_before_reading_candidates() {
    let none: &[TextHit<'_, u8>] = &[];
    assert_eq!(
        extractor()
            .extract("hello", none, EvidenceLimits::new(0, 1))
            .err(),
        Some(EvidenceError::InvalidLimits)
    );
    let policy = EvidencePolicy {
        min_similarity: f32::NAN,
        ..EvidencePolicy::DEFAULT
    };
    assert_eq!(
        EvidenceExtractor::with_settings(&Embedder::new(TINY_2D), policy, ExtractorLimits::DEFAULT)
            .err(),
        Some(EvidenceError::InvalidPolicy)
    );
}

#[test]
fn candidate_and_sentence_bounds_are_reported() {
    let corpus = corpus(&["hello fox.", "hello hello.", "hello."]);
    let mut hits = corpus.search(Query::new("hello"), 3).unwrap();
    hits.sort_by_key(|hit| core::cmp::Reverse(hit.index));
    let limits = ExtractorLimits {
        max_candidates: 2,
        max_sentences: 1,
        ..ExtractorLimits::DEFAULT
    };
    let extractor =
        EvidenceExtractor::with_settings(&Embedder::new(TINY_2D), EvidencePolicy::DEFAULT, limits)
            .unwrap();
    let evidence = extractor
        .extract("hello", &hits, EvidenceLimits::new(2, 256))
        .unwrap();
    assert_eq!(evidence.omitted.candidates, 1);
    assert_eq!(evidence.omitted.sentences, 1);
    assert_eq!(evidence.spans.len(), 1);
    let span = &evidence.spans[0];
    assert_eq!(span.text, "hello.");
    assert_eq!(span.hit, 0);
    assert_eq!(span.index, 2);
    assert_eq!(*span.payload, 30);
    assert_eq!(&hits[span.hit].text[span.range.clone()], span.text);
    assert!(evidence.is_truncated());
}

#[test]
fn span_limit_keeps_the_best_and_reports_the_rest() {
    let corpus = corpus(&["hello.", "hello fox.", "fox."]);
    let hits = corpus.search(Query::new("hello"), 3).unwrap();
    let evidence = extractor()
        .extract("hello", &hits, EvidenceLimits::new(1, 256))
        .unwrap();
    assert_eq!(evidence.spans[0].text, "hello.");
    assert_eq!(evidence.omitted.spans, 2);
}

#[test]
fn byte_budget_skips_without_cutting() {
    let corpus = corpus(&["hello hello hello hello.", "hello fox."]);
    let hits = corpus.search(Query::new("hello"), 2).unwrap();
    let evidence = extractor()
        .extract("hello", &hits, EvidenceLimits::new(2, 12))
        .unwrap();
    assert_eq!(evidence.spans.len(), 1);
    assert_eq!(evidence.spans[0].text, "hello fox.");
    assert_eq!(evidence.omitted.bytes, 1);
}

#[test]
fn adjacent_sentences_of_one_hit_merge() {
    let corpus = corpus(&["hello. hello fox. world."]);
    let hits = corpus.search(Query::new("hello"), 1).unwrap();
    let policy = EvidencePolicy {
        min_similarity: 0.5,
        ..EvidencePolicy::DEFAULT
    };
    let extractor =
        EvidenceExtractor::with_settings(&Embedder::new(TINY_2D), policy, ExtractorLimits::DEFAULT)
            .unwrap();
    let evidence = extractor
        .extract("hello", &hits, EvidenceLimits::new(2, 256))
        .unwrap();
    assert_eq!(evidence.spans.len(), 1);
    assert_eq!(evidence.spans[0].text, "hello. hello fox.");
    assert_eq!(evidence.spans[0].context, SpanContext::Expanded);
}

#[test]
fn partially_overlapping_passages_keep_their_own_source_ranges() {
    // This overlap is independent: none of the sentences contains a context cue.
    let corpus = corpus(&[
        "hello prior sentence. hello second sentence.",
        "hello second sentence. hello third sentence.",
    ]);
    let mut hits = corpus.search(Query::new("hello"), 2).unwrap();
    hits.sort_by_key(|hit| hit.index);
    let evidence = extractor()
        .extract("hello", &hits, EvidenceLimits::new(2, 128))
        .unwrap();
    assert_eq!(evidence.spans.len(), 2);
    assert_eq!(evidence.spans[0].source_range(0), 0..44);
    assert_eq!(evidence.spans[1].source_range(22), 22..66);
}

#[test]
fn duplicate_text_across_hits_is_returned_once() {
    let corpus = corpus(&["world. hello.", "hello. world."]);
    let hits = corpus.search(Query::new("hello"), 2).unwrap();
    let evidence = extractor()
        .extract("hello", &hits, EvidenceLimits::new(4, 256))
        .unwrap();
    assert_eq!(
        evidence
            .spans
            .iter()
            .filter(|span| span.text == "hello.")
            .count(),
        1
    );

    for texts in [
        ["hello. hello fox.", "hello. hello fox."],
        ["hello. hello fox.", "hello fox."],
        ["hello fox.", "hello. hello fox."],
    ] {
        let corpus = self::corpus(&texts);
        let mut hits = corpus.search(Query::new("hello"), 2).unwrap();
        for _ in 0..2 {
            let evidence = extractor()
                .extract("hello", &hits, EvidenceLimits::new(1, 256))
                .unwrap();
            assert_eq!(evidence.spans[0].text, "hello. hello fox.", "{texts:?}");
            assert!(!evidence.is_truncated(), "{texts:?}: {evidence:?}");
            hits.reverse();
        }
    }
}

#[test]
fn duplicate_boundary_whitespace_does_not_use_an_extra_span() {
    let corpus = corpus(&["hello.", "\u{2003}hello. \n", "fox."]);
    let mut hits = corpus.search(Query::new("hello"), 3).unwrap();
    hits.sort_by_key(|hit| hit.index);
    for (index, expected) in [(0, "hello."), (1, "\u{2003}hello.")] {
        let evidence = extractor()
            .extract("hello", &hits, EvidenceLimits::new(2, 64))
            .unwrap();
        assert_eq!(evidence.spans.len(), 2);
        let span = &evidence.spans[0];
        assert_eq!(span.text, expected);
        assert_eq!(span.index, index);
        assert_eq!(span.range, 0..expected.len());
        assert_eq!(&hits[span.hit].text[span.range.clone()], expected);
        assert_eq!(evidence.spans[1].text, "fox.");
        assert!(!evidence.is_truncated());
        hits.reverse();
    }
}

#[test]
fn a_fitting_equivalent_quote_survives_its_oversized_copy() {
    let corpus = corpus(&["\u{2003}hello.", "hello."]);
    let mut hits = corpus.search(Query::new("hello"), 2).unwrap();
    hits.sort_by_key(|hit| hit.index);
    for hit in [1, 0] {
        let evidence = extractor()
            .extract("hello", &hits, EvidenceLimits::new(2, 6))
            .unwrap();
        assert_eq!(evidence.spans.len(), 1, "{evidence:?}");
        let span = &evidence.spans[0];
        assert_eq!(span.text, "hello.");
        assert_eq!(span.hit, hit);
        assert_eq!(span.index, 1);
        assert_eq!(*span.payload, 20);
        assert_eq!(span.range, 0..6);
        assert_eq!(&hits[span.hit].text[span.range.clone()], span.text);
        assert!(!evidence.is_truncated());

        let evidence = extractor()
            .extract("hello", &hits, EvidenceLimits::new(2, 5))
            .unwrap();
        assert!(evidence.is_abstention());
        assert_eq!(evidence.omitted.bytes, 1);
        hits.reverse();
    }
}

#[test]
fn an_equivalent_quote_competes_at_its_own_rank() {
    let corpus = corpus(&["\u{2003}\u{2003}\u{2003}hello.", "hello more.", "hello."]);
    let mut hits = corpus.search(Query::new("hello"), 3).unwrap();
    hits.sort_by_key(|hit| hit.index);
    for (index, expected) in [(1, "hello more."), (2, "hello.")] {
        let evidence = extractor()
            .extract("hello", &hits, EvidenceLimits::new(1, 11))
            .unwrap();
        assert_eq!(evidence.spans.len(), 1, "{evidence:?}");
        let span = &evidence.spans[0];
        assert_eq!(span.index, index);
        assert_eq!(span.range, 0..expected.len());
        assert_eq!(span.text, expected);
        assert_eq!(evidence.omitted.bytes, 0);
        assert_eq!(evidence.omitted.spans, 1);
        hits.reverse();
    }
}

#[test]
fn a_merged_excerpt_cannot_drop_a_prohibition_to_fit() {
    let complete = "Before world. Do not press the control while world runs. Press hello.";
    let excerpt = "Press hello. hello opens the control display.";
    let corpus = corpus(&[complete, excerpt]);
    let mut hits = corpus.search(Query::new("hello"), 2).unwrap();
    for _ in 0..2 {
        let evidence = extractor()
            .extract("hello", &hits, EvidenceLimits::new(2, 46))
            .unwrap();
        assert!(evidence.is_abstention(), "{evidence:?}");
        assert_eq!(evidence.omitted.bytes, 1);
        assert_eq!(evidence.omitted.unreliable, 0);

        let evidence = extractor()
            .extract("hello", &hits, EvidenceLimits::new(2, 256))
            .unwrap();
        assert_eq!(evidence.spans.len(), 1, "{evidence:?}");
        let span = &evidence.spans[0];
        assert_eq!(span.text, complete);
        assert_eq!(span.index, 0);
        assert_eq!(span.range, 0..complete.len());
        assert_eq!(&hits[span.hit].text[span.range.clone()], complete);
        hits.reverse();
    }
}

#[test]
fn a_merged_excerpt_cannot_bypass_a_dangling_prohibition() {
    let incomplete = "Then do not press the control while world runs. Press hello.";
    let complete = "Before world. Then do not press the control while world runs. Press hello. hello opens the control display.";
    for excerpt in [
        "Press hello.",
        "Press hello. hello opens the control display.",
    ] {
        for restore_context in [false, true] {
            let mut corpus = corpus(&[incomplete, excerpt]);
            if restore_context {
                corpus.insert(complete, 30);
            }
            let mut hits = corpus.search(Query::new("hello"), 3).unwrap();
            for _ in 0..2 {
                let evidence = extractor()
                    .extract("hello", &hits, EvidenceLimits::new(2, 256))
                    .unwrap();
                assert_eq!(evidence.omitted.unreliable, 1);
                if restore_context {
                    assert_eq!(evidence.spans.len(), 1, "{evidence:?}");
                    let span = &evidence.spans[0];
                    assert_eq!(span.text, complete);
                    assert_eq!(span.index, 2);
                    assert_eq!(span.range, 0..complete.len());
                    assert_eq!(&hits[span.hit].text[span.range.clone()], complete);
                } else {
                    assert!(evidence.is_abstention(), "{evidence:?}");
                }
                hits.reverse();
            }
        }
    }
}

#[test]
fn sharing_context_without_the_dependent_sentence_does_not_suppress_quotes() {
    let first = "Before world. Press hello.";
    let second = "Before world. hello opens the control display.";
    let corpus = corpus(&[first, second]);
    let mut hits = corpus.search(Query::new("hello"), 2).unwrap();
    for _ in 0..2 {
        let evidence = extractor()
            .extract("hello", &hits, EvidenceLimits::new(2, 256))
            .unwrap();
        assert_eq!(evidence.spans.len(), 2, "{evidence:?}");
        for span in &evidence.spans {
            let expected = [first, second][span.index];
            assert_eq!(span.text, expected);
            assert_eq!(span.range, 0..expected.len());
            assert_eq!(&hits[span.hit].text[span.range.clone()], expected);
        }
        hits.reverse();
    }
}

#[test]
fn distinct_complete_quotes_can_share_a_dependent_sentence() {
    let quotes = [
        "Before opening the housing, disconnect world. Press hello.",
        "Do not operate while world is running. Press hello.",
    ];
    let bare = "Press hello.";
    for texts in [&quotes[..], &[quotes[0], quotes[1], bare][..]] {
        let corpus = corpus(texts);
        let mut hits = corpus.search(Query::new("hello"), texts.len()).unwrap();
        for _ in 0..2 {
            let evidence = extractor()
                .extract("hello", &hits, EvidenceLimits::new(2, 256))
                .unwrap();
            assert_eq!(evidence.spans.len(), 2, "{evidence:?}");
            assert_eq!(evidence.omitted, Default::default());
            let mut expected = hits.iter().enumerate().filter(|(_, hit)| hit.index < 2);
            for span in &evidence.spans {
                let (position, hit) = expected.next().unwrap();
                assert_eq!(span.hit, position);
                assert_eq!(span.index, hit.index);
                assert_eq!(span.payload, hit.payload);
                assert_eq!(span.text, quotes[hit.index]);
                assert_eq!(span.range, 0..span.text.len());
                assert_eq!(&hit.text[span.range.clone()], span.text);
            }

            let tight = extractor()
                .extract("hello", &hits, EvidenceLimits::new(2, bare.len()))
                .unwrap();
            assert!(tight.is_abstention(), "{tight:?}");
            assert_eq!(tight.omitted.bytes, 2);
            hits.reverse();
        }
    }
}

#[test]
fn one_qualified_occurrence_does_not_cover_an_unqualified_repetition() {
    let complete = "Before world. Press hello.";
    let repeated = "Press hello. Align hello. Press hello. Do not operate while world is running.";
    let corpus = corpus(&[complete, repeated]);
    let mut hits = corpus.search(Query::new("hello"), 2).unwrap();
    for _ in 0..2 {
        let evidence = extractor()
            .extract("hello", &hits, EvidenceLimits::new(2, 256))
            .unwrap();
        assert_eq!(evidence.spans.len(), 1, "{evidence:?}");
        assert_eq!(evidence.spans[0].text, complete);
        assert_eq!(evidence.spans[0].index, 0);
        hits.reverse();
    }
}

#[test]
fn equal_scores_keep_hit_then_position_order() {
    let corpus = corpus(&["hello. world. hello."]);
    let hits = corpus.search(Query::new("hello"), 1).unwrap();
    let policy = EvidencePolicy {
        min_similarity: 0.9,
        ..EvidencePolicy::DEFAULT
    };
    let extractor =
        EvidenceExtractor::with_settings(&Embedder::new(TINY_2D), policy, ExtractorLimits::DEFAULT)
            .unwrap();
    let evidence = extractor
        .extract("hello", &hits, EvidenceLimits::new(4, 256))
        .unwrap();
    assert_eq!(evidence.spans.len(), 2);
    assert_eq!(evidence.spans[0].range.start, 0);
    assert!(evidence.spans[1].range.start > evidence.spans[0].range.end);
}

#[test]
fn only_independent_duplicate_sentences_fall_back_under_a_tight_budget() {
    for (long, short, keeps_short) in [
        ("hello. hello fox.", "hello fox.", true),
        ("hello fox. hello fox.", "hello fox.", true),
        ("\u{2003}hello fox. hello.", "hello fox.", true),
        ("hello. hello fox.", "\u{2003}hello fox.", true),
        ("Before world. hello fox.", "hello fox.", false),
        ("Before world. hello fox.", "\u{2003}hello fox.", false),
        ("Before world. hello fox. hello.", "hello fox.", false),
        (
            "hello fox. The world must be disconnected.",
            "hello fox.",
            false,
        ),
        (
            "Press hello. Then hold it. Do not press it while world is running.",
            "Press hello.",
            false,
        ),
    ] {
        let corpus = corpus(&[long, short]);
        let mut hits = corpus.search(Query::new("hello"), 2).unwrap();
        for _ in 0..2 {
            let evidence = extractor()
                .extract("hello", &hits, EvidenceLimits::new(2, short.len()))
                .unwrap();
            assert_eq!(evidence.omitted.bytes, 1, "{long}: {evidence:?}");
            if keeps_short {
                assert_eq!(evidence.spans.len(), 1, "{evidence:?}");
                let span = &evidence.spans[0];
                assert_eq!(span.text, short);
                assert_eq!(span.index, 1);
                assert_eq!(&hits[span.hit].text[span.range.clone()], short);
            } else {
                assert!(evidence.is_abstention(), "{long}: {evidence:?}");
            }
            hits.reverse();
        }
    }
}

#[test]
fn a_safe_fallback_fits_before_lower_ranked_unrelated_evidence() {
    let corpus = corpus(&["hello. hello fox.", "hello.", "fox."]);
    let mut hits = corpus.search(Query::new("hello"), 3).unwrap();
    for _ in 0..2 {
        let evidence = extractor()
            .extract("hello", &hits, EvidenceLimits::new(1, 6))
            .unwrap();
        assert_eq!(evidence.spans.len(), 1);
        let span = &evidence.spans[0];
        assert_eq!(span.text, "hello.");
        assert_eq!(span.index, 1);
        assert_eq!(span.range, 0..6);
        assert_eq!(&hits[span.hit].text[span.range.clone()], span.text);
        assert_eq!(evidence.omitted.bytes, 1);
        assert_eq!(evidence.omitted.spans, 1);
        hits.reverse();
    }
}

#[test]
fn a_pending_oversized_representative_does_not_delay_its_fallback() {
    let corpus = corpus(&["hello.", "hello other.", "hello. hello additional words."]);
    let mut hits = corpus.search(Query::new("hello"), 3).unwrap();
    hits.sort_by_key(|hit| hit.index);
    let evidence = extractor()
        .extract("hello", &hits, EvidenceLimits::new(1, 12))
        .unwrap();
    assert_eq!(evidence.spans.len(), 1);
    let span = &evidence.spans[0];
    assert_eq!(span.text, "hello.");
    assert_eq!(span.hit, 0);
    assert_eq!(span.range, 0..6);
    assert_eq!(evidence.omitted.bytes, 1);
    assert_eq!(evidence.omitted.spans, 1);
}

#[test]
fn a_fitting_representative_keeps_its_excerpt_over_a_shorter_fallback() {
    let corpus = corpus(&["hello. hello fox.", "hello. fox.", "hello."]);
    let mut hits = corpus.search(Query::new("hello"), 3).unwrap();
    hits.sort_by_key(|hit| hit.index);
    let evidence = extractor()
        .extract("hello", &hits, EvidenceLimits::new(1, 11))
        .unwrap();
    assert_eq!(evidence.spans.len(), 1);
    assert_eq!(evidence.spans[0].text, "hello. fox.");
    assert_eq!(evidence.omitted.bytes, 1);
    assert_eq!(evidence.omitted.spans, 0);
}

#[test]
fn higher_ranked_independent_evidence_fits_before_a_safe_fallback() {
    let corpus = corpus(&["hello extra extra extra extra. fox.", "hello fox.", "fox."]);
    let mut hits = corpus.search(Query::new("hello"), 3).unwrap();
    hits.sort_by_key(|hit| hit.index);
    let evidence = extractor()
        .extract("hello", &hits, EvidenceLimits::new(1, 10))
        .unwrap();
    assert_eq!(evidence.spans.len(), 1);
    let span = &evidence.spans[0];
    assert_eq!(span.text, "hello fox.");
    assert_eq!(span.index, 1);
    assert_eq!(span.range, 0..10);
    assert_eq!(evidence.omitted.bytes, 1);
    assert_eq!(evidence.omitted.spans, 0);
}

#[test]
fn nested_fallbacks_from_different_rejected_spans_are_returned_once() {
    let corpus = corpus(&[
        "hello extra extra extra extra. fox.",
        "hello separator. words fox. fox.",
        "words fox. fox.",
        "fox.",
    ]);
    let mut hits = corpus.search(Query::new("hello"), 4).unwrap();
    hits.sort_by_key(|hit| hit.index);
    let evidence = extractor()
        .extract("hello", &hits, EvidenceLimits::new(2, 21))
        .unwrap();
    assert_eq!(evidence.spans.len(), 1);
    let span = &evidence.spans[0];
    assert_eq!(span.text, "words fox. fox.");
    assert_eq!(span.index, 2);
    assert_eq!(span.range, 0..15);
    assert_eq!(evidence.omitted.bytes, 2);
    assert_eq!(evidence.omitted.spans, 0);
}

#[test]
fn identifier_boost_reorders_without_admitting() {
    let corpus = corpus(&["hello E43.", "hello E42.", "world E42."]);
    let hits = corpus.search(Query::new("hello E42"), 3).unwrap();
    let first = |weight: f32| {
        let policy = EvidencePolicy {
            identifier_weight: weight,
            ..EvidencePolicy::DEFAULT
        };
        let extractor = EvidenceExtractor::with_settings(
            &Embedder::new(TINY_2D),
            policy,
            ExtractorLimits::DEFAULT,
        )
        .unwrap();
        let evidence = extractor
            .extract("hello E42", &hits, EvidenceLimits::new(1, 256))
            .unwrap();
        // "world E42." is below the threshold with either weight.
        assert_eq!(evidence.omitted.spans, 1);
        evidence.spans[0].text.to_owned()
    };
    assert_eq!(first(0.0), "hello E43.");
    assert_eq!(first(0.5), "hello E42.");
}

#[test]
fn partial_identifier_matches_receive_only_their_distinct_share() {
    let corpus = corpus(&["hello E42 e42.", "hello E42 E43."]);
    let query = "hello E42 e42 E43";
    let mut hits = corpus.search(Query::new(query), 2).unwrap();
    // Put the partial match first so a scoring tie cannot yield the expected order.
    hits.sort_by_key(|hit| hit.index);
    let policy = EvidencePolicy {
        identifier_weight: 0.5,
        ..EvidencePolicy::DEFAULT
    };
    let extractor =
        EvidenceExtractor::with_settings(&Embedder::new(TINY_2D), policy, ExtractorLimits::DEFAULT)
            .unwrap();
    let evidence = extractor
        .extract(query, &hits, EvidenceLimits::new(2, 256))
        .unwrap();

    // Both sentences have cosine similarity 1.0; E42 and e42 count as one identifier.
    let ranked: Vec<_> = evidence
        .spans
        .iter()
        .map(|span| (span.text, span.score))
        .collect();
    assert_eq!(ranked, [("hello E42 E43.", 1.5), ("hello E42 e42.", 1.25)]);
}

#[test]
fn identifier_boost_matches_whole_hyphenated_ids() {
    let corpus = corpus(&["hello AX-200.", "hello PX-200.", "hello 200."]);
    let mut hits = corpus.search(Query::new("hello"), 3).unwrap();
    hits.sort_by_key(|hit| hit.index);
    let policy = EvidencePolicy {
        identifier_weight: 0.5,
        ..EvidencePolicy::DEFAULT
    };
    let extractor =
        EvidenceExtractor::with_settings(&Embedder::new(TINY_2D), policy, ExtractorLimits::DEFAULT)
            .unwrap();
    let evidence = extractor
        .extract("hello px-200.", &hits, EvidenceLimits::new(1, 256))
        .unwrap();
    assert_eq!(evidence.spans[0].text, "hello PX-200.");

    let evidence = extractor
        .extract("hello 200", &hits, EvidenceLimits::new(3, 256))
        .unwrap();
    assert_eq!(evidence.spans.len(), 3);
    assert_eq!(evidence.spans[0].text, "hello 200.");
    for (span, score) in evidence.spans.iter().zip([1.5, 1.0, 1.0]) {
        assert!((span.score - score).abs() < f32::EPSILON, "{span:?}");
    }
}

#[test]
fn identifier_boost_keeps_only_complete_tokens_at_the_byte_cutoff() {
    let corpus = corpus(&["hello E42."]);
    let hits = corpus.search(Query::new("hello"), 1).unwrap();
    let policy = EvidencePolicy {
        identifier_weight: 0.5,
        ..EvidencePolicy::DEFAULT
    };
    let extractor =
        EvidenceExtractor::with_settings(&Embedder::new(TINY_2D), policy, ExtractorLimits::DEFAULT)
            .unwrap();
    for (end, padding, score) in [
        ("E42 zzz", 1016, 1.5),
        ("E420", 1016, 1.0),
        ("E42.0", 1016, 1.0),
        ("E42-B", 1016, 1.0),
        ("E42-B", 1015, 1.0),
        ("E42- ", 1016, 1.5),
        ("E42é", 1015, 1.0),
        ("E42。", 1015, 1.5),
    ] {
        let query = format!("hello{padding}{end}", padding = " ".repeat(padding));
        let evidence = extractor
            .extract(&query, &hits, EvidenceLimits::new(1, 32))
            .unwrap();
        assert!(
            (evidence.spans[0].score - score).abs() < f32::EPSILON,
            "{end}"
        );
    }
}

#[test]
fn context_scratch_does_not_grow_with_passage_sentence_count() {
    let measure = |text: &str, omitted| {
        let corpus = corpus(&[text]);
        let hits = corpus.search(Query::new("hello"), 1).unwrap();
        let work = ExtractorLimits {
            max_candidates: 1,
            max_sentences: 1,
            max_context_sentences: 1,
        };
        let extractor = EvidenceExtractor::with_settings(
            &Embedder::new(TINY_2D),
            EvidencePolicy::DEFAULT,
            work,
        )
        .unwrap();
        allocation_counter::peak_heap_during(|| {
            let evidence = extractor
                .extract("hello", &hits, EvidenceLimits::new(1, 6))
                .unwrap();
            assert_eq!(evidence.spans[0].text, "hello.");
            assert_eq!(evidence.omitted.sentences, omitted);
        })
    };
    let long = format!("hello. {rest}", rest = "world. ".repeat(10_000));
    assert_eq!(measure("hello. world.", 1), measure(&long, 10_000));
}

#[test]
fn disabled_identifier_weight_does_not_allocate_for_identifiers() {
    let corpus = corpus(&["hello."]);
    let hits = corpus.search(Query::new("hello"), 1).unwrap();
    let mut embedder = Embedder::new(TINY_2D);
    embedder.config_mut().max_length = 1;
    let extractor = EvidenceExtractor::new(&embedder);
    let query = format!(
        "hello {ids}",
        ids = (0..4_000).map(|i| format!("E{i} ")).collect::<String>()
    );
    // The tokenizer normalizes a window even at max_length = 1. Match the input shape to
    // compare only the work caused by identifiers.
    let without_ids = query.replace(|c: char| c.is_ascii_digit(), "x");
    let count = |query| {
        allocation_counter::allocations_during(|| {
            let evidence = extractor
                .extract(query, &hits, EvidenceLimits::new(1, 6))
                .unwrap();
            assert_eq!(evidence.spans[0].text, "hello.");
        })
    };
    assert_eq!(count(&without_ids), count(&query));
}
