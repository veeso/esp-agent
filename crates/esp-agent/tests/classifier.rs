//! Checks classification and routing with the potion-2M model of the example firmware.

use esp_agent::classifier::{ClassifierError, SemanticClassifier};
use esp_agent::model::{Embedder, Model, model};

static POTION: Model = model!("../../examples/common/model");

#[path = "../../../examples/classification/src/faults.rs"]
mod faults;
use faults::{Fault, fault_classifier};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Diagnostics,
    ManualLookup,
    DeviceControl,
}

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
    let mut router = SemanticClassifier::new(&embedder);
    router.add_examples(
        Route::Diagnostics,
        &["run a self test", "check the error log"],
    )?;
    router.add_examples(
        Route::ManualLookup,
        &[
            "how do I replace the filter",
            "show the maintenance instructions",
        ],
    )?;
    router.add_examples(
        Route::DeviceControl,
        &["turn on the pump", "set the fan speed"],
    )?;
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
