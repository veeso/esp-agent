//! Checks the behavior that depends on the vocabulary and the scores of potion-2M.

use esp_agent::chunker::{ChunkConfig, ChunkError, Chunker};
use esp_agent::classifier::{MatchDecision, MatchPolicy, SemanticClassifier, UnknownReason};
use esp_agent::model::Embedder;
use esp_agent::ranking::Query;
use esp_agent_bench::MODELS;
use esp_agent_bench::baseline::POTION_BASE_2M;
use esp_agent_bench::corpus::CORPUS;

fn potion() -> esp_agent::model::Model {
    let bench = MODELS
        .iter()
        .find(|bench| bench.spec == POTION_BASE_2M)
        .expect("potion-base-2M is a supported model");
    bench.model
}

#[test]
fn one_token_budget_checks_longer_prefixes_before_reporting_an_offset() {
    let embedder = Embedder::new(potion());
    let config = ChunkConfig::Recursive {
        min_tokens: 0,
        max_tokens: 1,
        overlap_tokens: 0,
        separators: &[],
    };
    let chunker = Chunker::new(&embedder, config).unwrap();
    assert_eq!(
        chunker.split(1, "ok 가").unwrap_err(),
        ChunkError::Unsplittable { offset: 3 }
    );

    let passages = chunker.split(1, "가🫠!").unwrap();
    let texts: Vec<_> = passages.iter().map(|passage| passage.text).collect();
    assert_eq!(texts, ["가🫠", "!"]);
}

fn labels(decision: &MatchDecision<usize>) -> Vec<usize> {
    match decision {
        MatchDecision::Matched(result, _) => vec![result.label],
        MatchDecision::Ambiguous(results, _) => results.iter().map(|r| r.label).collect(),
        MatchDecision::Unknown(..) => Vec::new(),
    }
}

#[test]
fn default_policy_separates_matches_ties_and_unsupported_text()
-> Result<(), Box<dyn std::error::Error>> {
    let embedder = Embedder::new(potion());
    let mut classifier = SemanticClassifier::new(&embedder);
    for (index, text) in CORPUS.iter().enumerate() {
        classifier
            .add_examples(index, &[text])
            .expect("eight labels fit the default limits");
    }
    let strict = MatchPolicy::default();
    let decision = classifier.decide(Query::new("What does a watchdog reset mean?"), &strict)?;
    assert!(matches!(decision, MatchDecision::Matched(..)));
    assert_eq!(labels(&decision), [6]);
    // The baseline's labeled ties lead by 0.122 and 0.048, under the default 0.15. The robot
    // arm sentence trails the crash tie by 0.146, so the classifier offers it too.
    let decision = classifier.decide(Query::new("pump bearing"), &strict)?;
    assert!(matches!(decision, MatchDecision::Ambiguous(..)));
    assert_eq!(labels(&decision), [1, 0]);
    let decision = classifier.decide(Query::new("find out why the device crashed"), &strict)?;
    assert!(matches!(decision, MatchDecision::Ambiguous(..)));
    assert_eq!(labels(&decision), [7, 6, 5]);
    for (input, reason) in [
        (
            "best chocolate cake recipe",
            UnknownReason::BelowMinSimilarity,
        ),
        ("", UnknownReason::EmptyInput),
        ("ᚠᚢᚦ ᚨᚱᚲ", UnknownReason::NoKnownTokens),
    ] {
        assert!(
            matches!(classifier.decide(Query::new(input), &strict)?, MatchDecision::Unknown(r, _) if r == reason),
            "{input}"
        );
    }
    // A looser policy for read-only lookups accepts the nearer pump bearing sentence.
    let lookup = MatchPolicy::default().min_margin(0.12);
    let decision = classifier.decide(Query::new("pump bearing"), &lookup)?;
    assert!(matches!(decision, MatchDecision::Matched(..)));
    assert_eq!(labels(&decision), [1]);
    Ok(())
}
