//! Example phrases for classifying technical fault reports.

// ANCHOR: faults
use esp_agent::classifier::{ClassifierError, SemanticClassifier};
use esp_agent::model::Embedder;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    Mechanical,
    Electrical,
}

pub(crate) fn fault_classifier(
    embedder: &Embedder,
) -> Result<SemanticClassifier<'_, Fault>, ClassifierError> {
    let mut classifier = SemanticClassifier::new(embedder);
    classifier.add_examples(Fault::Mechanical, &["motor noise", "bearing vibration"])?;
    classifier.add_examples(Fault::Electrical, &["short circuit", "voltage drop"])?;
    Ok(classifier)
}
// ANCHOR_END: faults
