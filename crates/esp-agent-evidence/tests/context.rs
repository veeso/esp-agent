//! Checks that evidence keeps the context its sentences depend on.

use esp_agent_evidence::{
    ContextCues, Evidence, EvidenceExtractor, EvidenceLimits, EvidencePolicy, ExtractorLimits,
    SpanContext,
};
use esp_agent_model::{Embedder, Model, model};
use esp_agent_ranking::Query;
use esp_agent_retrieval::Corpus;

/// `hello` is `[1, 0]`, `world` is `[0, 1]`, and `fox` is `[1, 1]`. The cue words are unknown
/// to the model, so they change the text but not the vectors.
static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

/// Extracts the evidence of `hello` from one passage.
fn extract_with(
    passage: &str,
    policy: EvidencePolicy,
    limits: ExtractorLimits,
) -> Vec<(String, SpanContext)> {
    let embedder = Embedder::new(TINY_2D);
    let mut corpus = Corpus::new(embedder);
    corpus.insert(passage, ());
    let hits = corpus.search(Query::new("hello"), 1).unwrap();
    let extractor = EvidenceExtractor::with_settings(&embedder, policy, limits).unwrap();
    let evidence = extractor
        .extract("hello", &hits, EvidenceLimits::new(4, 512))
        .unwrap();
    texts(&evidence)
}

fn texts(evidence: &Evidence<'_, ()>) -> Vec<(String, SpanContext)> {
    evidence
        .spans
        .iter()
        .map(|span| (span.text.to_owned(), span.context))
        .collect()
}

fn extract(passage: &str) -> Vec<(String, SpanContext)> {
    extract_with(passage, EvidencePolicy::DEFAULT, ExtractorLimits::DEFAULT)
}

fn only(spans: &[(String, SpanContext)]) -> (&str, SpanContext) {
    assert_eq!(spans.len(), 1, "{spans:?}");
    (&spans[0].0, spans[0].1)
}

#[test]
fn context_follows_prerequisites_openers_and_qualified_follow_ups() {
    use SpanContext::{Expanded, Passage, Sentence};
    let cases = [
        // A prerequisite stays with the instruction it governs.
        (
            "Before world, world world. Mount the world. Replace hello.",
            "Before world, world world. Mount the world. Replace hello.",
            Passage,
        ),
        (
            "If world is connected, prepare the world. Press hello.",
            "If world is connected, prepare the world. Press hello.",
            Passage,
        ),
        // Neighbors without cues stay out.
        (
            "Mount the world. Keep hello. Connect world.",
            "Keep hello.",
            Sentence,
        ),
        // An opener pulls in the previous sentence.
        (
            "world world. Stop at world fox. Then hello.",
            "Stop at world fox. Then hello.",
            Expanded,
        ),
        // A follow-up that opens and holds a qualifier is kept.
        (
            "world. Covers hello. It does not cover world.",
            "Covers hello. It does not cover world.",
            Expanded,
        ),
        (
            "Press hello. Do not press it while the world is running.",
            "Press hello. Do not press it while the world is running.",
            Passage,
        ),
    ];
    for (passage, expected, context) in cases {
        let spans = extract(passage);
        assert_eq!(only(&spans), (expected, context), "{passage}");
    }
}

#[test]
fn dangling_opener_at_passage_start_abstains() {
    let embedder = Embedder::new(TINY_2D);
    let mut corpus = Corpus::new(embedder);
    corpus.insert("Then hello. world.", ());
    let hits = corpus.search(Query::new("hello"), 1).unwrap();
    let evidence = EvidenceExtractor::new(&embedder)
        .extract("hello", &hits, EvidenceLimits::new(4, 512))
        .unwrap();
    assert!(evidence.is_abstention());
    assert_eq!(evidence.omitted.unreliable, 1);
    assert!(!evidence.is_truncated());
}

#[test]
fn dangling_numbered_opener_at_passage_start_abstains() {
    let embedder = Embedder::new(TINY_2D);
    let mut corpus = Corpus::new(embedder);
    corpus.insert("2. Then press hello.", ());
    let hits = corpus.search(Query::new("hello"), 1).unwrap();
    let evidence = EvidenceExtractor::new(&embedder)
        .extract("hello", &hits, EvidenceLimits::new(1, 512))
        .unwrap();
    assert!(evidence.is_abstention());
    assert_eq!(evidence.omitted.unreliable, 1);
    assert!(!evidence.is_truncated());
}

#[test]
fn a_forward_prerequisite_may_start_with_an_ordinary_subject() {
    let passage = "Press hello. The world must be disconnected before pressing the button.";
    assert_eq!(only(&extract(passage)), (passage, SpanContext::Passage));
}

#[test]
fn a_forward_prohibition_can_follow_an_unscored_continuation() {
    // Only the instruction contains a word with a nonzero similarity to the query.
    let quote = "Press hello. Then hold it. Do not press it while world is running.";
    let passage = format!("{quote} Replace world.");
    assert_eq!(only(&extract(&passage)), (quote, SpanContext::Expanded));

    let limits = ExtractorLimits {
        max_context_sentences: 2,
        ..ExtractorLimits::DEFAULT
    };
    let spans = extract_with(&passage, EvidencePolicy::DEFAULT, limits);
    assert_eq!(only(&spans), (passage.as_str(), SpanContext::Passage));
    assert_eq!(
        only(&extract("Press hello. Then hold it. Replace world.")),
        ("Press hello.", SpanContext::Sentence)
    );
}

#[test]
fn a_forward_prohibition_can_follow_a_numbered_continuation() {
    let embedder = Embedder::new(TINY_2D);
    let extractor = EvidenceExtractor::new(&embedder);
    for (line_break, indent, separator) in [
        ("\n", "  ", " "),
        ("\n", "\u{2003}", " "),
        ("\n", "  ", "\u{00a0}"),
        ("\r", "", " "),
        ("\r\n", "", " "),
        ("\u{000b}", "", " "),
        ("\u{000c}", "", " "),
        ("\u{0085}", "", " "),
        ("\u{2028}", "", " "),
        ("\u{2029}", "", " "),
    ] {
        let prefix = format!("Mount world at 85°C.{line_break}");
        let quote = format!(
            "1. Press hello.{line_break}{indent}2.{separator}Then hold it.{line_break}3. Do not press it while world is running."
        );
        let passage = format!("{prefix}{quote}{line_break}Replace world.");
        let mut corpus = Corpus::new(embedder);
        corpus.insert(passage.as_str(), "manual");
        let hits = corpus.search(Query::new("hello"), 1).unwrap();
        let evidence = extractor
            .extract("hello", &hits, EvidenceLimits::new(1, 512))
            .unwrap();
        assert_eq!(evidence.spans.len(), 1);
        let span = &evidence.spans[0];
        assert_eq!(span.text, quote, "{passage:?}");
        assert_eq!(span.range, prefix.len()..prefix.len() + quote.len());
        assert_eq!(span.context, SpanContext::Expanded);
        assert_eq!(span.hit, 0);
        assert_eq!(span.index, hits[0].index);
        assert_eq!(*span.payload, "manual");
        assert!(!evidence.is_truncated());
    }
}

#[test]
fn a_figure_reference_does_not_end_a_prerequisite() {
    let quote = "Before pressing hello, check Fig. 3 and disconnect world.";
    let passage = format!("{quote} Replace world.");
    assert_eq!(only(&extract(&passage)), (quote, SpanContext::Sentence));
}

#[test]
fn context_beyond_the_window_returns_the_whole_passage() {
    let limits = ExtractorLimits {
        max_context_sentences: 2,
        ..ExtractorLimits::DEFAULT
    };
    let spans = extract_with(
        "Never world. world. world. hello. world.",
        EvidencePolicy::DEFAULT,
        limits,
    );
    assert_eq!(
        only(&spans),
        (
            "Never world. world. world. hello. world.",
            SpanContext::Passage
        )
    );
}

#[test]
fn custom_cues_replace_the_english_defaults() {
    let policy = EvidencePolicy {
        cues: ContextCues {
            openers: &["poi"],
            qualifiers: &["prima"],
        },
        ..EvidencePolicy::DEFAULT
    };
    let passage = "world world. Poi hello.";
    let custom = extract_with(passage, policy, ExtractorLimits::DEFAULT);
    assert_eq!(only(&custom).0, passage);
    assert_eq!(only(&extract(passage)).0, "Poi hello.");

    for (passage, custom, english) in [
        (
            "Prima world. Press hello.",
            "Prima world. Press hello.",
            "Press hello.",
        ),
        (
            "Before world. Press hello.",
            "Press hello.",
            "Before world. Press hello.",
        ),
    ] {
        let spans = extract_with(passage, policy, ExtractorLimits::DEFAULT);
        assert_eq!(only(&spans).0, custom);
        assert_eq!(only(&extract(passage)).0, english);
    }
}

#[test]
fn whole_passage_fallback_does_not_restore_a_dangling_opener() {
    let embedder = Embedder::new(TINY_2D);
    let mut corpus = Corpus::new(embedder);
    corpus.insert("Then hello. world. Never world. Press hello.", ());
    let hits = corpus.search(Query::new("hello"), 1).unwrap();
    let limits = ExtractorLimits {
        max_context_sentences: 1,
        ..ExtractorLimits::DEFAULT
    };
    let evidence = EvidenceExtractor::with_settings(&embedder, EvidencePolicy::DEFAULT, limits)
        .unwrap()
        .extract("hello", &hits, EvidenceLimits::new(4, 512))
        .unwrap();
    assert!(evidence.is_abstention());
    assert_eq!(evidence.omitted.unreliable, 2);
}
