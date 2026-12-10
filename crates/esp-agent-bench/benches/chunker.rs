use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use esp_agent::chunker::{ChunkConfig, Chunker};
use esp_agent::model::Embedder;
use esp_agent_bench::{CORPUS_SENTENCES, MODELS};

/// The same limits for both strategies. They define a repeatable workload, not defaults.
const MIN_TOKENS: usize = 16;
const MAX_TOKENS: usize = 96;
const OVERLAP_TOKENS: usize = 8;

/// The topic threshold of the semantic strategy.
const THRESHOLD: f32 = 0.5;

/// Number of times the block of paragraphs repeats in the document.
const BLOCKS: usize = 8;

/// A document of paragraphs of two sentences each, repeated in blocks separated by blank lines.
fn document() -> String {
    let block = CORPUS_SENTENCES
        .chunks(2)
        .map(|pair| pair.join(" "))
        .collect::<Vec<_>>()
        .join("\n\n");
    vec![block; BLOCKS].join("\n\n")
}

fn chunk(c: &mut Criterion) {
    let text = document();
    for bench in &MODELS {
        let name = bench.spec.name;
        let embedder = Embedder::new(bench.model);
        let cases = [
            (
                "recursive",
                ChunkConfig::Recursive {
                    min_tokens: MIN_TOKENS,
                    max_tokens: MAX_TOKENS,
                    overlap_tokens: OVERLAP_TOKENS,
                    separators: &["\n\n", "\n", " "],
                },
            ),
            (
                "semantic",
                ChunkConfig::Semantic {
                    min_tokens: MIN_TOKENS,
                    max_tokens: MAX_TOKENS,
                    overlap_tokens: OVERLAP_TOKENS,
                    threshold: THRESHOLD,
                },
            ),
        ];

        let mut group = c.benchmark_group(format!("chunker/{name}"));
        group.throughput(Throughput::Bytes(text.len() as u64));
        for (strategy, config) in cases {
            let chunker = Chunker::new(&embedder, config).expect("the limits fit the model");
            let passages = chunker.split(1, &text).expect("the document splits");
            assert!(passages.len() > 1, "{name} {strategy}");
            assert_eq!(
                passages.last().map(|p| p.metadata.range.end),
                Some(text.len()),
                "{name} {strategy}"
            );
            group.bench_function(strategy, |bencher| {
                bencher.iter(|| chunker.split(1, black_box(&text)));
            });
        }
        group.finish();
    }
}

criterion_group! {
    name = benches;
    config = esp_agent_bench::config();
    targets = chunk
}
criterion_main!(benches);
