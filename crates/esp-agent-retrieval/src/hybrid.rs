//! Lexical and hybrid search: bounded candidate pools and their fusion.

use alloc::vec::Vec;

use crate::index::{Component, CosineQuery, Hit, Index, sift_down};
use crate::lexical::{LexicalIndex, LexicalScratch};
use crate::query::{FusionConfig, SearchStrategy};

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
pub(crate) fn search_into<'k, T>(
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
        candidate.fused = fuse(strategy, candidate, best_lexical);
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

/// Returns the score of `candidate` under `strategy`, counting an absent branch as zero.
fn fuse(strategy: SearchStrategy, candidate: &Candidate, best_lexical: f32) -> f32 {
    match strategy {
        SearchStrategy::Semantic => candidate.semantic,
        SearchStrategy::Lexical => candidate.lexical,
        SearchStrategy::Hybrid(FusionConfig::Weighted { semantic_weight }) => {
            let semantic = if candidate.semantic_rank != 0 {
                candidate.semantic
            } else {
                0.0
            };
            let lexical = if candidate.lexical_rank != 0 && best_lexical > 0.0 {
                candidate.lexical / best_lexical
            } else {
                0.0
            };
            semantic_weight * semantic + (1.0 - semantic_weight) * lexical
        }
        SearchStrategy::Hybrid(FusionConfig::ReciprocalRank { k }) => {
            reciprocal(k, candidate.semantic_rank) + reciprocal(k, candidate.lexical_rank)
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
