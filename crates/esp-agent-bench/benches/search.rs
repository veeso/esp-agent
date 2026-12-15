use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use esp_agent::model::{Embedder, Scratch, cosine_similarity};
use esp_agent::ranking::{Query, Ranking};
use esp_agent::search::{Corpus, FusionConfig, LexicalConfig, LexicalScratch, SearchStrategy};
use esp_agent_bench::{CORPUS_SENTENCES, MODELS, SENTENCE, corpus as corpus_texts};

/// Number of stored texts that the search benchmarks cover. 8 is the corpus of the example
/// firmware.
const SIZES: [usize; 3] = [8, 1024, 4096];

/// Number of hits that the example firmware asks for.
const TOP_K: usize = 3;

fn semantic_corpus(embedder: Embedder, len: usize) -> Corpus<usize> {
    let mut corpus = Corpus::with_capacity(embedder, len);
    corpus.extend(corpus_texts(len).into_iter().zip(0..));
    corpus
}

fn lexical_corpus(embedder: Embedder, len: usize) -> Corpus<usize> {
    let mut corpus =
        Corpus::with_capacity(embedder, len).with_lexical_index(LexicalConfig::default());
    corpus.extend(corpus_texts(len).into_iter().zip(0..));
    corpus
}

/// The strategies that need a lexical index, with the name of their benchmark.
const LEXICAL_STRATEGIES: [(&str, SearchStrategy); 3] = [
    ("corpus_search_lexical", SearchStrategy::Lexical),
    (
        "corpus_search_hybrid",
        SearchStrategy::Hybrid(FusionConfig::Weighted {
            semantic_weight: 0.7,
        }),
    ),
    (
        "corpus_search_rrf",
        SearchStrategy::Hybrid(FusionConfig::ReciprocalRank { k: 60 }),
    ),
];

fn search(c: &mut Criterion) {
    for bench in &MODELS {
        let name = bench.spec.name;
        let model = bench.model;
        let embedder = Embedder::new(model);
        let a = embedder.embed(SENTENCE);
        let b = embedder.embed(CORPUS_SENTENCES[1]);
        let query = embedder.embed(SENTENCE);
        let corpora: Vec<_> = SIZES
            .iter()
            .map(|&len| semantic_corpus(embedder, len))
            .collect();
        let lexical_corpora: Vec<_> = SIZES
            .iter()
            .map(|&len| lexical_corpus(embedder, len))
            .collect();

        // The query is the first stored text without its suffix, so it must be among the hits.
        let hits = corpora[0]
            .search(Query::new(SENTENCE), TOP_K)
            .expect("a semantic search cannot fail");
        assert_eq!(hits.len(), TOP_K, "{name}");
        assert!(hits.iter().any(|hit| hit.index == 0), "{name}");

        let mut group = c.benchmark_group(format!("search/{name}"));
        group.bench_function(
            format!("cosine_similarity/dim{dim}", dim = model.dim()),
            |bencher| {
                bencher.iter(|| cosine_similarity(black_box(&a), black_box(&b)));
            },
        );
        for len in [8, 1024] {
            group.bench_function(BenchmarkId::new("insert", len), |bencher| {
                let texts = corpus_texts(len);
                bencher.iter(|| {
                    let mut corpus = Corpus::with_capacity(embedder, len);
                    corpus.extend(texts.iter().zip(0..));
                    corpus
                });
            });
        }
        for (corpus, len) in corpora.iter().zip(SIZES) {
            group.bench_function(BenchmarkId::new("corpus_search", len), |bencher| {
                bencher.iter(|| {
                    corpus
                        .search(Query::new(black_box(SENTENCE)), TOP_K)
                        .expect("a semantic search cannot fail")
                });
            });
            group.bench_function(BenchmarkId::new("corpus_search_reused", len), |bencher| {
                let mut scratch = Scratch::new();
                let mut lexical = LexicalScratch::new();
                let mut hits = Vec::with_capacity(TOP_K);
                bencher.iter(|| {
                    corpus
                        .search_into(
                            Query::new(black_box(SENTENCE)),
                            TOP_K,
                            &mut scratch,
                            &mut lexical,
                            &mut hits,
                        )
                        .expect("a semantic search cannot fail");
                    hits.len()
                });
            });
            group.bench_function(BenchmarkId::new("index_search", len), |bencher| {
                bencher.iter(|| corpus.index().search(black_box(&query), TOP_K));
            });
        }
        for (corpus, len) in lexical_corpora.iter().zip(SIZES) {
            for (id, strategy) in LEXICAL_STRATEGIES {
                group.bench_function(BenchmarkId::new(id, len), |bencher| {
                    let mut scratch = Scratch::new();
                    let mut lexical = LexicalScratch::new();
                    let mut hits = Vec::with_capacity(TOP_K);
                    bencher.iter(|| {
                        corpus
                            .search_into(
                                Query::new(black_box(SENTENCE))
                                    .with_ranking(Ranking::from(strategy)),
                                TOP_K,
                                &mut scratch,
                                &mut lexical,
                                &mut hits,
                            )
                            .expect("the corpus has a lexical index");
                        hits.len()
                    });
                });
            }
        }
        group.finish();
    }
}

criterion_group! {
    name = benches;
    config = esp_agent_bench::config();
    targets = search
}
criterion_main!(benches);
