use std::hint::black_box;

use criterion::measurement::WallTime;
use criterion::{BenchmarkGroup, Criterion, criterion_group, criterion_main};
use esp_agent::model::Embedder;
use esp_agent::ranking::{Query, Ranking};
use esp_agent::turns::Conversation;
use esp_agent_bench::MODELS;
use esp_agent_bench::shared_ranking::{
    CLASSIFIER_CASES, LAMP_CASES, LampHandler, RANKINGS, fixture_classifier, indexed_lamp_handler,
    lamp_filter, lamp_handler,
};

fn ranking(c: &mut Criterion) {
    for bench in &MODELS {
        let name = bench.spec.name;
        let embedder = Embedder::new(bench.model);
        let mut group = c.benchmark_group(format!("ranking/{name}"));
        for (id, ranking) in RANKINGS {
            // A classifier ranks labels only, so word overlap has no benchmark of its own.
            if ranking != Ranking::word_overlap() {
                let classifier = fixture_classifier(&embedder, ranking);
                let query = CLASSIFIER_CASES[0].query;
                group.bench_function(format!("classify_{id}"), |bencher| {
                    bencher.iter(|| {
                        classifier
                            .classify(
                                Query::new(black_box(query))
                                    .with_ranking(ranking)
                                    .filter(|label: &u16| *label != 0),
                                1,
                            )
                            .expect("the classifier has the postings its ranking needs")
                    });
                });
            }
            if ranking.needs_lexical_index() {
                bench_turn(&mut group, embedder, id, ranking, indexed_lamp_handler());
            } else {
                bench_turn(&mut group, embedder, id, ranking, lamp_handler());
            }
        }
        group.finish();
    }
}

fn bench_turn<const INDEXED: bool>(
    group: &mut BenchmarkGroup<'_, WallTime>,
    embedder: Embedder,
    id: &str,
    ranking: Ranking,
    mut handler: LampHandler<INDEXED>,
) {
    let mut conversation = Conversation::builder(embedder).context(2).build();
    let case = LAMP_CASES[0];
    group.bench_function(format!("turn_{id}"), |bencher| {
        bencher.iter(|| {
            conversation
                .turn(
                    Query::new(black_box(case.input))
                        .with_ranking(ranking)
                        .filter(lamp_filter),
                    case.min_similarity,
                    &mut handler,
                )
                .expect("the handler has the postings its ranking needs")
        });
    });
}

criterion_group! {
    name = benches;
    config = esp_agent_bench::config();
    targets = ranking
}
criterion_main!(benches);
