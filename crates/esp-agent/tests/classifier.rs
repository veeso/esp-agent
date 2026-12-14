//! Checks classification and routing with the usem-500k-en model of the example firmware.

use esp_agent::classifier::{ClassifierError, MatchDecision, PolicyError, UnknownReason};
use esp_agent::model::{Embedder, Model, model};

static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");

#[path = "../../../examples/classification/src/faults.rs"]
mod faults;
use faults::{Fault, fault_classifier};

#[path = "../../../examples/matcher/src/routes.rs"]
mod routes;
use routes::{POLICY, Route, route_classifier};

#[test]
fn fault_paraphrases_rank_their_label_first() -> Result<(), ClassifierError> {
    let embedder = Embedder::new(USEM);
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
    let embedder = Embedder::new(USEM);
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

// The best score is 0.136, so no route comes close.
const OFF_TOPIC: &str = "best chocolate cake recipe";
// Device control scores 0.811 and manual lookup 0.734, a lead of 0.077 under the default 0.15.
const BETWEEN_ROUTES: &str = "show the pump instructions";

#[test]
fn example_routes_match_clarify_or_reject() -> Result<(), PolicyError> {
    let embedder = Embedder::new(USEM);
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
