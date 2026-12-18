//! Packs corpora with `pack_corpus!` and loads them from bytes through the facade.

use std::path::Path;

use esp_agent::search::{Corpus, PackedCorpus, PackedCorpusError, PackedPassage, pack_corpus};
use esp_agent::{Embedder, EmbedderConfig, Model, Query, model};
use esp_agent_chunker::{ChunkConfig, Chunker};
use esp_agent_corpus_packer::{CorpusPackerConfig, Encoding, SourceDocument};
use esp_agent_ranking::LexicalConfig;

static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");

const PUMP_PATH: &str = "../esp-agent-corpus-packer/tests/fixtures/pump.md";
const VALVE_PATH: &str = "../esp-agent-corpus-packer/tests/fixtures/valve.md";
const PUMP: &str = include_str!("../../esp-agent-corpus-packer/tests/fixtures/pump.md");
const VALVE: &str = include_str!("../../esp-agent-corpus-packer/tests/fixtures/valve.md");

#[test]
fn pack_corpus_embeds_what_the_host_packer_writes() {
    let mut config = EmbedderConfig::default();
    config.max_length = 256;
    let embedder = Embedder::with_config(USEM, config);
    let corpus: PackedCorpus = pack_corpus!(
        embedder,
        model = "../../examples/common/model",
        encoding = "int8-row",
        sources = [
            "../esp-agent-corpus-packer/tests/fixtures/pump.md",
            "../esp-agent-corpus-packer/tests/fixtures/valve.md"
        ],
        embedder = { max_length: 256 },
        chunker = recursive {
            min_tokens: 16,
            max_tokens: 64,
            overlap_tokens: 8,
            separators: ["\n\n", ". "],
        },
        lexical = { candidates: 8 },
    )
    .unwrap();
    let host = esp_agent_corpus_packer::pack_corpus(
        Path::new("../../examples/common/model"),
        &[
            SourceDocument {
                name: PUMP_PATH,
                text: PUMP,
            },
            SourceDocument {
                name: VALVE_PATH,
                text: VALVE,
            },
        ],
        &CorpusPackerConfig {
            encoding: Encoding::Int8PerRow,
            embedder: config,
            chunker: ChunkConfig::Recursive {
                min_tokens: 16,
                max_tokens: 64,
                overlap_tokens: 8,
                separators: &["\n\n", ". "],
            },
            lexical: Some(LexicalConfig { candidates: 8 }),
        },
    )
    .unwrap();
    assert_eq!(corpus.as_bytes(), &host[..]);
    let best = corpus
        .search(Query::new("How long is the valve stroke?"), 1)
        .unwrap();
    assert_eq!(
        corpus.documents()[best[0].payload.document as usize].name,
        VALVE_PATH
    );
}

#[test]
fn pack_corpus_uses_the_semantic_chunker_settings() {
    let embedder = Embedder::new(USEM);
    let corpus = pack_corpus!(
        embedder,
        model = "../../examples/common/model",
        encoding = "int8-row",
        sources = "../esp-agent-corpus-packer/tests/fixtures/pump.md",
        chunker = semantic {
            min_tokens: 8,
            max_tokens: 64,
            overlap_tokens: 4,
            threshold: 0.7,
        },
    )
    .unwrap();
    let ranges = |config| {
        Chunker::new(&embedder, config)
            .unwrap()
            .split(0, PUMP)
            .unwrap()
            .into_iter()
            .map(|passage| passage.metadata.range)
            .collect::<Vec<_>>()
    };
    let semantic = ranges(ChunkConfig::Semantic {
        min_tokens: 8,
        max_tokens: 64,
        overlap_tokens: 4,
        threshold: 0.7,
    });
    assert_ne!(
        semantic,
        ranges(ChunkConfig::Recursive {
            min_tokens: 8,
            max_tokens: 64,
            overlap_tokens: 4,
            separators: &["\n\n", "\n", " "],
        })
    );
    assert_eq!(
        (0..corpus.len())
            .map(|index| corpus.passage(index).unwrap().range())
            .collect::<Vec<_>>(),
        semantic
    );
}

#[test]
fn pack_corpus_matches_in_memory_search_without_normalization() {
    let mut config = EmbedderConfig::default();
    config.normalize = false;
    let embedder = Embedder::with_config(USEM, config);
    let packed = pack_corpus!(
        embedder,
        model = "../../examples/common/model",
        encoding = "int8-row",
        sources = [
            "../esp-agent-corpus-packer/tests/fixtures/pump.md",
            "../esp-agent-corpus-packer/tests/fixtures/valve.md"
        ],
        embedder = { normalize: false },
    )
    .unwrap();
    let sources = [(PUMP_PATH, PUMP), (VALVE_PATH, VALVE)];
    let chunker = Chunker::new(&embedder, CorpusPackerConfig::DEFAULT_CHUNKER).unwrap();
    let mut memory = Corpus::new(embedder);
    for (document, (_, source)) in sources.iter().enumerate() {
        for passage in chunker.split(document as u64, source).unwrap() {
            let range = passage.metadata.range;
            memory.insert(
                passage.text,
                PackedPassage {
                    document: document as u32,
                    start: range.start as u32,
                    end: range.end as u32,
                },
            );
        }
    }
    let question = "How long is the valve stroke?";
    let actual = packed.search(Query::new(question), packed.len()).unwrap();
    let expected = memory.search(Query::new(question), memory.len()).unwrap();
    assert!(!expected.is_empty());
    assert_eq!(actual.len(), expected.len());
    for (got, want) in actual.iter().zip(&expected) {
        assert_eq!((got.index, got.payload), (want.index, want.payload));
        let document = got.payload.document as usize;
        let (name, source) = sources[document];
        assert_eq!(packed.documents()[document].name, name);
        assert_eq!(got.text, &source[got.payload.range()]);
        assert_eq!(got.text, want.text);
        assert!((got.score - want.score).abs() <= PackedCorpus::SCORE_TOLERANCE);
    }
}

#[test]
fn pack_corpus_reports_a_mismatched_embedder_at_run_time() {
    let mut config = EmbedderConfig::default();
    config.max_length = 128;
    let result = pack_corpus!(
        Embedder::with_config(USEM, config),
        model = "../../examples/common/model",
        encoding = "int8-row",
        sources = "../esp-agent-corpus-packer/tests/fixtures/pump.md",
    );
    assert_eq!(result.err(), Some(PackedCorpusError::ConfigMismatch));
}

#[test]
fn a_packed_corpus_loads_from_bytes() -> Result<(), PackedCorpusError> {
    let packed = esp_agent_corpus_packer::pack_corpus(
        Path::new("../../examples/common/model"),
        &[SourceDocument {
            name: "pump.md",
            text: PUMP,
        }],
        &CorpusPackerConfig {
            encoding: Encoding::Int8PerRow,
            ..CorpusPackerConfig::default()
        },
    )
    .unwrap();
    let artifact: &'static [u8] = Vec::leak(packed);
    // ANCHOR: from_bytes
    let embedder = Embedder::new(USEM);
    let corpus = PackedCorpus::from_bytes(embedder, artifact)?;
    let hits = corpus
        .search(Query::new("What does error E42 mean?"), 3)
        .expect("a semantic search cannot fail");
    // ANCHOR_END: from_bytes
    assert!(hits[0].text.contains("E42"));
    Ok(())
}
