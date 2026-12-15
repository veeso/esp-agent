//! Example phrases for classifying technical fault reports.

// ANCHOR: faults
use esp_agent::Agent;
use esp_agent::classifier::{ClassifierError, SemanticClassifier};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    Mechanical,
    Electrical,
}

pub(crate) fn fault_classifier(
    agent: &Agent,
) -> Result<SemanticClassifier<Fault>, ClassifierError> {
    let mut classifier = agent.classifier();
    classifier.add_examples(Fault::Mechanical, &["motor noise", "bearing vibration"])?;
    classifier.add_examples(Fault::Electrical, &["short circuit", "voltage drop"])?;
    Ok(classifier)
}
// ANCHOR_END: faults
