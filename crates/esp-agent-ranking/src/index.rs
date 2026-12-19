//! A brute-force in-memory vector index with a payload per entry.

use alloc::collections::TryReserveError;
use alloc::vec::Vec;
use core::cell::Cell;
use core::cmp::Ordering;

/// The rank and score one branch of a lexical or hybrid ranking gave an entry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Component {
    /// Position of the entry among the candidates of the branch, starting at one.
    pub rank: usize,
    /// The score of the branch: cosine similarity for the semantic branch and BM25 for the
    /// lexical branch.
    pub score: f32,
}

/// A stored vector with its payload, found by [`Index::search`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit<'a, T> {
    /// Cosine similarity between the query and the stored vector.
    ///
    /// A hybrid search reports the fused score and a lexical search the BM25 score.
    pub score: f32,
    /// Insertion position of the entry, starting at zero.
    pub index: usize,
    /// The payload stored with the vector.
    pub payload: &'a T,
    /// The semantic branch of a hybrid search, when the entry was among its candidates.
    ///
    /// `None` for [`Index::search`] and for semantic and lexical queries.
    pub semantic: Option<Component>,
    /// The lexical branch of a lexical or hybrid search, when the entry was among its
    /// candidates.
    ///
    /// `None` for [`Index::search`] and for semantic queries.
    pub lexical: Option<Component>,
}

/// A query vector with the norms that scoring every entry needs.
#[derive(Debug)]
pub(crate) struct CosineQuery<'q> {
    vector: &'q [f32],
    squared_norm: f32,
    norm: f32,
    /// The norm in `f64`, computed the first time a squared norm under- or overflows.
    wide_norm: Cell<Option<f64>>,
}

impl<'q> CosineQuery<'q> {
    pub(crate) fn new(vector: &'q [f32]) -> Self {
        let squared_norm = dot(vector.iter().copied(), vector.iter().copied());
        Self {
            vector,
            squared_norm,
            norm: libm::sqrtf(squared_norm),
            wide_norm: Cell::new(None),
        }
    }
}

/// The two ways a table of vectors is stored.
#[derive(Debug, Clone, Copy)]
enum Vectors<'a> {
    /// `f32` values in native layout.
    F32(&'a [f32]),
    /// `f32` values as four little-endian bytes each, at any alignment.
    LeBytes(&'a [u8]),
}

/// A borrowed table of vectors with a payload each, which scores its rows against a query.
///
/// The vectors are `f32` values or little-endian bytes of `f32` values, so a table in flash
/// is searched in place without a copy and at any alignment. Both representations give
/// bit-identical scores.
#[derive(Debug)]
pub struct Rows<'a, T> {
    dim: usize,
    vectors: Vectors<'a>,
    payloads: &'a [T],
}

impl<T> Clone for Rows<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Rows<'_, T> {}

impl<'a, T> Rows<'a, T> {
    /// Views `vectors` as `payloads.len()` rows of `dim` floats, row `i` belonging to `payloads[i]`.
    ///
    /// # Panics
    ///
    /// Panics unless `vectors.len()` is `dim * payloads.len()`.
    #[must_use]
    pub fn new(dim: usize, vectors: &'a [f32], payloads: &'a [T]) -> Self {
        assert!(
            dim.checked_mul(payloads.len()) == Some(vectors.len()),
            "rows must hold `dim` floats per payload"
        );
        Self {
            dim,
            vectors: Vectors::F32(vectors),
            payloads,
        }
    }

    /// Views little-endian `vectors` as `payloads.len()` rows of `dim` floats.
    ///
    /// The bytes need no alignment.
    ///
    /// # Panics
    ///
    /// Panics unless `vectors.len()` is `dim * 4 * payloads.len()`.
    #[must_use]
    pub fn from_le_bytes(dim: usize, vectors: &'a [u8], payloads: &'a [T]) -> Self {
        assert!(
            dim.checked_mul(4)
                .and_then(|row| row.checked_mul(payloads.len()))
                == Some(vectors.len()),
            "rows must hold `dim` floats per payload"
        );
        Self {
            dim,
            vectors: Vectors::LeBytes(vectors),
            payloads,
        }
    }

    /// Returns the number of components in every row.
    #[must_use]
    pub const fn dim(&self) -> usize {
        self.dim
    }

    /// Returns the number of rows.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.payloads.len()
    }

    /// Returns `true` when there are no rows.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.payloads.is_empty()
    }

    /// Replaces the contents of `hits` with the `k` best eligible entries for `query`.
    ///
    /// Entries whose payload fails `eligible` are skipped before they are scored, so they
    /// never compete for a place. Among the eligible ones, entries that pass `preferred`
    /// rank ahead of the rest, then the order is descending score and ascending insertion
    /// position.
    ///
    /// # Panics
    ///
    /// Panics if `query.len()` is not equal to [`dim`](Self::dim).
    pub fn search_filtered_into<E, P>(
        &self,
        query: &[f32],
        k: usize,
        eligible: E,
        preferred: P,
        hits: &mut Vec<Hit<'a, T>>,
    ) where
        E: Fn(&T) -> bool,
        P: Fn(&T) -> bool,
    {
        assert_eq!(query.len(), self.dim, "query must have `dim` components");
        hits.clear();
        let limit = k.min(self.len());
        if limit == 0 {
            return;
        }
        hits.reserve(limit);
        // Keep ordinary hits before preferred hits so the boundary records each
        // hint decision without extra storage or calling the predicate during sorting.
        let mut ordinary = 0;

        let query = CosineQuery::new(query);
        let mut heapified = false;
        for (index, payload) in self.payloads.iter().enumerate() {
            if !eligible(payload) {
                continue;
            }
            let hit = Hit {
                score: self.cosine(&query, index),
                index,
                payload,
                semantic: None,
                lexical: None,
            };
            let hinted = preferred(payload);
            if hits.len() < limit {
                hits.push(hit);
                if !hinted {
                    let last = hits.len() - 1;
                    hits.swap(ordinary, last);
                    ordinary += 1;
                }
                continue;
            }

            // Only the group containing the worst hit needs a heap.
            if ordinary == 0 && !hinted {
                continue;
            }
            let heap_len = if ordinary == 0 { limit } else { ordinary };
            let heap = &mut hits[..heap_len];
            if !heapified {
                for root in (0..heap_len / 2).rev() {
                    sift_down(heap, root, rank);
                }
                heapified = true;
            }
            if hinted && ordinary > 0 {
                // Evict the worst ordinary hit and extend the preferred suffix.
                ordinary -= 1;
                heap.swap(0, ordinary);
                heap[ordinary] = hit;
                sift_down(&mut heap[..ordinary], 0, rank);
                // Once the last ordinary hit leaves, the preferred group takes over.
                heapified = ordinary > 0;
            } else if rank(&hit, &heap[0]).is_lt() {
                heap[0] = hit;
                sift_down(heap, 0, rank);
            }
        }
        hits[..ordinary].sort_unstable_by(rank);
        hits[ordinary..].sort_unstable_by(rank);
        hits.rotate_left(ordinary);
    }

    /// Returns the payload of row `index`.
    pub(crate) fn payload(&self, index: usize) -> &'a T {
        &self.payloads[index]
    }

    /// Returns the cosine similarity between `query` and row `index`.
    pub(crate) fn cosine(&self, query: &CosineQuery<'_>, index: usize) -> f32 {
        debug_assert_eq!(query.vector.len(), self.dim);
        match self.vectors {
            Vectors::F32(vectors) => {
                let row = &vectors[index * self.dim..(index + 1) * self.dim];
                cosine_row(query, row.iter().copied())
            }
            Vectors::LeBytes(vectors) => {
                let row = &vectors[index * self.dim * 4..(index + 1) * self.dim * 4];
                cosine_row(
                    query,
                    row.as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| f32::from_le_bytes(*b)),
                )
            }
        }
    }
}

/// Returns the cosine similarity between `query` and a row of floats.
fn cosine_row<R>(query: &CosineQuery<'_>, row: R) -> f32
where
    R: Iterator<Item = f32> + Clone,
{
    let row_squared_norm = dot(row.clone(), row.clone());
    let score = if query.squared_norm.is_normal() && row_squared_norm.is_normal() {
        normalized_dot(
            query.vector.iter().copied(),
            row,
            query.norm * libm::sqrtf(row_squared_norm),
        )
    } else {
        // Squared norms can underflow or overflow in f32.
        let query_norm = match query.wide_norm.get() {
            Some(norm) => norm,
            None => {
                let norm = libm::sqrt(wide_dot(
                    query.vector.iter().copied(),
                    query.vector.iter().copied(),
                ));
                query.wide_norm.set(Some(norm));
                norm
            }
        };
        let denominator = query_norm * libm::sqrt(wide_dot(row.clone(), row.clone()));
        if denominator == 0.0 {
            0.0
        } else {
            (wide_dot(query.vector.iter().copied(), row) / denominator) as f32
        }
    };
    // Canonicalize signed zero so equally close candidates tie.
    score + 0.0
}

/// Stores vectors with a payload each and returns the ones closest to a query.
///
/// Every vector has [`dim`](Self::dim) components. The vectors live in one contiguous
/// buffer of `len * dim` floats, next to a list of payloads, and a search scores every
/// entry by cosine similarity, so it works for the few hundred entries that fit in the
/// memory of a chip. Scores are cosine similarities, not raw dot products, so they stay
/// correct for vectors that are not unit length.
///
/// Hits come back by descending score. Entries with equal scores keep their insertion
/// order, so a search is deterministic and a `k` that cuts through a tie keeps the
/// earliest entries.
#[derive(Debug, Clone)]
pub struct Index<T> {
    dim: usize,
    /// `len * dim` floats; row `i` belongs to `payloads[i]`.
    vectors: Vec<f32>,
    payloads: Vec<T>,
}

impl<T> Index<T> {
    /// Creates an empty index of vectors with `dim` components.
    #[must_use]
    pub const fn new(dim: usize) -> Self {
        Self {
            dim,
            vectors: Vec::new(),
            payloads: Vec::new(),
        }
    }

    /// Creates an empty index that can hold `capacity` entries without reallocating.
    #[must_use]
    pub fn with_capacity(dim: usize, capacity: usize) -> Self {
        Self {
            dim,
            vectors: Vec::with_capacity(dim.saturating_mul(capacity)),
            payloads: Vec::with_capacity(capacity),
        }
    }

    /// Returns the number of components in every vector.
    #[must_use]
    pub const fn dim(&self) -> usize {
        self.dim
    }

    /// Returns the number of entries.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.payloads.len()
    }

    /// Returns `true` when the index holds no entries.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.payloads.is_empty()
    }

    /// Reserves space for `additional` entries before an atomic batch insertion.
    ///
    /// # Errors
    ///
    /// Returns the [`TryReserveError`] of the first reservation that fails. The entries
    /// remain unchanged.
    #[doc(hidden)]
    pub fn try_reserve(&mut self, additional: usize) -> Result<(), TryReserveError> {
        self.vectors
            .try_reserve(self.dim.saturating_mul(additional))?;
        self.payloads.try_reserve(additional)
    }

    /// Appends `vector` with its `payload`.
    ///
    /// # Panics
    ///
    /// Panics if `vector.len()` is not equal to [`dim`](Self::dim).
    pub fn insert(&mut self, vector: &[f32], payload: T) {
        assert_eq!(vector.len(), self.dim, "vector must have `dim` components");
        self.vectors.extend_from_slice(vector);
        self.payloads.push(payload);
    }

    /// Returns the `k` entries closest to `query`, best first.
    ///
    /// Fewer than `k` hits come back when the index holds fewer entries, and none when
    /// `k` is zero. A query of all zeros scores every entry `0.0`, so the hits are the
    /// first entries in insertion order.
    ///
    /// # Panics
    ///
    /// Panics if `query.len()` is not equal to [`dim`](Self::dim).
    #[must_use]
    pub fn search(&self, query: &[f32], k: usize) -> Vec<Hit<'_, T>> {
        let mut hits = Vec::with_capacity(k.min(self.len()));
        self.search_into(query, k, &mut hits);
        hits
    }

    /// Replaces the contents of `hits` with the `k` entries closest to `query`, best first.
    ///
    /// Like [`search`](Self::search), but fills a vector you keep. Only the best `k` hits
    /// are held while the entries are scanned, so a `hits` with room for `k` hits makes the
    /// call allocation-free; a smaller one grows once and the result is still complete.
    ///
    /// # Panics
    ///
    /// Panics if `query.len()` is not equal to [`dim`](Self::dim).
    pub fn search_into<'a>(&'a self, query: &[f32], k: usize, hits: &mut Vec<Hit<'a, T>>) {
        self.rows()
            .search_filtered_into(query, k, |_| true, |_| false, hits);
    }

    /// Returns the borrowed view of the entries that scores them.
    #[doc(hidden)]
    #[must_use]
    pub fn rows(&self) -> Rows<'_, T> {
        Rows::new(self.dim, &self.vectors, &self.payloads)
    }

    /// Returns the vector and the payload of entry `row`, or `None` when it is out of bounds.
    #[must_use]
    pub fn get(&self, row: usize) -> Option<(&[f32], &T)> {
        let payload = self.payloads.get(row)?;
        Some((self.row(row), payload))
    }

    /// Returns every entry as a vector and its payload, in insertion order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&[f32], &T)> {
        (0..self.len()).map(|row| (self.row(row), &self.payloads[row]))
    }

    /// Returns the vector of entry `index`.
    fn row(&self, index: usize) -> &[f32] {
        &self.vectors[index * self.dim..(index + 1) * self.dim]
    }
}

/// Orders best first, breaking ties by insertion position.
fn rank<T>(a: &Hit<'_, T>, b: &Hit<'_, T>) -> Ordering {
    b.score
        .total_cmp(&a.score)
        .then_with(|| a.index.cmp(&b.index))
}

/// Restores a worst-first heap after replacing its root.
pub(crate) fn sift_down<T>(hits: &mut [T], mut root: usize, rank: impl Fn(&T, &T) -> Ordering) {
    while root < hits.len() / 2 {
        let mut child = 2 * root + 1;
        if child + 1 < hits.len() && rank(&hits[child + 1], &hits[child]).is_gt() {
            child += 1;
        }
        if rank(&hits[root], &hits[child]).is_ge() {
            break;
        }
        hits.swap(root, child);
        root = child;
    }
}

fn dot<A, B>(a: A, b: B) -> f32
where
    A: Iterator<Item = f32>,
    B: Iterator<Item = f32>,
{
    a.zip(b).map(|(x, y)| x * y).sum()
}

fn normalized_dot<A, B>(a: A, b: B, denominator: f32) -> f32
where
    A: Iterator<Item = f32>,
    B: Iterator<Item = f32>,
{
    // Keep ordinary terms at firmware precision even when another product underflows.
    let mut sum = 0.0;
    let mut tiny_sum = 0.0;
    for (x, y) in a.zip(b) {
        let product = x * y;
        if product.abs() < f32::MIN_POSITIVE && x != 0.0 && y != 0.0 {
            tiny_sum += f64::from(x) * f64::from(y);
        } else {
            sum += product;
        }
    }
    if tiny_sum == 0.0 {
        sum / denominator
    } else {
        ((f64::from(sum) + tiny_sum) / f64::from(denominator)) as f32
    }
}

fn wide_dot<A, B>(a: A, b: B) -> f64
where
    A: Iterator<Item = f32>,
    B: Iterator<Item = f32>,
{
    a.zip(b).map(|(x, y)| f64::from(x) * f64::from(y)).sum()
}

impl<T, V> Extend<(V, T)> for Index<T>
where
    V: AsRef<[f32]>,
{
    /// Inserts every `(vector, payload)` pair.
    ///
    /// # Panics
    ///
    /// Panics if a vector does not have [`dim`](Index::dim) components.
    fn extend<I: IntoIterator<Item = (V, T)>>(&mut self, iter: I) {
        for (vector, payload) in iter {
            self.insert(vector.as_ref(), payload);
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::{Hit, Index, Rows};

    fn three_entries() -> Index<char> {
        let mut index = Index::new(2);
        index.insert(&[1.0, 0.0], 'a');
        index.insert(&[0.0, 1.0], 'b');
        index.insert(&[1.0, 1.0], 'c');
        index
    }

    #[test]
    fn search_orders_hits_by_descending_score() {
        let mut index = three_entries();
        index.insert(&[-1.0, 0.0], 'd');
        index.insert(&[-1.0, 1.0], 'e');
        let hits = index.search(&[1.0, 0.0], 5);

        let payloads: Vec<char> = hits.iter().map(|hit| *hit.payload).collect();
        let indices: Vec<usize> = hits.iter().map(|hit| hit.index).collect();
        assert_eq!(payloads, ['a', 'c', 'b', 'e', 'd']);
        assert_eq!(indices, [0, 2, 1, 4, 3]);
        let diagonal = core::f32::consts::FRAC_1_SQRT_2;
        let expected = [1.0, diagonal, 0.0, -diagonal, -1.0];
        for (hit, expected) in hits.iter().zip(expected) {
            let score = hit.score;
            assert!((score - expected).abs() < 1e-6, "score was {score}");
        }
    }

    #[test]
    fn zero_query_returns_hits_in_insertion_order_for_non_positive_vectors() {
        let mut index = Index::new(2);
        index.insert(&[-0.6, -0.8], 'a');
        index.insert(&[0.6, 0.8], 'b');
        index.insert(&[0.0, 0.0], 'c');

        let indices: Vec<usize> = index
            .search(&[0.0, 0.0], 3)
            .iter()
            .map(|hit| hit.index)
            .collect();
        assert_eq!(indices, [0, 1, 2]);
    }

    #[test]
    fn search_returns_every_entry_when_k_exceeds_len() {
        assert_eq!(three_entries().search(&[1.0, 0.0], 10).len(), 3);
    }

    #[test]
    fn search_limits_result_capacity() {
        let index = three_entries();
        assert_eq!(index.search(&[1.0, 0.0], 0).capacity(), 0);
        let hits = index.search(&[0.0, 1.0], 1);
        assert_eq!(hits.capacity(), 1);
        assert_eq!(hits[0].index, 1);
    }

    #[test]
    fn search_into_replaces_previous_hits() {
        let index = three_entries();
        let mut hits = Vec::new();
        index.search_into(&[1.0, 0.0], 3, &mut hits);
        assert_eq!(hits.len(), 3);

        index.search_into(&[0.0, 1.0], 1, &mut hits);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].payload, &'b');

        index.search_into(&[0.0, 1.0], 0, &mut hits);
        assert!(hits.is_empty());

        index.search_into(&[1.0, 0.0], 3, &mut hits);
        assert_eq!(hits.len(), 3);
        let empty = Index::new(2);
        empty.search_into(&[1.0, 0.0], 3, &mut hits);
        assert!(hits.is_empty());
    }

    #[test]
    fn search_into_with_small_capacity_returns_k_hits() {
        let index = three_entries();
        let mut hits = Vec::new();
        index.search_into(&[1.0, 0.0], 2, &mut hits);
        assert_eq!(hits, index.search(&[1.0, 0.0], 2));
        assert_eq!(hits.len(), 2);
    }

    #[test]
    fn empty_index_returns_nothing() {
        let index = Index::<char>::new(2);
        assert_eq!(index.len(), 0);
        assert!(index.is_empty());
        assert_eq!(index.dim(), 2);
        assert!(index.search(&[1.0, 0.0], 3).is_empty());
    }

    #[test]
    fn equal_scores_keep_insertion_order() {
        let mut index = Index::new(2);
        index.insert(&[1.0, 0.0], 'x');
        index.insert(&[1.0, 0.0], 'y');
        index.insert(&[1.0, 0.0], 'z');

        let indices: Vec<usize> = index
            .search(&[1.0, 0.0], 2)
            .iter()
            .map(|hit| hit.index)
            .collect();
        assert_eq!(indices, [0, 1]);
    }

    #[test]
    fn scores_are_cosine_similarity_for_unnormalized_vectors() {
        for scale in [1e-7, 1e20, f32::from_bits(1), f32::MAX] {
            let mut index = Index::new(2);
            index.insert(&[1.0, 1.0], 'a');
            index.insert(&[scale, 0.0], 'b');
            let hits = index.search(&[scale, 0.0], 1);
            assert_eq!(hits[0].index, 1, "scale was {scale}");
            assert_eq!(hits[0].score, 1.0, "scale was {scale}");
        }
    }

    #[test]
    fn cancellation_at_firmware_precision_keeps_insertion_order() {
        let mut index = Index::new(3);
        index.insert(&[1.0, 0.0, -1.0], 'a');
        index.insert(&[1.0, f32::EPSILON / 4.0, -1.0], 'b');

        let hits = index.search(&[1.0; 3], 1);
        assert_eq!(hits[0].index, 0);
        assert_eq!(hits[0].score, 0.0);
    }

    #[test]
    fn cancelling_tiny_products_preserve_a_firmware_precision_tie() {
        let tiny = 1e-30;
        let epsilon = f32::EPSILON / 4.0;
        let query = [1.0, 1.0, 1.0, tiny, tiny, 0.0, 0.0];
        let mut index = Index::new(query.len());
        index.insert(&[1.0, epsilon, -1.0, 0.0, 0.0, tiny, -tiny], 'a');
        index.insert(&[1.0, epsilon, -1.0, tiny, -tiny, 0.0, 0.0], 'b');

        let hits = index.search(&query, 1);
        assert_eq!(hits[0].index, 0);
        let hits = index.search(&query, usize::MAX);
        assert_eq!(hits[0].score, hits[1].score);
    }

    #[test]
    fn search_ranks_tiny_cross_products_above_orthogonal_vectors() {
        let scale = libm::ldexpf(1.0, -63);
        let overlap = libm::ldexpf(1.0, -88);
        let mut index = Index::new(2);
        index.insert(&[0.0, scale], 'a');
        index.insert(&[overlap, scale], 'b');

        let hits = index.search(&[scale, 0.0], 1);
        assert_eq!(hits[0].index, 1);
        assert_eq!(hits[0].score, overlap / scale);
    }

    #[test]
    #[should_panic(expected = "vector must have `dim` components")]
    fn insert_rejects_vectors_of_another_dimension() {
        Index::new(2).insert(&[1.0, 0.0, 0.0], 'a');
    }

    #[test]
    #[should_panic(expected = "query must have `dim` components")]
    fn search_rejects_queries_of_another_dimension() {
        let _ = Index::<char>::new(2).search(&[1.0], 1);
    }

    #[test]
    fn filtered_search_matches_the_full_ranking_of_eligible_entries() {
        let mut index = Index::new(2);
        for id in 0..64_u32 {
            // 37 is coprime with 64, so every entry gets a distinct direction.
            let a = (id * 37 % 64) as f32;
            index.insert(&[a, 64.0 - a], id);
        }
        let query = [1.0, 0.25];
        let full = index.search(&query, usize::MAX);
        let eligible = |id: &u32| id % 3 == 0;
        let preferences: [fn(&u32) -> bool; 2] = [|_| false, |id| id % 2 == 1];
        let mut hits = Vec::new();
        for preferred in preferences {
            for k in [0, 1, 5, 15, 40] {
                index
                    .rows()
                    .search_filtered_into(&query, k, eligible, preferred, &mut hits);

                let ranked = full.iter().filter(|hit| eligible(hit.payload));
                let want: Vec<usize> = ranked
                    .clone()
                    .filter(|hit| preferred(hit.payload))
                    .chain(ranked.filter(|hit| !preferred(hit.payload)))
                    .take(k)
                    .map(|hit| hit.index)
                    .collect();
                let got: Vec<usize> = hits.iter().map(|hit| hit.index).collect();
                assert_eq!(got, want, "k = {k}");
            }
        }
    }

    #[test]
    fn little_endian_rows_rank_and_score_like_the_index() {
        let rows: [[f32; 3]; 5] = [
            [1.0, 0.0, -1.0],
            [1e-30, 1.0, 0.5],
            [f32::MAX, 0.0, 1.0],
            [0.0, 0.0, 0.0],
            [-0.6, 0.8, 0.0],
        ];
        let mut index = Index::new(3);
        for (payload, row) in rows.iter().enumerate() {
            index.insert(row, payload as u8);
        }
        // One leading byte puts the table at an odd address, as `include_bytes!` may.
        let mut buffer = vec![0_u8];
        buffer.extend(rows.iter().flatten().flat_map(|value| value.to_le_bytes()));
        let payloads: Vec<u8> = (0..5).collect();
        let packed = Rows::from_le_bytes(3, &buffer[1..], &payloads);
        let key = |hit: &Hit<'_, u8>| (hit.index, hit.score.to_bits(), *hit.payload);
        for query in [
            [1.0, 1.0, 1.0],
            [1e-30, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [-1.0, 2.0, 0.5],
        ] {
            for k in [0, 2, 5] {
                let mut want = Vec::new();
                index.search_into(&query, k, &mut want);
                let mut got = Vec::new();
                packed.search_filtered_into(&query, k, |_| true, |_| false, &mut got);
                let want: Vec<_> = want.iter().map(key).collect();
                let got: Vec<_> = got.iter().map(key).collect();
                assert_eq!(got, want, "query {query:?}, k {k}");
            }
        }
    }

    #[test]
    #[should_panic(expected = "rows must hold `dim` floats per payload")]
    fn little_endian_rows_reject_a_table_of_another_size() {
        let _ = Rows::from_le_bytes(2, &[0_u8; 12], &[0_u8, 1]);
    }

    #[test]
    fn extend_inserts_every_pair() {
        let mut index = Index::new(2);
        index.extend([(vec![1.0, 0.0], 'x'), (vec![0.0, 1.0], 'y')]);

        assert_eq!(index.len(), 2);
        assert_eq!(index.search(&[0.0, 1.0], 1)[0].payload, &'y');
    }
}
