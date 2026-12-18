//! Checks the usem-500k-en model of the example firmware end to end.

use esp_agent::model::{
    Embedder, EmbedderConfig, Encoding, Model, Scratch, WordPieceTokenizer, cosine_similarity,
    model,
};
use esp_agent::ranking::{Query, Ranking};
use esp_agent::search::{Corpus, LexicalConfig, LexicalIndex, LexicalScratch, SearchError};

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

    assert_debug::<Corpus<()>>();
    assert_debug::<Embedder>();
    assert_debug::<EmbedderConfig>();
    assert_debug::<Model>();
    assert_debug::<WordPieceTokenizer>();
}

#[test]
fn default_model_matches_the_firmware_ranking() {
    let embedder = Embedder::new(USEM);
    let mut corpus = Corpus::with_capacity(embedder, CORPUS.len());
    corpus.extend(CORPUS.map(|text| (text, ())));
    let mut scratch = Scratch::new();
    let mut lexical = LexicalScratch::new();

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
        corpus
            .search_into(
                Query::new(question),
                TOP_K,
                &mut scratch,
                &mut lexical,
                &mut hits,
            )
            .unwrap();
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
    let embedder = Embedder::new(USEM);
    // ANCHOR: manual_lookup
    struct Manual {
        revision: u8,
        error: u16,
    }

    let mut manuals = Corpus::new(embedder);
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
    let lookup = |revision| {
        manuals
            .search(
                Query::new("Reset").filter(|m: &Manual| m.revision == revision),
                1,
            )
            .unwrap()
    };
    assert_eq!(lookup(2)[0].text, "Hold Reset.");
    assert!(lookup(3).is_empty());
    // ANCHOR_END: manual_lookup

    // ANCHOR: manual_hint
    let error = 9;
    let hits = manuals
        .search(
            Query::new("Reset")
                .filter(|m: &Manual| m.revision == 2)
                .hint(|m: &Manual| m.error == error),
            2,
        )
        .unwrap();
    // ANCHOR_END: manual_hint
    assert_eq!(hits[0].text, "Check the cable.");
    assert_eq!(hits[1].text, "Hold Reset.");
}

#[test]
fn hybrid_lookup_finds_the_named_error_code() -> Result<(), SearchError> {
    let embedder = Embedder::new(USEM);
    // ANCHOR: hybrid_lookup
    use esp_agent::search::LexicalConfig;

    let mut corpus = Corpus::new(embedder).with_lexical_index(LexicalConfig::default());
    corpus.insert("Error E42: motor overheating", 42_u16);
    corpus.insert("Error E43: water overheating", 43_u16);

    let query = Query::new("Motor error E42")
        .with_ranking(Ranking::hybrid(0.7))
        .filter(|code: &u16| *code != 43)
        .hint(|code| *code == 42);
    let hits = corpus.search(query, 3)?;
    // ANCHOR_END: hybrid_lookup
    assert_eq!(*hits[0].payload, 42);
    assert!(hits.iter().all(|hit| *hit.payload != 43));
    assert!(hits[0].lexical.is_some());

    // ANCHOR: hybrid_size
    use esp_agent::search::LexicalIndex;

    let bytes = corpus.lexical_index().map(LexicalIndex::heap_size);
    // ANCHOR_END: hybrid_size
    assert!(bytes.is_some_and(|size| size > 0));
    Ok(())
}

#[test]
fn hybrid_lookup_ranks_the_named_code_in_a_three_text_manual() -> Result<(), SearchError> {
    let mut manual = Corpus::new(Embedder::new(USEM)).with_lexical_index(LexicalConfig::default());
    manual.insert(
        "Error E43 indicates excessive water temperature. Check the heating element.",
        43,
    );
    manual.insert(
        "Error E42 indicates excessive motor temperature. Allow the motor to cool before restarting.",
        42,
    );
    manual.insert(
        "Error E41 indicates a motor communication failure. Inspect the wiring.",
        41,
    );
    let hits = manual.search(
        Query::new("What should I do when I get error E42?").with_ranking(Ranking::hybrid(0.7)),
        3,
    )?;
    assert_eq!(*hits[0].payload, 42);
    assert!(hits[0].lexical.is_some());
    assert!(manual.lexical_index().map(LexicalIndex::heap_size) > Some(0));
    Ok(())
}
