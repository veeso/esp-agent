//! Checks classification and routing with the usem-500k-en model of the example firmware.

use std::error::Error;

use esp_agent::Embedder;
use esp_agent::classifier::{MatchDecision, SemanticClassifier, UnknownReason};
use esp_agent::model::{Model, model};
use esp_agent::ranking::{LexicalConfig, Query, Ranking};

static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");

#[path = "../../../examples/classification/src/faults.rs"]
mod faults;
use faults::{Fault, fault_classifier};

#[path = "../../../examples/matcher/src/routes.rs"]
mod routes;
use routes::{POLICY, Route, route_classifier};

#[test]
fn fault_paraphrases_rank_their_label_first() -> Result<(), Box<dyn Error>> {
    let embedder = Embedder::new(USEM);
    let classifier = fault_classifier(&embedder)?;
    let ranked = classifier.classify(Query::new("The bearing is making a strange noise"), 2)?;
    assert_eq!(ranked.len(), 2);
    assert_eq!(ranked[0].label, Fault::Mechanical);
    assert!(ranked[0].score > ranked[1].score + 0.3, "{ranked:?}");
    let exact = classifier.classify(Query::new("voltage drop"), 1)?;
    assert_eq!(exact[0].label, Fault::Electrical);
    assert_eq!(format!("{:.3}", exact[0].score), "1.000");
    let electrical =
        classifier.classify(Query::new("the breaker trips and the voltage falls"), 1)?;
    assert_eq!(electrical[0].label, Fault::Electrical);
    Ok(())
}

#[test]
fn requests_route_to_their_destination() -> Result<(), Box<dyn Error>> {
    let embedder = Embedder::new(USEM);
    let router = route_classifier(&embedder)?;
    let route = router.classify(Query::new("switch the pump off"), 1)?;
    assert_eq!(route[0].label, Route::DeviceControl);
    for (request, expected) in [
        ("show me the last error codes", Route::Diagnostics),
        (
            "where are the instructions for cleaning the filter",
            Route::ManualLookup,
        ),
    ] {
        assert_eq!(
            router.classify(Query::new(request), 1)?[0].label,
            expected,
            "{request}"
        );
    }
    Ok(())
}

// The best score is 0.136, so no route comes close.
const OFF_TOPIC: &str = "best chocolate cake recipe";
// Device control scores 0.811 and manual lookup 0.734, a lead of 0.077 under the default 0.15.
const BETWEEN_ROUTES: &str = "show the pump instructions";

#[test]
fn example_routes_match_clarify_or_reject() -> Result<(), Box<dyn Error>> {
    let embedder = Embedder::new(USEM);
    let classifier = route_classifier(&embedder).expect("route examples fit the default limits");
    let MatchDecision::Matched(result, _) =
        classifier.decide(Query::new("turn on the pump"), &POLICY)?
    else {
        panic!("an example phrase must match its route")
    };
    assert_eq!(result.label, Route::DeviceControl);
    assert!(matches!(
        classifier.decide(Query::new(OFF_TOPIC), &POLICY)?,
        MatchDecision::Unknown(UnknownReason::BelowMinSimilarity, _)
    ));
    let MatchDecision::Ambiguous(results, _) =
        classifier.decide(Query::new(BETWEEN_ROUTES), &POLICY)?
    else {
        panic!("a request between two routes must be ambiguous")
    };
    let routes: Vec<Route> = results.iter().map(|r| r.label).collect();
    assert_eq!(routes, [Route::DeviceControl, Route::ManualLookup]);
    Ok(())
}

#[test]
fn hybrid_ranking_favors_the_named_error_code() -> Result<(), Box<dyn Error>> {
    // ANCHOR: classify_hybrid
    let embedder = Embedder::new(USEM);
    let mut classifier =
        SemanticClassifier::new(&embedder).with_lexical_index(LexicalConfig::default())?;
    classifier.add_examples(42_u16, &["water error E42"])?;
    classifier.add_examples(43_u16, &["motor error E43"])?;
    classifier.add_examples(0_u16, &["motor service manual"])?;
    let query = Query::new("motor error E42")
        .with_ranking(Ranking::hybrid(0.7))
        .filter(|label: &u16| *label != 0);
    let labels = classifier.classify(query, 2)?;
    // ANCHOR_END: classify_hybrid
    assert_eq!(labels[0].label, 42);
    let semantic =
        classifier.classify(Query::new("motor error E42").filter(|label| *label != 0), 2)?;
    assert_eq!(semantic[0].label, 43);
    // Measured scores: semantic 0.7925 vs 0.790, weighted 0.853 vs 0.749.
    assert!((semantic[0].score - 0.7925).abs() < 5e-4 && (semantic[1].score - 0.790).abs() < 5e-4);
    assert!((labels[0].score - 0.853).abs() < 5e-4 && (labels[1].score - 0.749).abs() < 5e-4);
    Ok(())
}
