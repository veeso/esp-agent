//! Indexes the manual of the PX-200 pump controller.

use alloc::vec::Vec;

use esp_agent::Embedder;
use esp_agent::chunker::{ChunkConfig, Chunker, Metadata, Section};
use esp_agent::evidence::EvidenceLimits;
use esp_agent::search::Corpus;

/// The manual, stored in flash: seven paragraphs separated by a blank line.
pub const TEXT: &str = concat!(
    "The PX-200 pump controller drives one centrifugal pump. The controller housing is rated IP54. The display shows the flow rate in liters per minute.\n\n",
    "Mount the controller on a vertical wall. Keep at least 20 cm of free space around the housing. Connect the supply cable to terminal X1.\n\n",
    "The motor temperature is sampled every 500 milliseconds. The controller stops the pump when the motor temperature exceeds 85°C. Then error E42 is shown on the display. The pump restarts only after the temperature falls below 60°C.\n\n",
    "The water temperature sensor is read every 2 seconds. The controller stops the pump when the water temperature exceeds 45°C. Then error E43 is shown on the display.\n\n",
    "Before opening the housing, disconnect the mains supply and wait 5 minutes. Replace the impeller seal every 2000 operating hours. Clean the inlet filter every month.\n\n",
    "Do not update the firmware while the pump is running. Stop the pump from the menu first. Then hold the Mode button for 10 seconds to start the update.\n\n",
    "The warranty covers manufacturing defects for 24 months. It does not cover damage caused by dry running.",
);

/// The section tag of each paragraph of [`TEXT`].
pub const SECTIONS: [&str; 7] = [
    "overview",
    "installation",
    "motor-protection",
    "water-protection",
    "maintenance",
    "firmware-update",
    "warranty",
];

/// How many passages each question retrieves before the extraction.
pub const TOP_K: usize = 3;

/// One answer span of at most 256 bytes for each question.
pub const LIMITS: EvidenceLimits = EvidenceLimits::new(1, 256);

/// Indexes a paragraph only when it fits in a single passage, preserving its procedure context.
///
/// The payload of each passage is its `Metadata`, which leads a span back to the manual.
pub fn index(embedder: &Embedder) -> Corpus<Metadata<'static>> {
    let mut sections = Vec::new();
    let mut start = 0;
    for tag in SECTIONS {
        let end = TEXT[start..]
            .find("\n\n")
            .map_or(TEXT.len(), |gap| start + gap + 2);
        sections.push(Section {
            range: start..end,
            tag: Some(tag),
        });
        start = end;
    }

    // ANCHOR: chunk
    let chunker = Chunker::new(
        embedder,
        ChunkConfig::Recursive {
            min_tokens: 0,
            max_tokens: 64.min(embedder.config().max_length),
            overlap_tokens: 0,
            separators: &["\n\n", "\n", ". "],
        },
    )
    .expect("the passage budget fits the embedder");
    // ANCHOR_END: chunk
    // ANCHOR: index
    let mut corpus = Corpus::new(*embedder);
    for passage in chunker
        .split_sections(1, TEXT, &sections)
        .expect("the sections partition the manual")
    {
        // A fragment could carry an instruction without the condition that governs it.
        if sections
            .iter()
            .any(|section| section.range == passage.metadata.range)
        {
            corpus.insert(passage.text, passage.metadata);
        }
    }
    // ANCHOR_END: index
    corpus
}
