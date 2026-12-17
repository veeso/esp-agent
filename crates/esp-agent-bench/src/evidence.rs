//! The evidence workload: questions about the manual of a pump controller.
//!
//! The manual has related sections, relevant text among irrelevant text, two similar
//! procedures with different thresholds, identifiers, numbers with units, and questions that it
//! does not answer. [`PumpFixture`] ingests it through the chunker, searches it, and extracts
//! evidence. The expected spans of [`EVIDENCE_CASES`] are fixed in advance, so the report can
//! compare extraction with the search-only baseline.

use esp_agent::Agent;
use esp_agent::chunker::Metadata;
use esp_agent::evidence::{EvidenceExtractor, EvidencePolicy, ExtractorLimits};
use esp_agent::model::Model;
use esp_agent::ranking::Query;
use esp_agent::search::{Corpus, TextHit};

/// The weight of the identifier boost that [`EvidenceMode::SentencesWithIdentifiers`] measures.
pub const IDENTIFIER_WEIGHT: f32 = 0.3;

/// The manual of the `evidence` example firmware, which the host and the board share.
#[doc(hidden)]
#[path = "../../../examples/evidence/src/manual.rs"]
pub mod manual;

pub use manual::{LIMITS, SECTIONS as PUMP_SECTIONS, TEXT as PUMP_MANUAL, TOP_K};

/// What a question must get back.
#[derive(Debug, Clone, Copy)]
pub enum EvidenceExpect {
    /// The top span holds `must` and no returned text holds `must_not`.
    Span {
        /// A contiguous text that the top span must contain.
        must: &'static str,
        /// Texts that the result must not contain.
        must_not: &'static [&'static str],
    },
    /// The manual does not answer the question, so there is no evidence.
    Abstain,
}

/// One question about the manual.
#[derive(Debug, Clone, Copy)]
pub struct EvidenceCase {
    /// Unique name of the case.
    pub label: &'static str,
    /// The question.
    pub query: &'static str,
    /// The expected outcome.
    pub expect: EvidenceExpect,
}

/// The questions, with their expected spans defined in advance.
pub const EVIDENCE_CASES: [EvidenceCase; 9] = [
    EvidenceCase {
        label: "motor-threshold",
        query: "At what motor temperature does the pump stop?",
        expect: EvidenceExpect::Span {
            must: "The controller stops the pump when the motor temperature exceeds 85°C.",
            must_not: &["45°C", "60°C"],
        },
    },
    EvidenceCase {
        label: "error-e42",
        query: "What does error E42 mean?",
        expect: EvidenceExpect::Span {
            must: "The controller stops the pump when the motor temperature exceeds 85°C. Then error E42 is shown on the display.",
            must_not: &["E43"],
        },
    },
    EvidenceCase {
        label: "error-e43",
        query: "What does error E43 mean?",
        expect: EvidenceExpect::Span {
            must: "The controller stops the pump when the water temperature exceeds 45°C. Then error E43 is shown on the display.",
            must_not: &["E42"],
        },
    },
    EvidenceCase {
        label: "free-space",
        query: "How much space is needed around the housing?",
        expect: EvidenceExpect::Span {
            must: "Keep at least 20 cm of free space around the housing.",
            must_not: &["vertical wall", "terminal X1"],
        },
    },
    EvidenceCase {
        label: "seal-prerequisite",
        query: "How often should the impeller seal be replaced?",
        expect: EvidenceExpect::Span {
            must: "Before opening the housing, disconnect the mains supply and wait 5 minutes. Replace the impeller seal every 2000 operating hours.",
            must_not: &["IP54"],
        },
    },
    EvidenceCase {
        label: "firmware-negation",
        query: "How do I start a firmware update?",
        expect: EvidenceExpect::Span {
            must: "Do not update the firmware while the pump is running. Stop the pump from the menu first. Then hold the Mode button for 10 seconds to start the update.",
            must_not: &[],
        },
    },
    EvidenceCase {
        label: "warranty-negation",
        query: "How long is the warranty?",
        expect: EvidenceExpect::Span {
            must: "The warranty covers manufacturing defects for 24 months. It does not cover damage caused by dry running.",
            must_not: &[],
        },
    },
    EvidenceCase {
        label: "no-bluetooth",
        query: "How do I pair the controller with Bluetooth?",
        expect: EvidenceExpect::Abstain,
    },
    EvidenceCase {
        label: "no-price",
        query: "What does the controller cost?",
        expect: EvidenceExpect::Abstain,
    },
];

/// What answers a question: the whole top passage, or extracted evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceMode {
    /// The whole top passage of the search, trimmed. It never abstains.
    SearchOnly,
    /// Sentences ranked by their similarity with the question.
    Sentences,
    /// Sentences ranked by similarity, with the boost for the identifiers of the question.
    SentencesWithIdentifiers,
}

/// The modes the report compares, with the names it prints.
pub const EVIDENCE_MODES: [(&str, EvidenceMode); 3] = [
    ("search-only", EvidenceMode::SearchOnly),
    ("sentences", EvidenceMode::Sentences),
    (
        "sentences+identifiers-0.3",
        EvidenceMode::SentencesWithIdentifiers,
    ),
];

/// The verdict of one case.
#[derive(Debug, Clone, PartialEq)]
pub struct EvidenceResult {
    /// Unique name of the case.
    pub label: &'static str,
    /// Whether the outcome met the expectation.
    pub passed: bool,
    /// The bytes returned: the length of the passage, or the total of the spans.
    pub bytes: usize,
    /// The text that was returned, or why the case failed.
    pub detail: String,
}

/// The pump manual, split by the chunker and stored in a corpus.
#[derive(Debug)]
pub struct PumpFixture {
    agent: Agent,
    corpus: Corpus<Metadata<'static>>,
}

impl PumpFixture {
    /// Splits [`PUMP_MANUAL`] into passages, one section per paragraph, and stores them.
    ///
    /// # Panics
    ///
    /// Panics if the chunker refuses the manual, which a model with a shorter token limit than
    /// the passage budget would cause.
    #[must_use]
    pub fn new(model: Model) -> Self {
        let agent = Agent::new(model);
        let corpus = manual::index(&agent);
        Self { agent, corpus }
    }

    /// Searches the manual for the [`TOP_K`] passages that best answer `query`.
    #[must_use]
    pub fn search(&self, query: &str) -> Vec<TextHit<'_, Metadata<'static>>> {
        self.corpus
            .search(Query::new(query), TOP_K)
            .expect("a semantic search cannot fail")
    }

    /// Creates the extractor of `mode`, or `None` for [`EvidenceMode::SearchOnly`].
    #[must_use]
    pub fn extractor(&self, mode: EvidenceMode) -> Option<EvidenceExtractor> {
        let identifier_weight = match mode {
            EvidenceMode::SearchOnly => return None,
            EvidenceMode::Sentences => 0.0,
            EvidenceMode::SentencesWithIdentifiers => IDENTIFIER_WEIGHT,
        };
        let policy = EvidencePolicy {
            identifier_weight,
            ..EvidencePolicy::DEFAULT
        };
        Some(
            EvidenceExtractor::with_settings(
                self.agent.embedder(),
                policy,
                ExtractorLimits::DEFAULT,
            )
            .expect("the policy and the limits are valid"),
        )
    }

    /// Answers every case of [`EVIDENCE_CASES`] in `mode`.
    #[must_use]
    pub fn run(&self, mode: EvidenceMode) -> Vec<EvidenceResult> {
        self.evaluate(self.extractor(mode).as_ref())
    }

    /// Answers every case with `extractor`, or with the top passage when it is `None`.
    #[must_use]
    pub fn evaluate(&self, extractor: Option<&EvidenceExtractor>) -> Vec<EvidenceResult> {
        EVIDENCE_CASES
            .iter()
            .map(|case| self.answer(case, extractor))
            .collect()
    }

    /// Answers one case.
    fn answer(&self, case: &EvidenceCase, extractor: Option<&EvidenceExtractor>) -> EvidenceResult {
        let hits = self.search(case.query);
        let (texts, problem) = match extractor {
            None => (
                hits.first()
                    .map(|hit| hit.text.trim().to_owned())
                    .into_iter()
                    .collect(),
                None,
            ),
            Some(extractor) => {
                let evidence = extractor
                    .extract(case.query, &hits, LIMITS)
                    .expect("the limits are valid");
                let bytes: usize = evidence.spans.iter().map(|span| span.text.len()).sum();
                // ANCHOR: trace
                let traced = evidence.spans.iter().all(|span| {
                    &PUMP_MANUAL[span.source_range(span.payload.range.start)] == span.text
                });
                // ANCHOR_END: trace
                let problem = if !traced {
                    Some("a span does not match its source range")
                } else if evidence.spans.len() > LIMITS.max_spans || bytes > LIMITS.max_total_bytes
                {
                    Some("the output exceeds its limits")
                } else {
                    None
                };
                (
                    evidence
                        .spans
                        .iter()
                        .map(|span| span.text.to_owned())
                        .collect(),
                    problem,
                )
            }
        };
        let texts: Vec<String> = texts;
        let bytes = texts.iter().map(String::len).sum();
        let top = texts.first();
        let (passed, detail) = match (case.expect, problem, top) {
            (_, Some(problem), _) => (false, problem.to_owned()),
            (EvidenceExpect::Abstain, None, None) => (true, "abstained".to_owned()),
            (EvidenceExpect::Abstain, None, Some(top)) => (false, format!("answered: {top}")),
            (EvidenceExpect::Span { .. }, None, None) => (false, "abstained".to_owned()),
            (EvidenceExpect::Span { must, must_not }, None, Some(top)) => {
                let wrong = must_not
                    .iter()
                    .find(|text| texts.iter().any(|span| span.contains(**text)));
                match wrong {
                    _ if !top.contains(must) => {
                        (false, format!("missing the expected text: {top}"))
                    }
                    Some(text) => (false, format!("returned `{text}`: {texts:?}")),
                    None => (true, top.clone()),
                }
            }
        };
        EvidenceResult {
            label: case.label,
            passed,
            bytes,
            detail,
        }
    }
}

/// Answers every case of [`EVIDENCE_CASES`] in `mode` over the manual embedded with `model`.
#[must_use]
pub fn run_evidence(model: Model, mode: EvidenceMode) -> Vec<EvidenceResult> {
    PumpFixture::new(model).run(mode)
}

#[cfg(test)]
mod tests {
    use esp_agent::evidence::EvidenceLimits;

    use super::*;
    use crate::MODELS;

    fn usem_500k_en() -> Model {
        MODELS[0].model
    }

    #[test]
    fn expected_spans_occur_in_the_manual() {
        for case in &EVIDENCE_CASES {
            if let EvidenceExpect::Span { must, .. } = case.expect {
                assert!(PUMP_MANUAL.contains(must), "{label}", label = case.label);
            }
        }
        assert_eq!(PUMP_MANUAL.split("\n\n").count(), PUMP_SECTIONS.len());
    }

    /// No threshold passes every case with usem-500k-en: "What does the controller cost?" scores
    /// 0.61 against the first sentence of the manual, which names the controller, while the
    /// answerable "How long is the warranty?" scores 0.47. The motor threshold also includes
    /// the restart condition after the error-code continuation, which the fixture disallows.
    #[test]
    fn default_extraction_keeps_the_restart_condition_and_abstains_on_warranty() {
        let results = run_evidence(usem_500k_en(), EvidenceMode::Sentences);
        let failed: Vec<_> = results
            .iter()
            .filter(|r| !r.passed)
            .map(|r| (r.label, r.detail.as_str()))
            .collect();
        let [
            ("motor-threshold", threshold),
            ("warranty-negation", "abstained"),
        ] = failed.as_slice()
        else {
            panic!("unexpected quality failures: {failed:?}");
        };
        assert!(
            threshold.contains("The pump restarts only after the temperature falls below 60°C."),
            "{threshold}"
        );
    }

    #[test]
    fn search_only_baseline_misses_the_concise_and_abstention_cases() {
        let results = run_evidence(usem_500k_en(), EvidenceMode::SearchOnly);
        for label in ["motor-threshold", "free-space", "no-bluetooth", "no-price"] {
            let result = results.iter().find(|r| r.label == label).unwrap();
            assert!(!result.passed, "{label}");
        }
    }

    #[test]
    fn byte_budget_below_a_required_span_reports_instead_of_cutting() {
        let fixture = PumpFixture::new(usem_500k_en());
        let query = "How do I start a firmware update?";
        let hits = fixture.search(query);
        let extractor = fixture.extractor(EvidenceMode::Sentences).unwrap();
        let evidence = extractor
            .extract(query, &hits, EvidenceLimits::new(1, 40))
            .unwrap();
        assert!(evidence.is_abstention() && evidence.omitted.bytes == 1 && evidence.is_truncated());
    }
}
