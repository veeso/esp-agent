//! Checks that a packed corpus artifact loads in place and that every defect is an error.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::mem::size_of;
use std::path::Path;

use esp_agent_corpus_packer::{CorpusPackerConfig, SourceDocument, pack_corpus, reseal};
use esp_agent_model::{Embedder, EmbedderConfig, Model, model};
use esp_agent_ranking::_private::{LexicalSource, PackedLexicalIndex};
use esp_agent_ranking::{LexicalConfig, LexicalIndex, Query, Ranking, SearchError};
use esp_agent_retrieval::{PackedCorpus, PackedCorpusError, PackedDocument, PackedPassage};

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

fn artifact() -> Vec<u8> {
    pack_corpus(Path::new(TINY_DIR), &DOCS, &CorpusPackerConfig::default()).unwrap()
}

thread_local! {
    static ALLOCS_BEFORE_FAILURE: Cell<Option<usize>> = const { Cell::new(None) };
}

struct FailingAllocator;

// SAFETY: This allocator either reports failure or forwards unchanged arguments to System.
// Its failure counter is thread-local and does not allocate.
unsafe impl GlobalAlloc for FailingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let fail = ALLOCS_BEFORE_FAILURE
            .try_with(|left| match left.get() {
                Some(0) => {
                    left.set(None);
                    true
                }
                Some(n) => {
                    left.set(Some(n - 1));
                    false
                }
                None => false,
            })
            .unwrap_or(false);
        if fail {
            return std::ptr::null_mut();
        }
        // SAFETY: The caller supplies a valid allocation layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: The caller supplies the pointer and layout of a live allocation from System.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: FailingAllocator = FailingAllocator;

#[test]
fn loading_returns_an_error_when_metadata_does_not_fit_the_heap() {
    let bytes = artifact();
    let embedder = Embedder::new(TINY);
    for table in 0..2 {
        ALLOCS_BEFORE_FAILURE.set(Some(table));
        let result = PackedCorpus::from_bytes(embedder, &bytes);
        ALLOCS_BEFORE_FAILURE.set(None);
        assert_eq!(
            result.err(),
            Some(PackedCorpusError::InsufficientMemory),
            "metadata table {table}"
        );
    }
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn put(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

#[test]
fn loads_documents_passages_and_bytes() {
    let bytes = artifact();
    let corpus = PackedCorpus::from_bytes(Embedder::new(TINY), &bytes).unwrap();
    assert_eq!(corpus.as_bytes(), &bytes[..]);
    let names: Vec<&str> = corpus.documents().iter().map(|d| d.name).collect();
    assert_eq!(names, ["pump.md", "valve.md"]);
    for (doc, source) in corpus.documents().iter().zip(DOCS) {
        assert_eq!(doc.text, source.text);
    }
    for index in 0..corpus.len() {
        let passage = corpus.passage(index).unwrap();
        let text = corpus.documents()[passage.document as usize].text;
        assert_eq!(corpus.text(index), Some(&text[passage.range()]));
    }
    assert_eq!(
        (corpus.passage(corpus.len()), corpus.text(corpus.len())),
        (None, None)
    );
    assert!(corpus.has_lexical_index());
    assert_eq!(
        corpus.heap_size(),
        corpus.len() * size_of::<PackedPassage>() + 2 * size_of::<PackedDocument<'_>>()
    );
    assert_eq!(size_of::<PackedPassage>(), 12);
}

#[test]
fn an_empty_document_keeps_its_place_without_passages() {
    let docs = [
        SourceDocument {
            name: "empty.md",
            text: "",
        },
        DOCS[1],
    ];
    let bytes = pack_corpus(Path::new(TINY_DIR), &docs, &CorpusPackerConfig::default()).unwrap();
    let corpus = PackedCorpus::from_bytes(Embedder::new(TINY), &bytes).unwrap();
    assert_eq!(
        corpus.documents()[0],
        PackedDocument {
            name: "empty.md",
            text: ""
        }
    );
    assert!((0..corpus.len()).all(|i| corpus.passage(i).unwrap().document == 1));
    let none = pack_corpus(Path::new(TINY_DIR), &[], &CorpusPackerConfig::default()).unwrap();
    assert!(
        PackedCorpus::from_bytes(Embedder::new(TINY), &none)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn zero_passage_searches_validate_ranking_before_returning_no_hits() {
    let config = CorpusPackerConfig {
        lexical: None,
        ..CorpusPackerConfig::default()
    };
    let bytes = pack_corpus(Path::new(TINY_DIR), &[], &config).unwrap();
    let corpus = PackedCorpus::from_bytes(Embedder::new(TINY), &bytes).unwrap();
    assert!(corpus.is_empty());
    assert!(corpus.search(Query::new("pump"), 3).unwrap().is_empty());
    for (ranking, error) in [
        (Ranking::lexical(), SearchError::MissingLexicalIndex),
        (Ranking::hybrid(2.0), SearchError::InvalidWeight),
        (Ranking::word_overlap(), SearchError::UnsupportedRanking),
    ] {
        assert_eq!(
            corpus.search(Query::new("pump").with_ranking(ranking), 3),
            Err(error)
        );
    }
}

#[test]
fn rejects_an_incompatible_embedder() {
    static OTHER: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
    static INT8_ROW: Model = model!(
        "../esp-agent-model/tests/fixtures/tiny-3d",
        encoding = "int8-row"
    );
    let bytes = artifact();
    assert_eq!(
        PackedCorpus::from_bytes(Embedder::new(OTHER), &bytes).err(),
        Some(PackedCorpusError::ModelMismatch {
            expected: OTHER.fingerprint(),
            found: TINY.fingerprint()
        })
    );

    assert_eq!(INT8_ROW.dim(), TINY.dim());
    assert_ne!(INT8_ROW.fingerprint(), TINY.fingerprint());
    assert_eq!(
        PackedCorpus::from_bytes(Embedder::new(INT8_ROW), &bytes).err(),
        Some(PackedCorpusError::ModelMismatch {
            expected: INT8_ROW.fingerprint(),
            found: TINY.fingerprint()
        })
    );

    let mut shorter = EmbedderConfig::default();
    shorter.max_length = 256;
    let mut raw = EmbedderConfig::default();
    raw.normalize = false;
    for config in [shorter, raw] {
        assert_eq!(
            PackedCorpus::from_bytes(Embedder::with_config(TINY, config), &bytes).err(),
            Some(PackedCorpusError::ConfigMismatch)
        );
    }
}

#[test]
fn rejects_every_truncation() {
    let bytes = artifact();
    for end in 0..bytes.len() {
        assert_eq!(
            PackedCorpus::from_bytes(Embedder::new(TINY), &bytes[..end]).err(),
            Some(PackedCorpusError::Truncated),
            "{end}"
        );
    }
}

#[test]
fn accepts_flash_padding_only_outside_the_declared_length() {
    let embedder = Embedder::new(TINY);
    for lexical in [None, Some(LexicalConfig::default())] {
        let config = CorpusPackerConfig {
            lexical,
            ..CorpusPackerConfig::default()
        };
        let mut bytes = pack_corpus(Path::new(TINY_DIR), &DOCS, &config).unwrap();
        let artifact_len = bytes.len();
        bytes.extend([0xff; 4]);
        let corpus = PackedCorpus::from_bytes(embedder, &bytes).unwrap();
        assert_eq!(corpus.as_bytes(), &bytes[..artifact_len]);

        let padded_len = u32::try_from(bytes.len()).unwrap();
        put(&mut bytes, 16, padded_len);
        reseal(&mut bytes);
        assert_eq!(
            PackedCorpus::from_bytes(embedder, &bytes).err(),
            Some(PackedCorpusError::InvalidLayout),
            "lexical: {lexical:?}"
        );
    }
}

#[test]
fn rejects_a_valid_lexical_index_with_the_wrong_passage_count() {
    let mut bytes = artifact();
    assert!(u32_at(&bytes, 48) > 1);
    let mut index = LexicalIndex::new(LexicalConfig::default());
    index.insert("pump");
    let lexical_at = u32_at(&bytes, 84) as usize;
    bytes.truncate(lexical_at);
    index.encode_packed(&mut bytes).unwrap();
    let section = &bytes[lexical_at..];
    assert_eq!(PackedLexicalIndex::parse(section).unwrap().len(), 1);

    let lexical_len = u32::try_from(section.len()).unwrap();
    let total_len = u32::try_from(bytes.len()).unwrap();
    put(&mut bytes, 88, lexical_len);
    put(&mut bytes, 16, total_len);
    reseal(&mut bytes);
    assert_eq!(
        PackedCorpus::from_bytes(Embedder::new(TINY), &bytes).err(),
        Some(PackedCorpusError::InvalidLexicalIndex)
    );
}

#[test]
fn rejects_a_flipped_low_bit_in_each_byte_without_panicking() {
    let bytes = artifact();
    for at in 0..bytes.len() {
        let mut broken = bytes.clone();
        broken[at] ^= 0x01;
        let error = PackedCorpus::from_bytes(Embedder::new(TINY), &broken).err();
        match at {
            0..8 => assert_eq!(
                error,
                Some(PackedCorpusError::NotAPackedCorpus),
                "byte {at}"
            ),
            8..12 => assert_eq!(
                error,
                Some(PackedCorpusError::UnsupportedVersion {
                    found: u32_at(&broken, 8)
                }),
                "byte {at}"
            ),
            // A changed `total_len` either points past the bytes or shortens the checksummed range.
            16..20 => assert!(
                matches!(
                    error,
                    Some(PackedCorpusError::Truncated | PackedCorpusError::ChecksumMismatch)
                ),
                "byte {at}"
            ),
            _ => assert_eq!(
                error,
                Some(PackedCorpusError::ChecksumMismatch),
                "byte {at}"
            ),
        }
    }
}

#[test]
fn rejects_structurally_invalid_artifacts_with_a_valid_checksum() {
    let bytes = artifact();
    let section = |field: usize| u32_at(&bytes, field) as usize;
    let (passages, text, vectors, lexical) = (section(60), section(68), section(76), section(84));
    // A passage of the pump manual whose end falls inside the two bytes of `ö` in `Größe`.
    let pump = include_str!("fixtures/pump.md");
    let inside_char = (pump.find("Größe").unwrap() + 3) as u32;
    type Mutation = Box<dyn Fn(&mut Vec<u8>)>;
    let cases: Vec<(&str, Mutation, PackedCorpusError)> = vec![
        (
            "encoding",
            Box::new(|b| put(b, 32, 1)),
            PackedCorpusError::UnsupportedEncoding { found: 1 },
        ),
        (
            "unknown flag",
            Box::new(|b| put(b, 12, 0b11)),
            PackedCorpusError::InvalidLayout,
        ),
        (
            "passage count overflows",
            Box::new(|b| put(b, 48, u32::MAX)),
            PackedCorpusError::InvalidLayout,
        ),
        (
            "misaligned vectors",
            Box::new(move |b| put(b, 76, (vectors + 1) as u32)),
            PackedCorpusError::InvalidLayout,
        ),
        (
            "lexical without flag",
            Box::new(|b| put(b, 12, 0)),
            PackedCorpusError::InvalidLayout,
        ),
        (
            "passage past its document",
            Box::new(move |b| put(b, passages + 8, u32::MAX)),
            PackedCorpusError::InvalidPassage { index: 0 },
        ),
        (
            "passage splits a character",
            Box::new(move |b| {
                put(b, passages + 4, 0);
                put(b, passages + 8, inside_char);
            }),
            PackedCorpusError::InvalidPassage { index: 0 },
        ),
        (
            "document out of range",
            Box::new(move |b| put(b, passages, 2)),
            PackedCorpusError::InvalidPassage { index: 0 },
        ),
        (
            "invalid UTF-8 name",
            Box::new(move |b| b[text] = 0xff),
            PackedCorpusError::InvalidDocument { index: 0 },
        ),
        (
            "NaN vector",
            Box::new(move |b| {
                b[vectors + 4..vectors + 8].copy_from_slice(&f32::NAN.to_le_bytes());
            }),
            PackedCorpusError::NonFiniteVector { passage: 0 },
        ),
        (
            "infinite vector",
            Box::new(move |b| {
                b[vectors..vectors + 4].copy_from_slice(&f32::INFINITY.to_le_bytes());
            }),
            PackedCorpusError::NonFiniteVector { passage: 0 },
        ),
        (
            "broken postings",
            Box::new(move |b| put(b, lexical + 4, 0)),
            PackedCorpusError::InvalidLexicalIndex,
        ),
    ];
    for (name, mutate, expected) in cases {
        let mut broken = bytes.clone();
        mutate(&mut broken);
        reseal(&mut broken);
        assert_eq!(
            PackedCorpus::from_bytes(Embedder::new(TINY), &broken).err(),
            Some(expected),
            "{name}"
        );
    }
}
