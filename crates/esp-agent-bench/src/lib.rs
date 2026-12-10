//! Shared inputs for the host benchmarks of `esp-agent`.
//!
//! The benchmarks run on a regular computer with every supported model. Their numbers do not match the chip, but they show whether a change makes
//! the library faster or slower.
//!
//! The quality baseline runs the labeled cases of the example firmware: this crate includes
//! `examples/common/src/baseline.rs`, `corpus.rs`, and `console.rs`, and the simulated home of
//! `examples/home-assistant/src/home.rs`, by path, so the host and the board run one workload.
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

extern crate alloc;

#[path = "../../../examples/common/src/baseline.rs"]
pub mod baseline;
#[doc(hidden)]
#[path = "../../../examples/common/src/console.rs"]
pub mod console;
#[path = "../../../examples/common/src/corpus.rs"]
pub mod corpus;
#[doc(hidden)]
#[expect(
    clippy::new_without_default,
    reason = "the firmware example is included as it is, and `Home` is not a library type"
)]
#[path = "../../../examples/home-assistant/src/home.rs"]
pub mod home;
pub mod quality;
pub mod report;

use std::time::Duration;

use baseline::ModelSpec;
use criterion::Criterion;
use esp_agent::model::{Model, model};

/// A supported model together with the pinned revision it was downloaded at.
#[derive(Debug, Clone, Copy)]
pub struct BenchModel {
    /// The name, revision, and checksums of the model.
    pub spec: ModelSpec,
    /// The model embedded in the benchmark binary.
    pub model: Model,
}

/// Every supported model, in the order of [`baseline::MODELS`].
pub static MODELS: [BenchModel; 3] = [
    BenchModel {
        spec: baseline::POTION_BASE_2M,
        model: model!("../../examples/common/model"),
    },
    BenchModel {
        spec: baseline::PUBMEDBERT_BASE_EMBEDDINGS_2M,
        model: model!("../../examples/common/models/pubmedbert-base-embeddings-2M"),
    },
    BenchModel {
        spec: baseline::POTION_BASE_4M,
        model: model!("../../examples/common/models/potion-base-4M"),
    },
];

/// A short sentence, the typical query.
pub const SENTENCE: &str = "The quick brown fox jumps over the lazy dog.";

/// A Latin sentence with accented letters, which normalization has to decompose.
pub const ACCENTED: &str = "Où est le café? L'élève a reçu un prix à Noël.";

/// A Chinese sentence, which normalization pads with spaces around every character.
pub const CJK: &str = "今天天气很好，我们一起去公园散步吧，然后吃晚饭。";

/// Long made-up words that end in a rune the vocabulary lacks.
///
/// The tokenizer matches every letter of a word piece by piece and then drops the whole
/// word, which is the slowest path of the greedy longest match.
pub const UNKNOWN_WORDS: &str = "xqzvbkxqzvbkxqzvbkxqzvbkxqzvbkxqzvbkxqzvbkᚠ \
    qzxvkbqzxvkbqzxvkbqzxvkbqzxvkbqzxvkbqzxvkbqzxvkbᚠ \
    zvqxbkzvqxbkzvqxbkzvqxbkzvqxbkzvqxbkzvqxbkzvqxbkzvqxbkᚠ \
    kbxqvzkbxqvzkbxqvzkbxqvzkbxqvzkbxqvzkbxqvzkbxqvzkbxqvzkbxqvzᚠ \
    vzkbxqvzkbxqvzkbxqvzkbxqvzkbxqvzkbxqvzkbxqvzkbxqvzkbxqvzkbxqvzkbxqᚠ \
    bxqkzvbxqkzvbxqkzvbxqkzvbxqkzvbxqkzvbxqkzvbxqkzvbxqkzvbxqkzvbxqkzvbxqkzvᚠ \
    xkzqbvxkzqbvxkzqbvxkzqbvxkzqbvxkzqbvxkzqbvxkzqbvxkzqbvxkzqbvxkzqbvxkzqbvxkzqbvᚠ \
    qvbzxkqvbzxkqvbzxkqvbzxkqvbzxkqvbzxkqvbzxkqvbzxkqvbzxkqvbzxkqvbzxkqvbzxkqvbzxkqvbzxkᚠ \
    zbkvqxzbkvqxzbkvqxzbkvqxzbkvqxzbkvqxzbkvqxzbkvqxzbkvqxzbkvqxzbkvqxzbkvqxzbkvqxzbkvqxzbkvqxᚠ \
    vxqbzkvxqbzkvxqbzkvxqbzkvxqbzkvxqbzkvxqbzkvxqbzkvxqbzkvxqbzkvxqbzkvxqbzkvxqbzkvxqbzkvxqbzkvxqbzkᚠ";

/// The sentences of the example firmware, copied from its console.
pub const CORPUS_SENTENCES: [&str; 8] = [
    "The quick brown fox jumps over the lazy dog.",
    "A fast auburn fox leaps above a sleepy hound.",
    "Quarterly revenue grew 12% year over year.",
    "Qdrant is a vector search engine written in Rust.",
    "The ESP32-S3 is a dual-core microcontroller with Wi-Fi and Bluetooth.",
    "Paris is the capital of France and sits on the river Seine.",
    "Water boils at 100 degrees Celsius at sea level.",
    "Rust guarantees memory safety without a garbage collector.",
];

/// A long text of more than 512 potion tokens, the default truncation length.
#[must_use]
pub fn paragraph() -> String {
    CORPUS_SENTENCES.join(" ").repeat(8)
}

/// `len` distinct texts built from the sentences of the example firmware.
///
/// Text `i` is sentence `i % 8` followed by ` #i`, so the texts are deterministic.
#[must_use]
pub fn corpus(len: usize) -> Vec<String> {
    (0..len)
        .map(|i| {
            let sentence = CORPUS_SENTENCES[i % CORPUS_SENTENCES.len()];
            format!("{sentence} #{i}")
        })
        .collect()
}

/// Short measurement times that keep the whole run within the CI time budget.
#[must_use]
pub fn config() -> Criterion {
    Criterion::default()
        .warm_up_time(Duration::from_millis(300))
        .measurement_time(Duration::from_millis(1500))
        .sample_size(50)
}
