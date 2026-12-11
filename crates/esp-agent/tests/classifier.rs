//! Checks classification and routing with the potion-2M model of the example firmware.

use esp_agent::classifier::{
    ClassifierError, MatchDecision, MatchPolicy, PolicyError, SemanticClassifier, UnknownReason,
};
use esp_agent::model::{Embedder, Model, model};

static POTION: Model = model!("../../examples/common/model");

#[path = "../../../examples/classification/src/faults.rs"]
mod faults;
use faults::{Fault, fault_classifier};

#[path = "../../../examples/matcher/src/routes.rs"]
mod routes;
use routes::{POLICY, Route, route_classifier};

#[test]
fn fault_paraphrases_rank_their_label_first() -> Result<(), ClassifierError> {
    let embedder = Embedder::new(POTION);
    let classifier = fault_classifier(&embedder)?;
    let ranked = classifier.classify("The bearing is making a strange noise", 2);
    assert_eq!(ranked.len(), 2);
    assert_eq!(ranked[0].label, Fault::Mechanical);
    assert!(ranked[0].score > ranked[1].score + 0.3, "{ranked:?}");
    let exact = classifier.classify("voltage drop", 1);
    assert_eq!(exact[0].label, Fault::Electrical);
    assert_eq!(format!("{:.3}", exact[0].score), "1.000");
    let electrical = classifier.classify("the breaker trips and the voltage falls", 1);
    assert_eq!(electrical[0].label, Fault::Electrical);
    Ok(())
}

#[test]
fn requests_route_to_their_destination() -> Result<(), ClassifierError> {
    let embedder = Embedder::new(POTION);
    let router = route_classifier(&embedder)?;
    let route = router.classify("switch the pump off", 1);
    assert_eq!(route[0].label, Route::DeviceControl);
    for (request, expected) in [
        ("show me the last error codes", Route::Diagnostics),
        (
            "where are the instructions for cleaning the filter",
            Route::ManualLookup,
        ),
    ] {
        assert_eq!(router.classify(request, 1)[0].label, expected, "{request}");
    }
    Ok(())
}

#[path = "../../../examples/common/src/corpus.rs"]
#[expect(
    dead_code,
    reason = "this test needs only the corpus, not its result count"
)]
mod corpus;
use corpus::CORPUS;

fn labels(decision: &MatchDecision<usize>) -> Vec<usize> {
    match decision {
        MatchDecision::Matched(result, _) => vec![result.label],
        MatchDecision::Ambiguous(results, _) => results.iter().map(|r| r.label).collect(),
        MatchDecision::Unknown(..) => Vec::new(),
    }
}

#[test]
fn default_policy_separates_matches_ties_and_unsupported_text() -> Result<(), PolicyError> {
    let embedder = Embedder::new(POTION);
    let mut classifier = SemanticClassifier::new(&embedder);
    for (index, text) in CORPUS.iter().enumerate() {
        classifier
            .add_examples(index, &[text])
            .expect("eight labels fit the default limits");
    }
    let strict = MatchPolicy::default();
    let decision = classifier.decide("What does a watchdog reset mean?", &strict)?;
    assert!(matches!(decision, MatchDecision::Matched(..)));
    assert_eq!(labels(&decision), [6]);
    // The baseline's labeled ties lead by 0.122 and 0.048, under the default 0.15. The robot
    // arm sentence trails the crash tie by 0.146, so the classifier offers it too.
    let decision = classifier.decide("pump bearing", &strict)?;
    assert!(matches!(decision, MatchDecision::Ambiguous(..)));
    assert_eq!(labels(&decision), [1, 0]);
    let decision = classifier.decide("find out why the device crashed", &strict)?;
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
            matches!(classifier.decide(input, &strict)?, MatchDecision::Unknown(r, _) if r == reason),
            "{input}"
        );
    }
    // A looser policy for read-only lookups accepts the nearer pump bearing sentence.
    let lookup = MatchPolicy::default().min_margin(0.12);
    let decision = classifier.decide("pump bearing", &lookup)?;
    assert!(matches!(decision, MatchDecision::Matched(..)));
    assert_eq!(labels(&decision), [1]);
    Ok(())
}

// The best score is 0.102, so no route comes close.
const OFF_TOPIC: &str = "best chocolate cake recipe";
// Device control scores 0.809 and manual lookup 0.733, a lead of 0.077 under the default 0.15.
const BETWEEN_ROUTES: &str = "show the pump instructions";

#[test]
fn example_routes_match_clarify_or_reject() -> Result<(), PolicyError> {
    let embedder = Embedder::new(POTION);
    let classifier = route_classifier(&embedder).expect("route examples fit the default limits");
    let MatchDecision::Matched(result, _) = classifier.decide("turn on the pump", &POLICY)? else {
        panic!("an example phrase must match its route")
    };
    assert_eq!(result.label, Route::DeviceControl);
    assert!(matches!(
        classifier.decide(OFF_TOPIC, &POLICY)?,
        MatchDecision::Unknown(UnknownReason::BelowMinSimilarity, _)
    ));
    let MatchDecision::Ambiguous(results, _) = classifier.decide(BETWEEN_ROUTES, &POLICY)? else {
        panic!("a request between two routes must be ambiguous")
    };
    let routes: Vec<Route> = results.iter().map(|r| r.label).collect();
    assert_eq!(routes, [Route::DeviceControl, Route::ManualLookup]);
    Ok(())
}
