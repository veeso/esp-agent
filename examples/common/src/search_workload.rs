//! The corpus and queries for the English and translated search baseline.

use crate::baseline::SEARCH_CASES;
use crate::corpus::CORPUS;

/// Number of entries in a published language edition's `baseline.json`.
pub const TRANSLATION_COUNT: usize = 33;

/// Text to index and query with the baseline search expectations.
#[derive(Debug)]
pub struct SearchWorkload<'a> {
    /// Passages in the same order as the English corpus.
    pub corpus: [&'a str; CORPUS.len()],
    /// Queries in the same order as the baseline search cases.
    pub queries: [&'a str; SEARCH_CASES.len()],
}

impl<'a> SearchWorkload<'a> {
    /// Selects the corpus and queries from a pinned edition's translation of the baseline.
    ///
    /// The file lists the corpus first, then the search queries, then the turn lines.
    /// The turn workload uses the English lines.
    pub const fn translated(texts: &[&'a str; TRANSLATION_COUNT]) -> Self {
        let mut corpus = [""; CORPUS.len()];
        let mut queries = [""; SEARCH_CASES.len()];
        let mut index = 0;
        while index < corpus.len() {
            corpus[index] = texts[index];
            index += 1;
        }
        let mut query = 0;
        while query < queries.len() {
            queries[query] = texts[index + query];
            query += 1;
        }
        Self { corpus, queries }
    }
}

/// The default search workload, with English passages and queries.
pub const ENGLISH_SEARCH: SearchWorkload<'static> = {
    let mut queries = [""; SEARCH_CASES.len()];
    let mut index = 0;
    while index < queries.len() {
        queries[index] = SEARCH_CASES[index].query;
        index += 1;
    }
    SearchWorkload {
        corpus: CORPUS,
        queries,
    }
};
