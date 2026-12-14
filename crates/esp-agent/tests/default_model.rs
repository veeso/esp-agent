//! Checks the usem-500k-en model of the example firmware end to end.

use esp_agent::model::{
    Embedder, EmbedderConfig, Encoding, Model, Scratch, WordPieceTokenizer, cosine_similarity,
    model,
};
use esp_agent::search::{Agent, AgentError, Knowledge, SearchQuery};

#[path = "../../../examples/common/src/corpus.rs"]
mod corpus;
#[path = "../../../examples/common/src/results.rs"]
mod results;

use corpus::{CORPUS, TOP_K};

static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");

#[test]
fn default_model_vectors_have_the_model_dimension_and_unit_length() {
    let vector = Embedder::new(USEM).embed(CORPUS[0]);

    assert_eq!(USEM.dim(), 64);
    assert_eq!(USEM.vocab_size(), 8000);
    assert_eq!(vector.len(), USEM.dim());
    let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    assert!((norm - 1.0).abs() < 1e-5, "norm was {norm}");
}

#[test]
fn default_model_ranks_related_sentences_above_unrelated_ones() {
    let embedder = Embedder::new(USEM);
    let stop = embedder.embed(CORPUS[0]);
    let replace = embedder.embed(CORPUS[1]);
    let wifi = embedder.embed(CORPUS[4]);

    assert!(cosine_similarity(&stop, &replace) > cosine_similarity(&stop, &wifi));
}

#[test]
fn default_model_embed_with_matches_embed() {
    let embedder = Embedder::new(USEM);
    let mut scratch = Scratch::new();
    let mut out = vec![0.0; USEM.dim()];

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
fn default_model_matches_the_firmware_ranking() {
    let mut knowledge = Knowledge::new(Embedder::new(USEM));
    knowledge.extend(CORPUS.map(|text| (text, ())));
    let agent = Agent::new(USEM, &knowledge).unwrap();
    let mut scratch = Scratch::new();

    for (question, expected) in [
        (
            "Where do I type the Wi-Fi password?",
            [(4, "0.853"), (3, "0.168"), (7, "0.122")],
        ),
        ("pump bearing", [(1, "0.691"), (0, "0.570"), (5, "0.285")]),
        // Above `MIN_SEARCH_SCORE`: a known limit of this model on off-topic questions.
        (
            "best chocolate cake recipe",
            [(7, "0.337"), (0, "0.124"), (2, "0.093")],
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
fn packed_default_model_answers_like_the_embedded_one() {
    let image = include_bytes!("../../../examples/common/model/packed.bin");
    let loaded = Model::from_bytes(image).unwrap();
    assert_eq!(USEM.encoding(), Encoding::Int8PerRow);
    assert_eq!(loaded.encoding(), USEM.encoding());
    assert_eq!(loaded.fingerprint(), USEM.fingerprint());
    for text in CORPUS {
        assert_eq!(
            Embedder::new(loaded).embed(text),
            Embedder::new(USEM).embed(text),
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

    let mut manuals = Knowledge::new(Embedder::new(USEM));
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
    let agent = Agent::new(USEM, &manuals).unwrap();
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
