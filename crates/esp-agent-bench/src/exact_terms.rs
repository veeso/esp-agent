//! The exact-term workload: passages that differ only in an error code, a pin, or a unit.
//!
//! A static embedding model represents such tokens poorly, so this workload shows what a
//! lexical index adds to semantic search. Indexes of [`EXACT_CASES`] refer to
//! [`EXACT_CORPUS`].

use crate::baseline::{CaseKind, SearchCase, SearchExpect};
pub use crate::exact_terms_data::EXACT_CORPUS;
use crate::exact_terms_data::EXACT_QUERIES;

/// Queries that name a code or a pin, and a paraphrase that shares no technical terms with its passage.
pub const EXACT_CASES: [SearchCase; 4] = [
    SearchCase {
        label: "error-e42",
        kind: CaseKind::Ranking,
        query: EXACT_QUERIES[0],
        expect: SearchExpect::Top(1),
    },
    SearchCase {
        label: "meaning-e41",
        kind: CaseKind::Ranking,
        query: EXACT_QUERIES[1],
        expect: SearchExpect::Top(0),
    },
    SearchCase {
        label: "gpio-22",
        kind: CaseKind::Ranking,
        query: EXACT_QUERIES[2],
        expect: SearchExpect::Top(4),
    },
    SearchCase {
        label: "engine-hot",
        kind: CaseKind::Ranking,
        query: EXACT_QUERIES[3],
        expect: SearchExpect::Top(1),
    },
];
