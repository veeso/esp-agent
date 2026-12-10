//! Ranks firmware-defined labels by meaning and decides on the ranking, to classify text and
//! route requests. Re-exports `esp-agent-classifier`.

#[doc(inline)]
pub use esp_agent_classifier::{
    ClassifiedResult, ClassifierError, ClassifierLimits, Evidence, MatchDecision, MatchPolicy,
    PolicyError, SemanticClassifier, UnknownReason,
};
