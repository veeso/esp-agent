//! The exact-term workload: passages that differ only in an error code, a pin, or a unit.
//!
//! A static embedding model represents such tokens poorly, so this workload shows what a
//! lexical index adds to semantic search. Indexes of [`EXACT_CASES`] refer to
//! [`EXACT_CORPUS`].

use crate::baseline::{CaseKind, SearchCase, SearchExpect};

/// Three error codes with conflicting causes and three passages that differ in a number or unit.
pub const EXACT_CORPUS: [&str; 6] = [
    "Error E41 indicates a motor communication failure. Inspect the wiring.",
    "Error E42 indicates excessive motor temperature. Allow the motor to cool before restarting.",
    "Error E43 indicates excessive water temperature. Check the heating element.",
    "Connect the display data line to GPIO 21.",
    "Connect the display clock line to GPIO 22.",
    "Replace the bearing when vibration rises above 7 mm/s.",
];

/// Queries that name a code or a pin, and a paraphrase that shares no technical terms with its passage.
pub const EXACT_CASES: [SearchCase; 4] = [
    SearchCase {
        label: "error-e42",
        kind: CaseKind::Ranking,
        query: "error E42",
        expect: SearchExpect::Top(1),
    },
    SearchCase {
        label: "meaning-e41",
        kind: CaseKind::Ranking,
        query: "What does E41 mean?",
        expect: SearchExpect::Top(0),
    },
    SearchCase {
        label: "gpio-22",
        kind: CaseKind::Ranking,
        query: "what is on GPIO 22",
        expect: SearchExpect::Top(4),
    },
    SearchCase {
        label: "engine-hot",
        kind: CaseKind::Ranking,
        query: "The engine is getting too hot",
        expect: SearchExpect::Top(1),
    },
];
