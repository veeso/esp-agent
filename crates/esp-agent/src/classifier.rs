//! Ranks firmware-defined labels by meaning, to classify text and route requests.
//! Re-exports `esp-agent-classifier`.

#[doc(inline)]
pub use esp_agent_classifier::{
    ClassifiedResult, ClassifierError, ClassifierLimits, SemanticClassifier,
};
