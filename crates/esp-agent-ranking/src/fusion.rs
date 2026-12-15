//! Lexical and hybrid ranking: bounded candidate pools, unbounded row ranking, and their fusion.

use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::index::{Component, CosineQuery, Hit, Index, sift_down};
use crate::lexical::{LexicalIndex, LexicalScratch};
use crate::query::{Predicate, Query};
use crate::ranking::{FusionConfig, Ranking, SearchError, SearchStrategy};

/// An eligible entry with what each branch of the search knows about it.
///
/// A rank of zero means the branch did not keep the entry.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Candidate {
    index: u32,
    semantic: f32,
    lexical: f32,
    hinted: bool,
    semantic_rank: u32,
    lexical_rank: u32,
    fused: f32,
}

/// Replaces the contents of `hits` with the `top_k` best rows of `index` for `query`.
///
/// This is the corpus search that [`HybridIndex`](crate::HybridIndex) and the text stores of
/// the other crates share. The ranking of `query` is validated first, in this order: the
/// weight, an unsupported ranking, and a missing lexical index. On an error `hits` is left
/// untouched. After validation, `hits` is cleared and filled from the semantic path of the
/// vector index or from the pools of the lexical and hybrid path.
///
/// `lexical` holds the postings of the rows, when the ranking needs them, and `vector` is
/// the embedded query, which a lexical ranking ignores and which may be `None` then. A warm
/// `scratch` and a `hits` with room for `top_k` hits make the call allocation-free.
///
/// # Errors
///
/// Returns [`SearchError::InvalidWeight`], [`SearchError::UnsupportedRanking`], or
/// [`SearchError::MissingLexicalIndex`] for a ranking that cannot run.
///
/// # Panics
///
/// Panics if the ranking has a semantic branch, `top_k` is not zero, `index` holds rows,
/// and `vector` is `None`, or if `vector` does not have the dimension of `index`.
pub fn search_into<'i, T, F, H>(
    index: &'i Index<T>,
    lexical: Option<&LexicalIndex>,
    vector: Option<&[f32]>,
    query: &Query<'_, T, F, H>,
    top_k: usize,
    scratch: &mut LexicalScratch,
    hits: &mut Vec<Hit<'i, T>>,
) -> Result<(), SearchError>
where
    F: Predicate<T>,
    H: Predicate<T>,
{
    let ranking = query.ranking();
    ranking.validate()?;
    let strategy = ranking.strategy().ok_or(SearchError::UnsupportedRanking)?;
    let lexical = match strategy {
        SearchStrategy::Semantic => None,
        _ => Some(lexical.ok_or(SearchError::MissingLexicalIndex)?),
    };
    hits.clear();
    if top_k == 0 || index.is_empty() {
        return Ok(());
    }
    let eligible = |payload: &T| query.accepts(payload);
    let preferred = |payload: &T| query.prefers(payload);
    let vector = (strategy != SearchStrategy::Lexical)
        .then(|| vector.expect("a ranking with a semantic branch needs the query vector"));
    if let Some(lexical) = lexical {
        if let Some(vector) = vector {
            assert_eq!(
                vector.len(),
                index.dim(),
                "query must have `dim` components"
            );
        }
        pooled_search_into(
            index,
            lexical,
            vector,
            query.text(),
            top_k,
            strategy,
            eligible,
            preferred,
            scratch,
            hits,
        );
    } else if let Some(vector) = vector {
        index.search_filtered_into(vector, top_k, eligible, preferred, hits);
    }
    Ok(())
}

/// Replaces the contents of `hits` with the `top_k` best entries of a lexical or hybrid search.
///
/// One pass visits the entries, so `eligible` and `preferred` run once per entry. Each branch
/// keeps its best `max(top_k, candidates)` entries with a score above zero, ordered by
/// descending score and then ascending insertion index, and an entry needs a place in at
/// least one pool to become a hit. `vector` is the embedded query of a hybrid search and
/// `None` for a lexical one, which never embeds the query. A warm `scratch` and a `hits`
/// with room for `top_k` hits make the call allocation-free.
#[expect(
    clippy::too_many_arguments,
    reason = "the search needs the store, the query, and both predicates and buffers"
)]
fn pooled_search_into<'k, T>(
    index: &'k Index<T>,
    lexical: &LexicalIndex,
    vector: Option<&[f32]>,
    text: &str,
    top_k: usize,
    strategy: SearchStrategy,
    eligible: impl Fn(&T) -> bool,
    preferred: impl Fn(&T) -> bool,
    scratch: &mut LexicalScratch,
    hits: &mut Vec<Hit<'k, T>>,
) {
    hits.clear();
    let pool = top_k.max(lexical.config().candidates).min(index.len());
    if pool == 0 {
        return;
    }
    lexical.score_into(text, scratch);
    let LexicalScratch {
        scores, candidates, ..
    } = scratch;
    let query = vector.map(CosineQuery::new);

    // Zero-score slots start at the root of each worst-first heap. Reserve both
    // pools even for lexical queries so switching to hybrid can reuse the storage.
    candidates.clear();
    candidates.reserve_exact(2 * pool);
    let slots = if query.is_some() { 2 * pool } else { pool };
    candidates.resize(slots, Candidate::default());
    let (lexical_pool, semantic_pool) = candidates.split_at_mut(pool);
    let lexical_score = |candidate: &Candidate| candidate.lexical;
    let semantic_score = |candidate: &Candidate| candidate.semantic;
    for (position, &bm25) in scores.iter().enumerate() {
        let payload = index.payload(position);
        if !eligible(payload) {
            continue;
        }
        let candidate = Candidate {
            index: position as u32,
            lexical: bm25,
            hinted: preferred(payload),
            ..Candidate::default()
        };
        keep(lexical_pool, candidate, lexical_score);
        if let Some(query) = &query {
            let semantic = index.cosine(query, position);
            keep(
                semantic_pool,
                Candidate {
                    semantic,
                    ..candidate
                },
                semantic_score,
            );
        }
    }

    lexical_pool.sort_unstable_by(|a, b| rank(a, b, lexical_score));
    let best_lexical = lexical_pool[0].lexical;
    for (position, candidate) in lexical_pool.iter_mut().enumerate() {
        if candidate.lexical > 0.0 {
            candidate.lexical_rank = position as u32 + 1;
        }
    }
    semantic_pool.sort_unstable_by(|a, b| rank(a, b, semantic_score));
    for (position, candidate) in semantic_pool.iter_mut().enumerate() {
        if candidate.semantic > 0.0 {
            candidate.semantic_rank = position as u32 + 1;
        }
    }
    candidates.retain(|candidate| candidate.semantic_rank != 0 || candidate.lexical_rank != 0);
    if query.is_some() {
        candidates.sort_unstable_by_key(|candidate| candidate.index);
        candidates.dedup_by(|other, kept| {
            if kept.index != other.index {
                return false;
            }
            kept.semantic = kept.semantic.max(other.semantic);
            kept.semantic_rank = kept.semantic_rank.max(other.semantic_rank);
            kept.lexical_rank = kept.lexical_rank.max(other.lexical_rank);
            true
        });
    }
    for candidate in candidates.iter_mut() {
        candidate.fused = fuse(
            strategy,
            (candidate.semantic, candidate.semantic_rank),
            (candidate.lexical, candidate.lexical_rank),
            best_lexical,
        );
    }
    candidates.sort_unstable_by(|a, b| {
        b.hinted
            .cmp(&a.hinted)
            .then_with(|| b.fused.total_cmp(&a.fused))
            .then_with(|| a.index.cmp(&b.index))
    });

    hits.reserve(top_k.min(candidates.len()));
    for candidate in candidates.iter().take(top_k) {
        let position = candidate.index as usize;
        hits.push(Hit {
            score: candidate.fused,
            index: position,
            payload: index.payload(position),
            semantic: (candidate.semantic_rank != 0).then_some(Component {
                rank: candidate.semantic_rank as usize,
                score: candidate.semantic,
            }),
            lexical: (candidate.lexical_rank != 0).then_some(Component {
                rank: candidate.lexical_rank as usize,
                score: candidate.lexical,
            }),
        });
    }
}

/// Orders one branch by descending score and then insertion order.
fn rank(a: &Candidate, b: &Candidate, score: impl Fn(&Candidate) -> f32) -> core::cmp::Ordering {
    score(b)
        .total_cmp(&score(a))
        .then_with(|| a.index.cmp(&b.index))
}

/// Replaces the worst candidate when this entry belongs in the branch.
fn keep(pool: &mut [Candidate], candidate: Candidate, score: impl Fn(&Candidate) -> f32) {
    if score(&candidate) > 0.0 && rank(&candidate, &pool[0], &score).is_lt() {
        pool[0] = candidate;
        sift_down(pool, 0, |a, b| rank(a, b, &score));
    }
}

/// Returns the fused score of a row under `strategy`, counting an absent branch as zero.
///
/// Each branch is its `(score, rank)`, and a rank of zero means the branch did not keep the row.
fn fuse(
    strategy: SearchStrategy,
    (semantic, semantic_rank): (f32, u32),
    (lexical, lexical_rank): (f32, u32),
    best_lexical: f32,
) -> f32 {
    match strategy {
        SearchStrategy::Semantic => semantic,
        SearchStrategy::Lexical => lexical,
        SearchStrategy::Hybrid(FusionConfig::Weighted { semantic_weight }) => {
            let semantic = if semantic_rank != 0 { semantic } else { 0.0 };
            let lexical = if lexical_rank != 0 && best_lexical > 0.0 {
                lexical / best_lexical
            } else {
                0.0
            };
            semantic_weight * semantic + (1.0 - semantic_weight) * lexical
        }
        SearchStrategy::Hybrid(FusionConfig::ReciprocalRank { k }) => {
            reciprocal(k, semantic_rank) + reciprocal(k, lexical_rank)
        }
    }
}

/// Returns `1 / (k + rank)`, or zero for an absent branch.
fn reciprocal(k: usize, rank: u32) -> f32 {
    if rank == 0 {
        0.0
    } else {
        1.0 / k.saturating_add(rank as usize) as f32
    }
}

/// Keeps the rows tied for the highest score in their original order.
///
/// The input provides only eligible rows with comparable scores. The scan replaces the
/// contents of `out` and keeps only the best rows seen so far.
pub fn best_rows<S: PartialOrd + Copy>(
    scores: impl IntoIterator<Item = (usize, S)>,
    out: &mut Vec<usize>,
) {
    out.clear();
    let mut best = None;
    for (row, score) in scores {
        if best.is_none_or(|best| score > best) {
            best = Some(score);
            out.clear();
        }
        if best == Some(score) {
            out.push(row);
        }
    }
}

/// How [`rank_rows`] numbers the rows of a branch that have equal scores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ties {
    /// Ranks follow the branch order, so equal scores get consecutive ranks: 1, 2, 3.
    Ordinal,
    /// Rows with equal scores share the first rank of their run, and the next rank skips
    /// them: 1, 1, 3.
    Shared,
}

/// A row that [`rank_rows`] ranked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ranked {
    /// The position of the row among the rows the caller ranked.
    pub row: usize,
    /// The final score: cosine similarity, BM25, or the fused score of the ranking.
    pub score: f32,
    /// The semantic branch of a hybrid ranking, when the row was among its candidates.
    ///
    /// `None` for a semantic or lexical ranking.
    pub semantic: Option<Component>,
    /// The lexical branch of a lexical or hybrid ranking, when the row was among its candidates.
    ///
    /// `None` for a semantic ranking.
    pub lexical: Option<Component>,
    /// Whether the hint preferred the row.
    pub hinted: bool,
}

impl Ranked {
    /// Builds a plain semantic row, which has no branch ranks.
    fn semantic(row: usize, score: f32, hinted: bool) -> Self {
        Self {
            row,
            score,
            semantic: None,
            lexical: None,
            hinted,
        }
    }
}

/// Keeps the best semantic row per group and ranks the winners by score and row order.
///
/// `scores` supplies `(group, cosine)` in row order, with `None` for an ineligible row or
/// a missing score. Negative and zero scores are retained. Equal scores keep the lowest
/// row position, and empty groups are omitted.
/// The pass uses one slot per group, regardless of how many rows the iterator yields.
///
/// # Panics
///
/// Panics if a scored row refers to a group outside `0..groups`.
pub fn rank_semantic_groups(
    groups: usize,
    scores: impl IntoIterator<Item = (usize, Option<f32>)>,
) -> Vec<Ranked> {
    // Enumerated row positions are always below this marker for an empty group.
    let empty = usize::MAX;
    let mut best = vec![Ranked::semantic(empty, f32::NEG_INFINITY, false); groups];
    for (row, (group, score)) in scores.into_iter().enumerate() {
        let Some(score) = score else {
            continue;
        };
        let current = &mut best[group];
        if current.row == empty || compare_scores(score, current.score).is_lt() {
            current.row = row;
            current.score = score;
        }
    }
    best.retain(|entry| entry.row != empty);
    best.sort_unstable_by(compare_rows);
    best
}

/// Ranks every eligible row of a consumer that scores its own candidates, with no pool limit.
///
/// The ranking is validated first: the weight, an unsupported ranking (word overlap), a missing
/// lexical index, and a lexical index with another number of rows than `rows`. On an error `out`
/// is untouched. Then `out` is replaced by the ranked rows, sorted by `hinted` descending, fused
/// score descending, and row ascending.
///
/// `semantic` returns the cosine similarity of a row, or `None` when the row has no semantic
/// signal. It runs only for eligible rows and only when the ranking has a semantic branch. A
/// semantic ranking keeps every eligible row with a score, zero and negative scores included.
/// A lexical branch keeps the rows whose BM25 score for `lexical.1` is above zero, and so does
/// the semantic branch of a hybrid ranking for its cosine score. `eligible` and `preferred` run
/// once per row, `preferred` only for eligible rows. A hint orders rows and never admits one.
///
/// The working memory is linear: one entry per kept row in `out` and one BM25 score per
/// row in `scratch`.
///
/// # Errors
///
/// Returns the [`SearchError`] of a ranking that cannot run.
#[expect(
    clippy::too_many_arguments,
    reason = "the ranking needs the rows, the postings, the ranking, three row callbacks, the tie rule, and both buffers"
)]
pub fn rank_rows(
    rows: usize,
    lexical: Option<(&LexicalIndex, &str)>,
    ranking: Ranking,
    mut semantic: impl FnMut(usize) -> Option<f32>,
    mut eligible: impl FnMut(usize) -> bool,
    mut preferred: impl FnMut(usize) -> bool,
    ties: Ties,
    scratch: &mut LexicalScratch,
    out: &mut Vec<Ranked>,
) -> Result<(), SearchError> {
    ranking.validate()?;
    let strategy = ranking.strategy().ok_or(SearchError::UnsupportedRanking)?;
    if strategy == SearchStrategy::Semantic {
        out.clear();
        for row in (0..rows).filter(|&row| eligible(row)) {
            let hinted = preferred(row);
            if let Some(score) = semantic(row) {
                out.push(Ranked::semantic(row, score, hinted));
            }
        }
        out.sort_unstable_by(compare_rows);
        return Ok(());
    }

    let (index, text) = lexical.ok_or(SearchError::MissingLexicalIndex)?;
    if index.len() != rows {
        return Err(SearchError::MismatchedLexicalIndex);
    }
    index.score_into(text, scratch);
    out.clear();
    let use_semantic = matches!(strategy, SearchStrategy::Hybrid(_));
    for row in (0..rows).filter(|&row| eligible(row)) {
        let hinted = preferred(row);
        let semantic = if use_semantic {
            semantic(row).filter(|score| *score > 0.0)
        } else {
            None
        };
        let lexical = scratch
            .scores
            .get(row)
            .copied()
            .filter(|score| *score > 0.0);
        if semantic.is_none() && lexical.is_none() {
            continue;
        }
        out.push(Ranked {
            row,
            score: 0.0,
            semantic: semantic.map(|score| Component { rank: 0, score }),
            lexical: lexical.map(|score| Component { rank: 0, score }),
            hinted,
        });
    }
    rank_branch(out, ties, |r| r.semantic, |r| &mut r.semantic);
    rank_branch(out, ties, |r| r.lexical, |r| &mut r.lexical);
    let best_lexical = out
        .iter()
        .filter_map(|ranked| ranked.lexical)
        .fold(0.0, |best, component| f32::max(best, component.score));
    for ranked in out.iter_mut() {
        let branch = |component: Option<Component>| {
            component.map_or((0.0, 0), |component| {
                (component.score, component.rank as u32)
            })
        };
        ranked.score = fuse(
            strategy,
            branch(ranked.semantic),
            branch(ranked.lexical),
            best_lexical,
        );
    }
    out.sort_unstable_by(compare_rows);
    Ok(())
}

/// Orders ranked rows by hint, descending score, and insertion order.
fn compare_rows(a: &Ranked, b: &Ranked) -> Ordering {
    b.hinted
        .cmp(&a.hinted)
        .then_with(|| compare_scores(a.score, b.score))
        .then_with(|| a.row.cmp(&b.row))
}

/// Orders scores from highest to lowest.
fn compare_scores(a: f32, b: f32) -> Ordering {
    b.total_cmp(&a)
}

/// Numbers the rows that have a component of one branch, best first, and leaves the others alone.
fn rank_branch(
    out: &mut [Ranked],
    ties: Ties,
    get: impl Fn(&Ranked) -> Option<Component>,
    get_mut: impl Fn(&mut Ranked) -> &mut Option<Component>,
) {
    out.sort_unstable_by(|a, b| match (get(a), get(b)) {
        (Some(a_branch), Some(b_branch)) => b_branch
            .score
            .total_cmp(&a_branch.score)
            .then_with(|| a.row.cmp(&b.row)),
        (Some(_), None) => core::cmp::Ordering::Less,
        (None, Some(_)) => core::cmp::Ordering::Greater,
        (None, None) => a.row.cmp(&b.row),
    });
    let mut previous: Option<(f32, usize)> = None;
    for (position, ranked) in out.iter_mut().enumerate() {
        let Some(branch) = get_mut(ranked).as_mut() else {
            break;
        };
        branch.rank = match (ties, previous) {
            (Ties::Shared, Some((score, rank))) if score == branch.score => rank,
            _ => position + 1,
        };
        previous = Some((branch.score, branch.rank));
    }
}
