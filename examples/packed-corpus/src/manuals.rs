//! The packing and search settings of the packed-corpus console.

use esp_agent::Ranking;
use esp_agent::evidence::EvidenceLimits;

// ANCHOR: pack_settings
macro_rules! pack_manuals {
    ($embedder:expr, $model:tt, $sources:tt $(,)?) => {
        esp_agent::search::pack_corpus!(
            $embedder,
            model = $model,
            encoding = "int8-row",
            sources = $sources,
            chunker = recursive {
                min_tokens: 16,
                max_tokens: 64,
                overlap_tokens: 0,
                separators: ["\n\n", "\n", ". "],
            },
        )
    };
}
// ANCHOR_END: pack_settings

pub(crate) use pack_manuals;

/// The prompts that the banner lists, in the order that tells the story.
pub const TRY: [&str; 5] = [
    "What does error E42 mean?",
    "When should the impeller seal be replaced?",
    "How long is the valve stroke?",
    "How do I calibrate the actuator end stops?",
    "What does the controller cost?",
];

/// The hybrid ranking used to retrieve evidence candidates.
pub const RANKING: Ranking = Ranking::hybrid(0.7);

/// How many passages each question retrieves before the extraction.
pub const TOP_K: usize = 3;

/// One answer span of at most 256 bytes for each question.
pub const LIMITS: EvidenceLimits = EvidenceLimits::new(1, 256);
