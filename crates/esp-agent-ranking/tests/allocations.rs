//! Checks the allocation contract of the shared search path.

#[path = "../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;

use allocation_counter::allocations_during;
use esp_agent_model::{Embedder, Model, model};
use esp_agent_ranking::{HybridIndex, LexicalConfig, LexicalScratch, Query, Ranking};

static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

#[test]
fn hybrid_index_search_into_with_warm_buffers_does_not_allocate() {
    let embedder = Embedder::new(TINY_2D);
    let mut index = HybridIndex::with_capacity(embedder.dim(), LexicalConfig::default(), 4);
    for (text, payload) in [
        ("hello E43", 43_u16),
        ("hello E42", 42),
        ("fox E41", 41),
        ("world", 0),
    ] {
        index.insert(&embedder.embed(text), text, payload);
    }
    let rankings = [
        Ranking::semantic(),
        Ranking::lexical(),
        Ranking::hybrid(0.7),
        Ranking::reciprocal_rank(60),
    ];
    let mut scratch = LexicalScratch::new();
    let mut hits = Vec::with_capacity(3);
    let warm_vector = embedder.embed("hello fox world E42 E43 E41");
    for ranking in rankings {
        let query = Query::new("hello fox world E42 E43 E41").with_ranking(ranking);
        index
            .search_into(&warm_vector, query, 3, &mut scratch, &mut hits)
            .unwrap();
    }

    let vector = embedder.embed("hello E42");
    let (excluded, wanted) = (43_u16, 41_u16);
    for ranking in rankings {
        let allocations = allocations_during(|| {
            let query = Query::new("hello E42")
                .with_ranking(ranking)
                .filter(|code: &u16| *code != excluded)
                .hint(|code: &u16| *code == wanted);
            index
                .search_into(&vector, query, 3, &mut scratch, &mut hits)
                .unwrap();
        });
        assert_eq!(allocations, 0, "{ranking:?}");
        assert!(hits.iter().all(|hit| *hit.payload != excluded));
    }
}
