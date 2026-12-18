//! A vector index with BM25 postings, for callers that compute their own vectors.

use alloc::vec::Vec;

use crate::fusion;
use crate::index::{Hit, Index};
use crate::lexical::{LexicalConfig, LexicalIndex, LexicalScratch};
use crate::query::{Predicate, Query};
use crate::ranking::SearchError;

/// A vector [`Index`] and a [`LexicalIndex`] that grow together, one row per inserted text.
///
/// Insert a text with its precomputed vector and a payload, and the vector row, the BM25
/// postings, and the payload stay aligned by construction. The index keeps the lowercased terms
/// of each text and never the text itself. Search it with a [`Query`], which picks the ranking:
/// semantic, lexical, or a hybrid fusion of both.
///
/// ```rust,ignore
/// use esp_agent::ranking::{HybridIndex, LexicalConfig, Query, Ranking};
///
/// let mut index = HybridIndex::new(embedder.dim(), LexicalConfig::default());
/// let text = "Error E42: motor overheating";
/// index.insert(&embedder.embed(text), text, 42_u16);
/// let hits = index.search(
///     &embedder.embed(input),
///     Query::new(input).with_ranking(Ranking::hybrid(0.7)),
///     3,
/// )?;
/// ```
#[derive(Debug, Clone)]
pub struct HybridIndex<T> {
    index: Index<T>,
    lexical: LexicalIndex,
}

impl<T> HybridIndex<T> {
    /// Creates an empty index of vectors with `dim` components.
    #[must_use]
    pub const fn new(dim: usize, config: LexicalConfig) -> Self {
        Self {
            index: Index::new(dim),
            lexical: LexicalIndex::new(config),
        }
    }

    /// Creates an empty index that can hold `capacity` rows without reallocating its vectors.
    #[must_use]
    pub fn with_capacity(dim: usize, config: LexicalConfig, capacity: usize) -> Self {
        Self {
            index: Index::with_capacity(dim, capacity),
            lexical: LexicalIndex::new(config),
        }
    }

    /// Returns the vector index.
    #[must_use]
    pub const fn index(&self) -> &Index<T> {
        &self.index
    }

    /// Returns the BM25 postings.
    #[must_use]
    pub const fn lexical_index(&self) -> &LexicalIndex {
        &self.lexical
    }

    /// Returns the number of rows.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.index.len()
    }

    /// Returns `true` when the index holds no rows.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Appends a row: the vector of `text`, its terms, and a `payload`.
    ///
    /// # Panics
    ///
    /// Panics if `vector.len()` is not equal to the dimension of the index.
    pub fn insert(&mut self, vector: &[f32], text: &str, payload: T) {
        self.index.insert(vector, payload);
        self.lexical.insert(text);
    }

    /// Returns the `top_k` rows that answer `query`, best first.
    ///
    /// `vector` is the embedded query text. A lexical ranking ignores it. Hits borrow the
    /// index, never the query. See [`search_into`](Self::search_into) for the ranking rules.
    ///
    /// # Errors
    ///
    /// Returns the [`SearchError`] of a ranking that cannot run, before anything is scored.
    ///
    /// # Panics
    ///
    /// Panics if `vector.len()` is not equal to the dimension of the index while the ranking
    /// scores meaning, `top_k` is not zero, and the index holds rows.
    pub fn search<F, H>(
        &self,
        vector: &[f32],
        query: Query<'_, T, F, H>,
        top_k: usize,
    ) -> Result<Vec<Hit<'_, T>>, SearchError>
    where
        F: Predicate<T>,
        H: Predicate<T>,
    {
        let mut hits = Vec::new();
        self.search_into(vector, query, top_k, &mut LexicalScratch::new(), &mut hits)?;
        Ok(hits)
    }

    /// Replaces the contents of `hits` with the `top_k` rows that answer `query`, best first.
    ///
    /// The ranking is validated first, so a configuration error comes back for an empty index
    /// and a `top_k` of zero too, and leaves `hits` untouched. A semantic ranking keeps zero and
    /// negative cosine scores. A lexical or hybrid ranking keeps at most `max(top_k, candidates)`
    /// positive scores per branch, with BM25 computed using corpus-wide statistics. Lexical
    /// ranking returns raw BM25 scores. Weighted fusion divides BM25 by the best retained lexical
    /// score before combining it with cosine similarity. Reciprocal-rank fusion sums the
    /// reciprocal contributions `1 / (k + rank)` from the retained branches, using one-based
    /// ranks. The filter runs before the branches choose, and the hint runs once per eligible row
    /// and puts the hinted retained rows first. Equal scores keep insertion order. A
    /// [word-overlap](crate::Ranking::word_overlap) ranking is not supported.
    ///
    /// A warm `scratch` and a `hits` with room for `top_k` hits make the call allocation-free.
    ///
    /// # Errors
    ///
    /// Returns [`SearchError::InvalidWeight`] or [`SearchError::UnsupportedRanking`].
    ///
    /// # Panics
    ///
    /// Panics if `vector.len()` is not equal to the dimension of the index while the ranking
    /// scores meaning, `top_k` is not zero, and the index holds rows.
    pub fn search_into<'i, F, H>(
        &'i self,
        vector: &[f32],
        query: Query<'_, T, F, H>,
        top_k: usize,
        scratch: &mut LexicalScratch,
        hits: &mut Vec<Hit<'i, T>>,
    ) -> Result<(), SearchError>
    where
        F: Predicate<T>,
        H: Predicate<T>,
    {
        fusion::search_into(
            self.index.rows(),
            Some(&self.lexical),
            Some(vector),
            &query,
            top_k,
            scratch,
            hits,
        )
    }
}
