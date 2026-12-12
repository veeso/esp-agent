//! Checks the potion-2M model of the example firmware end to end.

use std::path::Path;

use esp_agent::model::{
    Embedder, EmbedderConfig, Model, Scratch, WordPieceTokenizer, cosine_similarity, model,
};
use esp_agent::search::{Agent, AgentError, Knowledge, SearchQuery};

#[path = "../../../examples/common/src/corpus.rs"]
mod corpus;
#[path = "../../../examples/common/src/results.rs"]
mod results;

use corpus::{CORPUS, TOP_K};

static POTION: Model = model!("../../examples/common/model");

#[test]
fn potion_vectors_have_the_model_dimension_and_unit_length() {
    let vector = Embedder::new(POTION).embed(CORPUS[0]);

    assert_eq!(POTION.dim(), 64);
    assert_eq!(POTION.vocab_size(), 29528);
    assert_eq!(vector.len(), POTION.dim());
    let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    assert!((norm - 1.0).abs() < 1e-5, "norm was {norm}");
}

#[test]
fn potion_ranks_related_sentences_above_unrelated_ones() {
    let embedder = Embedder::new(POTION);
    let stop = embedder.embed(CORPUS[0]);
    let replace = embedder.embed(CORPUS[1]);
    let wifi = embedder.embed(CORPUS[4]);

    assert!(cosine_similarity(&stop, &replace) > cosine_similarity(&stop, &wifi));
}

#[test]
fn potion_embed_with_matches_embed() {
    let embedder = Embedder::new(POTION);
    let mut scratch = Scratch::new();
    let mut out = vec![0.0; POTION.dim()];

    for sentence in CORPUS {
        embedder.embed_with(sentence, &mut scratch, &mut out);
        assert_eq!(out, embedder.embed(sentence), "{sentence}");
    }
}

#[test]
fn public_types_implement_debug() {
    fn assert_debug<T: core::fmt::Debug>() {}

    assert_debug::<Agent<'static, ()>>();
    assert_debug::<AgentError>();
    assert_debug::<Embedder>();
    assert_debug::<EmbedderConfig>();
    assert_debug::<Knowledge<()>>();
    assert_debug::<Model>();
    assert_debug::<WordPieceTokenizer>();
}

#[test]
fn potion_matches_the_firmware_ranking() {
    let mut knowledge = Knowledge::new(Embedder::new(POTION));
    knowledge.extend(CORPUS.map(|text| (text, ())));
    let agent = Agent::new(POTION, &knowledge).unwrap();
    let mut scratch = Scratch::new();

    for (question, expected) in [
        (
            "Where do I type the Wi-Fi password?",
            [(4, "0.810"), (3, "0.172"), (7, "0.131")],
        ),
        ("pump bearing", [(1, "0.690"), (0, "0.568"), (5, "0.283")]),
        (
            "best chocolate cake recipe",
            [(2, "0.095"), (3, "-0.009"), (7, "-0.018")],
        ),
    ] {
        let mut hits = Vec::with_capacity(TOP_K);
        agent.search(
            SearchQuery::new(question, TOP_K)
                .scratch(&mut scratch)
                .context_hits(&mut hits),
        );
        let mut lines = Vec::new();
        results::render_hits(&hits, &CORPUS, |line| lines.push(line.to_string()));
        let expected_lines: Vec<_> = (1..)
            .zip(expected)
            .map(|(rank, (index, score))| {
                let text = CORPUS[index];
                format!("  {rank}. [{score}] {text}")
            })
            .collect();
        assert_eq!(lines, expected_lines, "query was {question}");
    }
}

#[test]
fn packed_potion_answers_like_the_embedded_one() {
    let image = esp_agent_pack::pack(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/common/model"
    )))
    .unwrap();
    let loaded = Model::from_bytes(image.leak()).unwrap();
    for text in CORPUS {
        assert_eq!(
            Embedder::new(loaded).embed(text),
            Embedder::new(POTION).embed(text),
            "{text}"
        );
    }
}

#[test]
fn manual_lookup_respects_the_device_revision_and_active_error() {
    // ANCHOR: manual_lookup
    struct Manual {
        revision: u8,
        error: u16,
    }

    let mut manuals = Knowledge::new(Embedder::new(POTION));
    manuals.insert(
        "Press Reset.",
        Manual {
            revision: 1,
            error: 7,
        },
    );
    manuals.insert(
        "Hold Reset.",
        Manual {
            revision: 2,
            error: 7,
        },
    );
    manuals.insert(
        "Check the cable.",
        Manual {
            revision: 2,
            error: 9,
        },
    );
    let agent = Agent::new(POTION, &manuals).unwrap();
    let lookup = |revision| {
        agent.search(SearchQuery::new("Reset", 1).filter(|m: &Manual| m.revision == revision))
    };
    assert_eq!(lookup(2)[0].text, "Hold Reset.");
    assert!(lookup(3).is_empty());
    // ANCHOR_END: manual_lookup

    // ANCHOR: manual_hint
    let error = 9;
    let hits = agent.search(
        SearchQuery::new("Reset", 2)
            .filter(|m: &Manual| m.revision == 2)
            .hint(|m: &Manual| m.error == error),
    );
    // ANCHOR_END: manual_hint
    assert_eq!(hits[0].text, "Check the cable.");
    assert_eq!(hits[1].text, "Hold Reset.");
}
