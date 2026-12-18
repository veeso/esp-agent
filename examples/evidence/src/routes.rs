//! Sends device actions away from the manual, so only questions reach the evidence extractor.

// ANCHOR: routes
use esp_agent::Embedder;
use esp_agent::classifier::{ClassifierError, MatchDecision, MatchPolicy, SemanticClassifier};
use esp_agent::ranking::Query;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    ManualQuestion,
    DeviceAction,
}

const ACTIONS: &[&str] = &[
    "turn on the pump",
    "turn off the pump",
    "set the flow rate",
    "update the firmware",
];

pub fn route_classifier(embedder: &Embedder) -> Result<SemanticClassifier<Route>, ClassifierError> {
    let mut classifier = SemanticClassifier::new(embedder);
    classifier.add_examples(
        Route::ManualQuestion,
        &[
            "what does this error mean",
            "how often should the filter be cleaned",
            "when does the motor shut down",
        ],
    )?;
    classifier.add_examples(Route::DeviceAction, ACTIONS)?;
    Ok(classifier)
}

/// Returns `true` when the line is a clear request to act on the device.
pub fn is_device_action(classifier: &SemanticClassifier<Route>, line: &str) -> bool {
    // Similarity to an action is not enough: require a leading verb from the console's command
    // vocabulary, and let explicit questions reach the manual.
    let Some(verb) = line.split_whitespace().next() else {
        return false;
    };
    if line.trim_end().ends_with('?')
        || !ACTIONS.iter().any(|action| {
            action
                .split_whitespace()
                .next()
                .is_some_and(|word| word.eq_ignore_ascii_case(verb))
        })
    {
        return false;
    }
    matches!(
        classifier.decide(Query::new(line), &MatchPolicy::DEFAULT),
        Ok(MatchDecision::Matched(route, _)) if route.label == Route::DeviceAction
    )
}
// ANCHOR_END: routes
