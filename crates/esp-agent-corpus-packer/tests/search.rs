//! Checks that a packed corpus answers like an in-memory corpus, without copying its data.

#[path = "../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;

use std::mem::{size_of, size_of_val};
use std::path::Path;

use allocation_counter::{allocations_during, retained_heap_during};
use esp_agent_chunker::{ChunkConfig, ChunkError, Chunker};
use esp_agent_corpus_packer::{CorpusPackError, CorpusPackerConfig, SourceDocument, pack_corpus};
use esp_agent_model::{Embedder, Model, Scratch, model};
use esp_agent_pack::Encoding;
use esp_agent_ranking::{LexicalConfig, LexicalScratch, Query, Ranking, SearchError};
use esp_agent_retrieval::{Corpus, PackedCorpus, PackedPassage, TextHit};

static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");
const MODEL_DIR: &str = "../../examples/common/model";
const DOCS: [SourceDocument<'static>; 2] = [
    SourceDocument {
        name: "pump.md",
        text: include_str!("fixtures/pump.md"),
    },
    SourceDocument {
        name: "valve.md",
        text: include_str!("fixtures/valve.md"),
    },
];
const QUERIES: [&str; 6] = [
    "What does error E42 mean?",
    "valve stroke time",
    "E43",
    "calibrate CAL end stops",
    "zzzz qqqq",
    "",
];
const RANKINGS: [Ranking; 4] = [
    Ranking::semantic(),
    Ranking::lexical(),
    Ranking::hybrid(0.7),
    Ranking::reciprocal_rank(60),
];

#[test]
fn repeated_packing_releases_the_model_image() {
    let valid = config(true);
    let invalid = CorpusPackerConfig {
        chunker: ChunkConfig::Recursive {
            max_tokens: 0,
            min_tokens: 0,
            overlap_tokens: 0,
            separators: &[],
        },
        ..valid
    };
    let pack = |config: &CorpusPackerConfig<'_>| pack_corpus(Path::new(MODEL_DIR), &DOCS, config);
    drop(pack(&valid).unwrap());
    let success = retained_heap_during(|| {
        for _ in 0..2 {
            drop(pack(&valid).unwrap());
        }
    });
    let failure = retained_heap_during(|| {
        for _ in 0..2 {
            assert_eq!(
                pack(&invalid),
                Err(CorpusPackError::Chunk {
                    document: 0,
                    error: ChunkError::ZeroMaxTokens
                })
            );
        }
    });
    assert_eq!(
        (success, failure),
        (0, 0),
        "heap retained on success and failure"
    );
}

fn config(lexical: bool) -> CorpusPackerConfig<'static> {
    CorpusPackerConfig {
        encoding: Encoding::Int8PerRow,
        lexical: lexical.then(LexicalConfig::default),
        ..CorpusPackerConfig::default()
    }
}

fn artifact(lexical: bool) -> Vec<u8> {
    pack_corpus(Path::new(MODEL_DIR), &DOCS, &config(lexical)).unwrap()
}

/// Builds the reference: the same passages and settings, embedded and indexed on the heap.
fn in_memory(
    embedder: Embedder,
    docs: &[SourceDocument<'_>],
    lexical: Option<LexicalConfig>,
) -> Corpus<PackedPassage> {
    let chunker = Chunker::new(&embedder, CorpusPackerConfig::DEFAULT_CHUNKER).unwrap();
    let mut corpus = Corpus::new(embedder);
    if let Some(lexical) = lexical {
        corpus = corpus.with_lexical_index(lexical);
    }
    for (document, source) in docs.iter().enumerate() {
        for passage in chunker.split(document as u64, source.text).unwrap() {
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

/// Ranks, texts, payloads, and branch ranks agree exactly; scores within the documented tolerance.
fn assert_same_hits(
    got: &[TextHit<'_, PackedPassage>],
    want: &[TextHit<'_, PackedPassage>],
    case: &str,
) {
    assert_eq!(got.len(), want.len(), "{case}");
    for (g, w) in got.iter().zip(want) {
        assert_eq!(
            (g.index, g.text, g.payload),
            (w.index, w.text, w.payload),
            "{case}"
        );
        assert_eq!(
            (g.semantic.map(|c| c.rank), g.lexical.map(|c| c.rank)),
            (w.semantic.map(|c| c.rank), w.lexical.map(|c| c.rank)),
            "{case}"
        );
        for (branch, components) in [
            ("semantic", g.semantic.zip(w.semantic)),
            ("lexical", g.lexical.zip(w.lexical)),
        ] {
            if let Some((got, want)) = components {
                assert!(
                    (got.score - want.score).abs() <= PackedCorpus::SCORE_TOLERANCE,
                    "{case}: {branch} score {got_score} vs {want_score}",
                    got_score = got.score,
                    want_score = want.score
                );
            }
        }
        assert!(
            (g.score - w.score).abs() <= PackedCorpus::SCORE_TOLERANCE,
            "{case}: {g_score} vs {w_score}",
            g_score = g.score,
            w_score = w.score
        );
    }
}

#[test]
fn packed_search_matches_the_in_memory_corpus() {
    let embedder = Embedder::new(USEM);
    let (bytes, memory) = (
        artifact(true),
        in_memory(embedder, &DOCS, config(true).lexical),
    );
    let packed = PackedCorpus::from_bytes(embedder, &bytes).unwrap();
    assert_eq!(packed.len(), memory.len());
    for query in QUERIES {
        for ranking in RANKINGS {
            for top_k in [1, 3, 100] {
                let plain = (
                    packed.search(Query::new(query).with_ranking(ranking), top_k),
                    memory.search(Query::new(query).with_ranking(ranking), top_k),
                );
                let filtered = (
                    packed.search(
                        Query::new(query)
                            .with_ranking(ranking)
                            .filter(|p: &PackedPassage| p.document == 1),
                        top_k,
                    ),
                    memory.search(
                        Query::new(query)
                            .with_ranking(ranking)
                            .filter(|p: &PackedPassage| p.document == 1),
                        top_k,
                    ),
                );
                let hinted = (
                    packed.search(
                        Query::new(query)
                            .with_ranking(ranking)
                            .hint(|p: &PackedPassage| p.document == 0),
                        top_k,
                    ),
                    memory.search(
                        Query::new(query)
                            .with_ranking(ranking)
                            .hint(|p: &PackedPassage| p.document == 0),
                        top_k,
                    ),
                );
                for (got, want) in [plain, filtered, hinted] {
                    assert_same_hits(
                        &got.unwrap(),
                        &want.unwrap(),
                        &format!("{query:?} {ranking:?} {top_k}"),
                    );
                }
            }
        }
    }
}

#[test]
fn packed_search_honors_a_conflicting_hint_with_a_filter() {
    let embedder = Embedder::new(USEM);
    let (bytes, memory) = (
        artifact(true),
        in_memory(embedder, &DOCS, config(true).lexical),
    );
    let packed = PackedCorpus::from_bytes(embedder, &bytes).unwrap();
    let top_k = packed.len();
    let filtered = || {
        Query::<PackedPassage>::new("valve")
            .with_ranking(Ranking::hybrid(0.7))
            .filter(|p: &PackedPassage| p.document == 1)
    };
    let unhinted = memory.search(filtered(), top_k).unwrap();
    assert!(unhinted.len() >= 2);
    let preferred = *unhinted.last().unwrap().payload;
    // The hint promotes an eligible passage, but cannot admit any pump passage.
    let query = || filtered().hint(|p| p.document == 0 || *p == preferred);
    let got = packed.search(query(), top_k).unwrap();
    assert_eq!(got.first().map(|hit| hit.payload), Some(&preferred));
    assert!(got.iter().all(|hit| hit.payload.document == 1));
    assert_same_hits(
        &got,
        &memory.search(query(), top_k).unwrap(),
        "filter and hint",
    );
}

#[test]
fn each_model_encoding_round_trips_and_matches_in_memory_search() {
    static F32: Model = model!(
        "../esp-agent-model/tests/fixtures/tiny-3d",
        encoding = "f32"
    );
    static F16: Model = model!(
        "../esp-agent-model/tests/fixtures/tiny-3d",
        encoding = "f16"
    );
    static INT8_TABLE: Model = model!(
        "../esp-agent-model/tests/fixtures/tiny-3d",
        encoding = "int8-table"
    );
    static INT8_ROW: Model = model!(
        "../esp-agent-model/tests/fixtures/tiny-3d",
        encoding = "int8-row"
    );
    let docs = [
        SourceDocument {
            name: "greeting",
            text: "hello",
        },
        SourceDocument {
            name: "message",
            text: "hello hello world",
        },
    ];
    for (encoding, model) in [
        (Encoding::F32, F32),
        (Encoding::F16, F16),
        (Encoding::Int8PerTable, INT8_TABLE),
        (Encoding::Int8PerRow, INT8_ROW),
    ] {
        let config = CorpusPackerConfig {
            encoding,
            ..CorpusPackerConfig::default()
        };
        let bytes = pack_corpus(
            Path::new("../esp-agent-model/tests/fixtures/tiny-3d"),
            &docs,
            &config,
        )
        .unwrap();
        let embedder = Embedder::new(model);
        let packed = PackedCorpus::from_bytes(embedder, &bytes).unwrap();
        let memory = in_memory(embedder, &docs, config.lexical);
        for ranking in RANKINGS {
            let query = || Query::new("hello").with_ranking(ranking);
            let got = packed.search(query(), docs.len()).unwrap();
            assert_eq!(got.len(), docs.len(), "{encoding:?} {ranking:?}");
            assert_same_hits(
                &got,
                &memory.search(query(), docs.len()).unwrap(),
                &format!("{encoding:?} {ranking:?}"),
            );
        }
    }
}

#[test]
fn packed_search_preserves_the_lexical_candidate_limit() {
    static TINY: Model = model!(
        "../esp-agent-model/tests/fixtures/tiny-3d",
        encoding = "f32"
    );
    let docs = [
        SourceDocument {
            name: "long",
            text: "hello extra extra extra",
        },
        SourceDocument {
            name: "repeated",
            text: "hello hello",
        },
        SourceDocument {
            name: "short",
            text: "hello extra",
        },
    ];
    let default = CorpusPackerConfig::default();
    let limited = CorpusPackerConfig {
        lexical: Some(LexicalConfig { candidates: 1 }),
        ..default
    };
    let model_dir = Path::new("../esp-agent-model/tests/fixtures/tiny-3d");
    let embedder = Embedder::new(TINY);
    let query = || Query::new("hello").with_ranking(Ranking::reciprocal_rank(60));

    let memory = in_memory(embedder, &docs, limited.lexical);
    let expected = memory.search(query(), 1).unwrap();
    let bytes = pack_corpus(model_dir, &docs, &limited).unwrap();
    let packed = PackedCorpus::from_bytes(embedder, &bytes).unwrap();
    let hits = packed.search(query(), 1).unwrap();
    assert_same_hits(&hits, &expected, "one lexical candidate");
    assert_eq!(hits[0].payload.document, 0);
    assert_eq!(hits[0].payload.range(), 0..23);

    // With the default limit, both branches contribute to document 1 and it wins.
    let default_bytes = pack_corpus(model_dir, &docs, &default).unwrap();
    let default_packed = PackedCorpus::from_bytes(embedder, &default_bytes).unwrap();
    let default_hits = default_packed.search(query(), 1).unwrap();
    assert_eq!(default_hits[0].payload.document, 1);
}

#[test]
fn searches_an_unaligned_slice_followed_by_erased_flash() {
    let (bytes, memory) = (
        artifact(true),
        in_memory(Embedder::new(USEM), &DOCS, config(true).lexical),
    );
    let mut flash = Vec::<u8>::with_capacity(bytes.len() + 4098);
    let offset = 1 + (flash.as_ptr().addr() % 2);
    flash.resize(offset, 0_u8);
    flash.extend_from_slice(&bytes);
    flash.extend([0xff; 4096]);
    let unaligned = &flash[offset..];
    assert!(!unaligned.as_ptr().cast::<f32>().is_aligned());
    let packed = load_without_copy(unaligned, "unaligned flash slice");
    assert_eq!(packed.as_bytes(), &bytes[..]);
    for ranking in [Ranking::lexical(), Ranking::hybrid(0.7)] {
        let query = || Query::new("E42").with_ranking(ranking);
        let got = packed.search(query(), 3).unwrap();
        assert_same_hits(
            &got,
            &memory.search(query(), 3).unwrap(),
            &format!("{ranking:?}"),
        );
        assert!(
            got.iter()
                .any(|hit| hit.payload.document == 0 && hit.text.contains("Error E42 means"))
        );
        assert!(
            got.iter()
                .all(|hit| unaligned.as_ptr_range().contains(&hit.text.as_ptr()))
        );
    }

    let query = || Query::new("E42").with_ranking(Ranking::hybrid(0.7));
    let (mut scratch, mut lexical, mut hits) =
        (Scratch::new(), LexicalScratch::new(), Vec::with_capacity(3));
    let mut search = || packed.search_into(query(), 3, &mut scratch, &mut lexical, &mut hits);
    search().unwrap(); // warm
    let allocations = allocations_during(|| search().unwrap());
    assert_eq!(allocations, 0, "hybrid search over unaligned vectors");
}

#[test]
fn search_into_matches_search_without_allocating_when_warm() {
    let bytes = artifact(true);
    let corpus = PackedCorpus::from_bytes(Embedder::new(USEM), &bytes).unwrap();
    let (mut scratch, mut lexical, mut hits) =
        (Scratch::new(), LexicalScratch::new(), Vec::with_capacity(3));

    let query = || Query::new("E42").with_ranking(Ranking::lexical());
    // Warm BM25 buffers and hits, but give each call fresh embedding scratch.
    let mut search_lexical =
        || corpus.search_into(query(), 3, &mut Scratch::new(), &mut lexical, &mut hits);
    search_lexical().unwrap();
    let allocations = allocations_during(|| search_lexical().unwrap());
    assert_eq!(allocations, 0, "lexical search with cold embedding scratch");
    assert!(!hits.is_empty());

    for ranking in RANKINGS {
        let query = || Query::new("What does error E42 mean?").with_ranking(ranking);
        corpus
            .search_into(query(), 3, &mut scratch, &mut lexical, &mut hits)
            .unwrap(); // warm
        let allocations = allocations_during(|| {
            corpus
                .search_into(query(), 3, &mut scratch, &mut lexical, &mut hits)
                .unwrap();
        });
        assert_eq!(allocations, 0, "{ranking:?}");
        let plain = corpus.search(query(), 3).unwrap();
        assert_eq!(
            hits.iter()
                .map(|h| (h.index, h.score.to_bits()))
                .collect::<Vec<_>>(),
            plain
                .iter()
                .map(|h| (h.index, h.score.to_bits()))
                .collect::<Vec<_>>()
        );
    }
    let previous = hits.clone();
    assert!(!previous.is_empty());
    let invalid = Query::new("E42").with_ranking(Ranking::hybrid(2.0));
    assert_eq!(
        corpus.search_into(invalid, 3, &mut scratch, &mut lexical, &mut hits),
        Err(SearchError::InvalidWeight)
    );
    assert_eq!(hits, previous);

    let reject = Query::new("E42").filter(|_: &PackedPassage| false);
    corpus
        .search_into(reject, 3, &mut scratch, &mut lexical, &mut hits)
        .unwrap();
    assert!(
        hits.is_empty(),
        "a filter that rejects every passage clears hits"
    );

    hits.extend(previous);
    corpus
        .search_into(Query::new("E42"), 0, &mut scratch, &mut lexical, &mut hits)
        .unwrap();
    assert!(hits.is_empty(), "a zero limit clears hits");
}

#[test]
fn loading_copies_neither_vectors_nor_text() {
    let bytes = artifact(true);
    let alignment = align_of::<f32>();
    let mut storage = Vec::<u8>::with_capacity(bytes.len() + alignment - 1);
    let offset = storage.as_ptr().align_offset(alignment);
    storage.resize(offset, 0);
    storage.extend_from_slice(&bytes);
    let aligned = &storage[offset..];
    assert!(aligned.as_ptr().cast::<f32>().is_aligned());
    let corpus = load_without_copy(aligned, "aligned slice");
    let hits = corpus.search(Query::new("E42"), 3).unwrap();
    assert!(!hits.is_empty());
    assert!(
        hits.iter()
            .all(|hit| aligned.as_ptr_range().contains(&hit.text.as_ptr()))
    );
}

fn load_without_copy<'a>(bytes: &'a [u8], case: &str) -> PackedCorpus<'a> {
    let mut corpus = None;
    let mut retained = 0;
    let allocations = allocations_during(|| {
        retained = retained_heap_during(|| {
            corpus = Some(PackedCorpus::from_bytes(Embedder::new(USEM), bytes).unwrap());
        });
    });
    let corpus = corpus.unwrap();
    let metadata_bytes =
        size_of_val(corpus.documents()) + corpus.len() * size_of::<PackedPassage>();
    assert_eq!(
        (allocations, usize::try_from(retained).unwrap()),
        (2, metadata_bytes),
        "{case}: only the two metadata tables allocate and retain bytes"
    );
    corpus
}

#[test]
fn semantic_search_works_without_postings_but_lexical_rankings_do_not() {
    let bytes = artifact(false);
    let corpus = PackedCorpus::from_bytes(Embedder::new(USEM), &bytes).unwrap();
    assert!(!corpus.has_lexical_index());
    let memory = in_memory(Embedder::new(USEM), &DOCS, None);
    let query = || Query::new("Error E42 means the motor temperature is above 85 °C");
    let hits = corpus.search(query(), 3).unwrap();
    assert_same_hits(
        &hits,
        &memory.search(query(), 3).unwrap(),
        "semantic without postings",
    );
    assert!(
        hits.iter()
            .any(|hit| hit.payload.document == 0 && hit.text.contains("Error E42 means"))
    );
    for ranking in [Ranking::lexical(), Ranking::hybrid(0.7)] {
        assert_eq!(
            corpus
                .search(Query::new("E42").with_ranking(ranking), 3)
                .err(),
            Some(SearchError::MissingLexicalIndex)
        );
    }
    assert_eq!(
        corpus
            .search(Query::new("E42").with_ranking(Ranking::hybrid(2.0)), 0)
            .err(),
        Some(SearchError::InvalidWeight)
    );
    assert_eq!(
        corpus
            .search(Query::new("E42").with_ranking(Ranking::word_overlap()), 3)
            .err(),
        Some(SearchError::UnsupportedRanking)
    );
    assert!(corpus.search(Query::new("E42"), 0).unwrap().is_empty());
}
