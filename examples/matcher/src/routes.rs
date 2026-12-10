//! Example phrases for routing requests to diagnostics, manuals, or device control.

// ANCHOR: routes
use esp_agent::classifier::{ClassifierError, MatchPolicy, SemanticClassifier};
use esp_agent::model::Embedder;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    Diagnostics,
    ManualLookup,
    DeviceControl,
}

pub(crate) const POLICY: MatchPolicy = MatchPolicy::DEFAULT;

pub(crate) fn route_classifier(
    embedder: &Embedder,
) -> Result<SemanticClassifier<'_, Route>, ClassifierError> {
    let mut classifier = SemanticClassifier::new(embedder);
    classifier.add_examples(
        Route::Diagnostics,
        &["run a self test", "check the error log"],
    )?;
    classifier.add_examples(
        Route::ManualLookup,
        &[
            "how do I replace the filter",
            "show the maintenance instructions",
        ],
    )?;
    classifier.add_examples(
        Route::DeviceControl,
        &["turn on the pump", "set the fan speed"],
    )?;
    Ok(classifier)
}
// ANCHOR_END: routes
