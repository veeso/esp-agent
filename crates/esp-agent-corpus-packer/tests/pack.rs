//! Checks the header, the passages, and the errors of a packed corpus artifact.

use std::path::Path;

use esp_agent_chunker::{ChunkConfig, Chunker};
use esp_agent_corpus_packer::{
    CorpusPackError, CorpusPackerConfig, HEADER_LEN, MAGIC, SourceDocument, VERSION, pack_corpus,
};
use esp_agent_model::{Embedder, Model, model};

static TINY: Model = model!("../esp-agent-model/tests/fixtures/tiny-3d");
const TINY_DIR: &str = "../esp-agent-model/tests/fixtures/tiny-3d";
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

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

#[test]
fn the_header_records_the_packing_inputs() {
    let config = CorpusPackerConfig::default();
    let bytes = pack_corpus(Path::new(TINY_DIR), &DOCS, &config).unwrap();
    let embedder = Embedder::new(TINY);
    let chunker = Chunker::new(&embedder, config.chunker).unwrap();
    let passages: usize = DOCS
        .iter()
        .enumerate()
        .map(|(i, d)| chunker.split(i as u64, d.text).unwrap().len())
        .sum();
    assert_eq!(bytes[..8], MAGIC);
    assert_eq!(u32_at(&bytes, 8), VERSION);
    assert_eq!(u32_at(&bytes, 12), 1, "lexical section flag");
    assert_eq!(u32_at(&bytes, 16) as usize, bytes.len());
    assert_eq!(u32_at(&bytes, 20) as usize, TINY.dim());
    assert_eq!(
        u64::from_le_bytes(bytes[24..32].try_into().unwrap()),
        TINY.fingerprint()
    );
    assert_eq!(
        (u32_at(&bytes, 32), u32_at(&bytes, 36), u32_at(&bytes, 40)),
        (0, 512, 1)
    );
    assert_eq!(
        (u32_at(&bytes, 44), u32_at(&bytes, 48) as usize),
        (2, passages)
    );
    assert_eq!(u32_at(&bytes, 52) as usize, HEADER_LEN);
    for section in [52, 60, 68, 76, 84] {
        assert_eq!(
            u32_at(&bytes, section) % 4,
            0,
            "section at {section} is aligned"
        );
    }
    assert_eq!(
        u32_at(&bytes, 80) as usize,
        passages * TINY.dim() * 4,
        "vector table size"
    );
}

#[test]
fn config_with_borrowed_separators_can_default() {
    fn config_or_default(config: Option<CorpusPackerConfig<'_>>) -> CorpusPackerConfig<'_> {
        config.unwrap_or_default()
    }

    let separators = ["\n\n", ". "];
    let chunker = ChunkConfig::Recursive {
        min_tokens: 4,
        max_tokens: 12,
        overlap_tokens: 3,
        separators: &separators,
    };
    let config = config_or_default(Some(CorpusPackerConfig {
        chunker,
        lexical: None,
        ..CorpusPackerConfig::default()
    }));
    assert!(config.lexical.is_none());
    assert!(config_or_default(None).lexical.is_some());
}

#[test]
fn passages_follow_the_custom_chunker_and_never_cross_documents() {
    let chunker = ChunkConfig::Recursive {
        min_tokens: 4,
        max_tokens: 12,
        overlap_tokens: 3,
        separators: &["\n\n", ". "],
    };
    let config = CorpusPackerConfig {
        chunker,
        lexical: None,
        ..CorpusPackerConfig::default()
    };
    let bytes = pack_corpus(Path::new(TINY_DIR), &DOCS, &config).unwrap();
    let passages = u32_at(&bytes, 60) as usize;
    let ranges: Vec<(u32, u32, u32)> = bytes[passages..passages + u32_at(&bytes, 64) as usize]
        .as_chunks::<12>()
        .0
        .iter()
        .map(|p| (u32_at(p, 0), u32_at(p, 4), u32_at(p, 8)))
        .collect();
    let reference = Chunker::new(&Embedder::new(TINY), chunker).unwrap();
    let mut want = Vec::new();
    for (index, doc) in DOCS.iter().enumerate() {
        for passage in reference.split(index as u64, doc.text).unwrap() {
            let range = passage.metadata.range;
            assert!(range.end <= doc.text.len());
            want.push((index as u32, range.start as u32, range.end as u32));
        }
    }
    assert_eq!(ranges, want);
    assert_eq!(
        (u32_at(&bytes, 12), u32_at(&bytes, 84), u32_at(&bytes, 88)),
        (0, 0, 0),
        "no lexical section"
    );
}

#[test]
fn packing_reports_bad_inputs() {
    let config = CorpusPackerConfig {
        chunker: ChunkConfig::Recursive {
            min_tokens: 0,
            max_tokens: 0,
            overlap_tokens: 0,
            separators: &[],
        },
        ..CorpusPackerConfig::default()
    };
    assert!(matches!(
        pack_corpus(Path::new(TINY_DIR), &DOCS, &config),
        Err(CorpusPackError::Chunk { document: 0, .. })
    ));
    assert!(matches!(
        pack_corpus(
            Path::new("missing-model"),
            &DOCS,
            &CorpusPackerConfig::default()
        ),
        Err(CorpusPackError::Model(_))
    ));
}
