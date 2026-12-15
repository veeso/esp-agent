//! Checks the shared ranking engine through `tiny-2d` vectors.

use esp_agent_model::{Embedder, Model, cosine_similarity, model};
use esp_agent_ranking::_private::{Ranked, Ties, rank_rows};
use esp_agent_ranking::{
    HybridIndex, Index, LexicalConfig, LexicalIndex, LexicalScratch, Query, Ranking, SearchError,
};

static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

#[test]
#[should_panic(expected = "query must have `dim` components")]
fn hybrid_index_rejects_vectors_of_another_dimension() {
    let index = hybrid_index(&[("hello", 42)]);
    let _ = index.search(
        &[1.0],
        Query::new("hello").with_ranking(Ranking::hybrid(0.7)),
        1,
    );
}

#[test]
fn lexical_index_does_not_read_the_query_vector() {
    let index = hybrid_index(&[("hello", 42)]);
    let hits = index
        .search(&[], Query::new("hello").with_ranking(Ranking::lexical()), 1)
        .unwrap();
    assert_eq!(*hits[0].payload, 42);
}

fn hybrid_index(texts: &[(&str, u16)]) -> HybridIndex<u16> {
    let embedder = Embedder::new(TINY_2D);
    let mut index = HybridIndex::new(embedder.dim(), LexicalConfig::default());
    for &(text, payload) in texts {
        index.insert(&embedder.embed(text), text, payload);
    }
    index
}

fn lexical_index(texts: &[&str]) -> LexicalIndex {
    let mut index = LexicalIndex::new(LexicalConfig::default());
    for text in texts {
        index.insert(text);
    }
    index
}

fn ranked(
    rows: usize,
    lexical: Option<(&LexicalIndex, &str)>,
    ranking: Ranking,
    semantic: &[f32],
    eligible: impl FnMut(usize) -> bool,
    preferred: impl FnMut(usize) -> bool,
    ties: Ties,
) -> Result<Vec<Ranked>, SearchError> {
    let mut out = Vec::new();
    rank_rows(
        rows,
        lexical,
        ranking,
        |row| semantic.get(row).copied(),
        eligible,
        preferred,
        ties,
        &mut LexicalScratch::new(),
        &mut out,
    )?;
    Ok(out)
}

#[test]
fn index_get_and_iter_return_rows_in_insertion_order() {
    let mut index = Index::new(2);
    index.insert(&[1.0, 0.0], 'a');
    index.insert(&[0.0, 2.0], 'b');
    assert_eq!(index.get(1), Some((&[0.0, 2.0][..], &'b')));
    assert_eq!(index.get(2), None);
    let rows: Vec<_> = index.iter().collect();
    assert_eq!(rows, [(&[1.0, 0.0][..], &'a'), (&[0.0, 2.0][..], &'b')]);
    assert_eq!(index.iter().len(), 2);
}

#[test]
fn hybrid_index_matches_the_spec_example() -> Result<(), SearchError> {
    let index = hybrid_index(&[("hello E43", 43), ("hello E42", 42), ("fox", 0)]);
    let embedder = Embedder::new(TINY_2D);
    let input = "hello E42";
    let hits = index.search(
        &embedder.embed(input),
        Query::new(input).with_ranking(Ranking::hybrid(0.7)),
        3,
    )?;
    assert_eq!(*hits[0].payload, 42);
    assert!(hits[0].semantic.is_some() && hits[0].lexical.is_some());
    // "fox" shares no term with the query, but its meaning is close, so only its semantic
    // branch keeps it.
    let fox = hits
        .iter()
        .find(|hit| *hit.payload == 0)
        .expect("fox is close in meaning");
    assert!(fox.semantic.is_some() && fox.lexical.is_none());
    Ok(())
}

#[test]
fn hybrid_index_rejects_word_overlap_and_invalid_weights_before_scoring() {
    let index: HybridIndex<u16> = HybridIndex::new(2, LexicalConfig::default());
    let vector = [1.0, 0.0];
    let word_overlap = Query::new("x").with_ranking(Ranking::word_overlap());
    let invalid = Query::new("x").with_ranking(Ranking::hybrid(f32::NAN));
    assert_eq!(
        index.search(&vector, word_overlap, 0),
        Err(SearchError::UnsupportedRanking)
    );
    assert_eq!(
        index.search(&vector, invalid, 0),
        Err(SearchError::InvalidWeight)
    );

    let filled = hybrid_index(&[("hello", 1)]);
    let embedder = Embedder::new(TINY_2D);
    let vector = embedder.embed("hello");
    let mut hits = filled
        .search(&vector, Query::new("hello"), 1)
        .expect("a semantic search cannot fail");
    assert_eq!(hits.len(), 1);
    let mut scratch = LexicalScratch::new();
    for ranking in [Ranking::word_overlap(), Ranking::hybrid(f32::NAN)] {
        let query = Query::<u16>::new("hello").with_ranking(ranking);
        assert!(
            filled
                .search_into(&vector, query, 1, &mut scratch, &mut hits)
                .is_err()
        );
        assert_eq!(hits.len(), 1, "a refused search leaves the hits untouched");
    }
}

#[test]
fn filtered_rows_never_set_the_lexical_normalizer() -> Result<(), SearchError> {
    let index = hybrid_index(&[("E42 E42 E42", 1), ("E42", 2), ("fox", 3)]);
    let embedder = Embedder::new(TINY_2D);
    let query = Query::new("E42")
        .with_ranking(Ranking::hybrid(0.0))
        .filter(|payload: &u16| *payload != 1);
    let hits = index.search(&embedder.embed("E42"), query, 3)?;
    assert_eq!(hits.len(), 1);
    assert_eq!(*hits[0].payload, 2);
    assert_eq!(hits[0].score, 1.0);
    Ok(())
}

#[test]
fn excluded_rows_still_count_in_term_statistics() -> Result<(), SearchError> {
    let embedder = Embedder::new(TINY_2D);
    let vector = embedder.embed("E42 motor");
    let score_of_motor = |index: &HybridIndex<u16>| -> Result<f32, SearchError> {
        let query = Query::new("E42 motor")
            .with_ranking(Ranking::lexical())
            .filter(|payload: &u16| *payload != 3);
        let hits = index.search(&vector, query, 3)?;
        Ok(hits
            .iter()
            .find(|hit| *hit.payload == 1)
            .expect("the motor row matches")
            .score)
    };
    let without = hybrid_index(&[("E42 motor", 1), ("E42 water", 2)]);
    let with = hybrid_index(&[("E42 motor", 1), ("E42 water", 2), ("E42 manual", 3)]);
    assert_ne!(score_of_motor(&without)?, score_of_motor(&with)?);
    Ok(())
}

#[test]
fn rank_rows_shares_ranks_for_equal_scores_only_with_shared_ties() -> Result<(), SearchError> {
    let lexical = lexical_index(&["a", "b", "c"]);
    let semantic_ranks = |ties| -> Result<Vec<usize>, SearchError> {
        let out = ranked(
            3,
            Some((&lexical, "unknown")),
            Ranking::reciprocal_rank(60),
            &[0.5, 0.5, 0.2],
            |_| true,
            |_| false,
            ties,
        )?;
        Ok(out
            .iter()
            .map(|row| row.semantic.expect("a semantic component").rank)
            .collect())
    };
    assert_eq!(semantic_ranks(Ties::Shared)?, [1, 1, 3]);
    assert_eq!(semantic_ranks(Ties::Ordinal)?, [1, 2, 3]);
    Ok(())
}

#[test]
fn rank_rows_keeps_every_eligible_row_without_a_pool_limit() -> Result<(), SearchError> {
    let texts: Vec<String> = (0..40).map(|row| format!("e42 filler{row}")).collect();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let lexical = lexical_index(&texts);
    assert!(texts.len() > LexicalConfig::default().candidates);
    let out = ranked(
        texts.len(),
        Some((&lexical, "e42")),
        Ranking::lexical(),
        &[],
        |_| true,
        |_| false,
        Ties::Ordinal,
    )?;
    assert_eq!(out.len(), 40);
    assert!(out.iter().all(|row| row.lexical.is_some()));
    Ok(())
}

#[test]
fn hints_order_without_admitting_excluded_rows() -> Result<(), SearchError> {
    let out = ranked(
        3,
        None,
        Ranking::semantic(),
        &[0.9, 0.5, 0.1],
        |row| row != 0,
        |row| row == 0 || row == 2,
        Ties::Ordinal,
    )?;
    let rows: Vec<usize> = out.iter().map(|ranked| ranked.row).collect();
    assert_eq!(rows, [2, 1]);
    assert!(out[0].hinted && !out[1].hinted);
    Ok(())
}

#[test]
fn semantic_rows_keep_cosine_bits_and_order_without_branch_evidence() -> Result<(), SearchError> {
    let scores = [-0.0, 0.0, 0.5, 0.5, -0.75, -0.25, 1.0];
    let out = ranked(
        scores.len() + 1,
        None,
        Ranking::semantic(),
        &scores,
        |row| row != 6,
        |row| row == 4,
        Ties::Ordinal,
    )?;
    assert_eq!(
        out.iter().map(|ranked| ranked.row).collect::<Vec<_>>(),
        [4, 2, 3, 1, 0, 5]
    );
    for ranked in out {
        assert_eq!(ranked.score.to_bits(), scores[ranked.row].to_bits());
        assert_eq!(ranked.hinted, ranked.row == 4);
        assert_eq!(ranked.semantic, None);
        assert_eq!(ranked.lexical, None);
    }
    Ok(())
}

#[test]
fn rank_rows_validates_before_ranking() {
    let lexical = lexical_index(&["a"]);
    let run = |ranking, lexical: Option<(&LexicalIndex, &str)>, rows| {
        ranked(
            rows,
            lexical,
            ranking,
            &[],
            |_| true,
            |_| false,
            Ties::Ordinal,
        )
    };
    assert_eq!(
        run(Ranking::hybrid(2.0), None, 0),
        Err(SearchError::InvalidWeight)
    );
    assert_eq!(
        run(Ranking::word_overlap(), None, 0),
        Err(SearchError::UnsupportedRanking)
    );
    assert_eq!(
        run(Ranking::lexical(), None, 0),
        Err(SearchError::MissingLexicalIndex)
    );
    assert_eq!(
        run(Ranking::lexical(), Some((&lexical, "a")), 2),
        Err(SearchError::MismatchedLexicalIndex)
    );
}

#[test]
fn cosine_paths_keep_their_arithmetic() {
    let mut index = Index::new(1);
    index.insert(&[1e-7], ());
    let hit = index.search(&[1e-7], 1)[0].score;
    assert!((hit - 1.0).abs() < 1e-6, "{hit}");
    let model_cosine = cosine_similarity(&[1e-7], &[1e-7]);
    assert!((model_cosine - 0.01).abs() < 1e-6, "{model_cosine}");
}

#[test]
fn signed_zero_scores_tie_by_insertion_order() {
    let mut index = Index::new(2);
    index.insert(&[0.0, 1.0], 'a');
    index.insert(&[0.0, -1.0], 'b');
    let hits = index.search(&[1.0, 0.0], 2);
    assert_eq!(hits.iter().map(|hit| hit.index).collect::<Vec<_>>(), [0, 1]);
}

#[test]
fn try_insert_indexes_like_insert() -> Result<(), SearchError> {
    let texts = ["Error E42 motor", "Error E43 water", "motor service manual"];
    let mut plain = LexicalIndex::new(LexicalConfig::default());
    let mut fallible = LexicalIndex::new(LexicalConfig::default());
    for text in texts {
        plain.insert(text);
        fallible.try_insert(text).expect("memory is available");
    }
    assert_eq!(plain.len(), fallible.len());
    assert_eq!(plain.terms(), fallible.terms());
    assert_eq!(plain.heap_size(), fallible.heap_size());
    let rank = |lexical: &LexicalIndex| -> Result<Vec<(usize, u32)>, SearchError> {
        Ok(ranked(
            texts.len(),
            Some((lexical, "motor e42")),
            Ranking::lexical(),
            &[],
            |_| true,
            |_| false,
            Ties::Ordinal,
        )?
        .iter()
        .map(|row| (row.row, row.score.to_bits()))
        .collect())
    };
    assert_eq!(rank(&plain)?, rank(&fallible)?);
    Ok(())
}

#[test]
fn try_insert_batch_preserves_posting_order_and_bm25() -> Result<(), SearchError> {
    let texts = [
        "Error É42 motor",
        "",
        "cooling motor",
        "ERROR É42 é42",
        "water motor E43",
    ];
    let mut plain = LexicalIndex::new(LexicalConfig::default());
    for text in texts {
        plain.insert(text);
    }

    let mut batch = LexicalIndex::new(LexicalConfig::default());
    batch.try_insert_batch(&texts[..1]).unwrap();
    batch.try_insert_batch(&texts[1..]).unwrap();
    batch.try_insert_batch(&[]).unwrap();
    assert_eq!(batch.len(), plain.len());
    assert_eq!(batch.terms(), plain.terms());
    assert_eq!(batch.fingerprint(), plain.fingerprint());

    let rank = |lexical, query| {
        ranked(
            texts.len(),
            Some((lexical, query)),
            Ranking::lexical(),
            &[],
            |_| true,
            |_| false,
            Ties::Ordinal,
        )
    };
    for query in ["MOTOR error", "É42 é42", "cooling water E43"] {
        let hits = |index| -> Result<Vec<_>, SearchError> {
            Ok(rank(index, query)?
                .iter()
                .map(|row| (row.row, row.score.to_bits(), row.lexical))
                .collect())
        };
        assert_eq!(hits(&batch)?, hits(&plain)?);
    }
    Ok(())
}
