//! Measures the packed corpus against the same corpus built in memory.

use esp_agent::Embedder;
use esp_agent::search::{Corpus, PackedPassage};

/// Logs the initial setup time, the heap, the flash, and the query latency of both corpora, and how
/// closely their results agree. The in-memory corpus is dropped before the function returns.
#[cfg(not(test))]
pub fn run(
    embedder: &Embedder,
    packed: &esp_agent::search::PackedCorpus<'_>,
    setup_ms: u64,
    heap_before: usize,
) {
    use esp_agent::{Query, Ranking};
    use esp_hal::time::Instant;
    use example_common::measure;

    use crate::manuals;

    const RANKINGS: [Ranking; 2] = [Ranking::semantic(), Ranking::hybrid(0.7)];
    log::info!(
        "packed: first load {setup_ms} ms, heap {heap} B, flash {flash} B",
        heap = measure::heap_used().saturating_sub(heap_before),
        flash = packed.as_bytes().len()
    );
    for ranking in RANKINGS {
        let micros = mean_micros(ranking, |question, ranking| {
            let query = Query::new(question).with_ranking(ranking);
            core::hint::black_box(packed.search(query, manuals::TOP_K))
                .expect("the corpus holds a lexical index");
        });
        log::info!("packed: {ranking:?} query {micros} us");
    }

    let heap = measure::heap_used();
    let start = Instant::now();
    let memory = in_memory(embedder);
    let setup_ms = start.elapsed().as_millis();
    log::info!(
        "in memory: setup {setup_ms} ms, heap {heap} B, flash {flash} B",
        heap = measure::heap_used().saturating_sub(heap),
        flash = packed
            .documents()
            .iter()
            .map(|document| document.text.len())
            .sum::<usize>()
    );
    for ranking in RANKINGS {
        let micros = mean_micros(ranking, |question, ranking| {
            let query = Query::new(question).with_ranking(ranking);
            core::hint::black_box(memory.search(query, manuals::TOP_K))
                .expect("the corpus holds a lexical index");
        });
        log::info!("in memory: {ranking:?} query {micros} us");
    }

    let (difference, same_top) = agreement(packed, &memory, RANKINGS);
    log::info!(
        "largest score difference {difference:.2e}, same top {top} indices: {same_top}",
        top = manuals::TOP_K
    );
    drop(memory);
}

/// Returns the mean latency of `search` in microseconds over the prompts, after one warm-up pass.
#[cfg(not(test))]
fn mean_micros(
    ranking: esp_agent::Ranking,
    mut search: impl FnMut(&str, esp_agent::Ranking),
) -> u64 {
    use esp_hal::time::Instant;

    use crate::manuals;

    const REPEATS: u64 = 10;
    for question in manuals::TRY {
        search(question, ranking);
    }
    let start = Instant::now();
    for _ in 0..REPEATS {
        for question in manuals::TRY {
            search(question, ranking);
        }
    }
    start.elapsed().as_micros() / (REPEATS * manuals::TRY.len() as u64)
}

/// Returns the largest score difference of the two corpora over the prompts and the rankings,
/// and whether they return the same indices for every one.
#[cfg(not(test))]
fn agreement(
    packed: &esp_agent::search::PackedCorpus<'_>,
    memory: &Corpus<PackedPassage>,
    rankings: [esp_agent::Ranking; 2],
) -> (f32, bool) {
    use esp_agent::Query;

    use crate::manuals;

    let mut difference = 0.0_f32;
    let mut same_top = true;
    for ranking in rankings {
        for question in manuals::TRY {
            let query = Query::new(question).with_ranking(ranking);
            let got = packed
                .search(query, manuals::TOP_K)
                .expect("the corpus holds a lexical index");
            let query = Query::new(question).with_ranking(ranking);
            let want = memory
                .search(query, manuals::TOP_K)
                .expect("the corpus holds a lexical index");
            same_top &= got
                .iter()
                .map(|hit| hit.index)
                .eq(want.iter().map(|hit| hit.index));
            for (got, want) in got.iter().zip(&want) {
                difference = difference.max((got.score - want.score).abs());
            }
        }
    }
    (difference, same_top)
}

/// Builds the same chunked corpus and lexical index as the packer, in memory.
pub fn in_memory(embedder: &Embedder) -> Corpus<PackedPassage> {
    use alloc::vec::Vec;

    use esp_agent::chunker::{ChunkConfig, Chunker};
    use esp_agent::ranking::LexicalConfig;

    // The `pack_corpus!` call in `manuals.rs` spells out the same values.
    let chunks = ChunkConfig::Recursive {
        min_tokens: 16,
        max_tokens: 64,
        overlap_tokens: 0,
        separators: &["\n\n", "\n", ". "],
    };
    let chunker = Chunker::new(embedder, chunks).expect("the passage budget fits the embedder");
    let manuals = [
        include_str!("../manuals/px-200.md"),
        include_str!("../manuals/vx-50.md"),
    ];
    let passages: Vec<_> = manuals
        .iter()
        .enumerate()
        .map(|(document, text)| {
            chunker
                .split(document as u64, text)
                .expect("the manuals are far below the offset limit")
        })
        .collect();
    let mut corpus = Corpus::with_capacity(*embedder, passages.iter().map(Vec::len).sum())
        .with_lexical_index(LexicalConfig::default());
    for (document, passages) in passages.iter().enumerate() {
        for passage in passages {
            let range = &passage.metadata.range;
            corpus.insert(
                passage.text,
                PackedPassage {
                    document: document as u32,
                    start: range.start as u32,
                    end: range.end as u32,
                },
            );
        }
    }
    corpus
}
