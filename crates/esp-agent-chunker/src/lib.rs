//! Splits documents into traceable, token-bounded passages for `esp-agent` on ESP32 chips.
//!
//! A [`Chunker`] cuts a text into [`Passage`]s that firmware can index. Each passage is an
//! exact slice of the source, comes with its document ID, its position, its byte range, and
//! an optional section tag, and fits a token budget that is counted on the original slice
//! with the tokenizer of an [`Embedder`](esp_agent_model::Embedder), unknown tokens
//! included. The crate is a layer of [`esp-agent`](https://docs.rs/esp-agent), which
//! re-exports it with its opt-in `chunker` feature, and it builds on `esp-agent-model` only,
//! so it needs no document store.
//!
//! # Splitting a text
//!
//! ```rust,ignore
//! use esp_agent_chunker::{ChunkConfig, Chunker};
//! use esp_agent_model::{Embedder, Model, model};
//!
//! static POTION: Model = model!("model");
//!
//! let embedder = Embedder::new(POTION);
//! let config = ChunkConfig::Recursive {
//!     min_tokens: 16,
//!     max_tokens: 96,
//!     overlap_tokens: 8,
//!     separators: &["\n\n", "\n", " "],
//! };
//! let chunker = Chunker::new(&embedder, config)?;
//! let text = "Device log\nTemperature sensor connected.\n";
//! for passage in chunker.split(1, text)? {
//!     assert_eq!(passage.text, &text[passage.metadata.range]);
//! }
//! ```
//!
//! # Choosing a strategy
//!
//! [`ChunkConfig::Recursive`] cuts at the separators you list, in priority order, and never
//! embeds text. [`ChunkConfig::Semantic`] splits oversized sentences and lines before
//! embedding each resulting unit once. It cuts when the next unit would exceed the budget
//! or the topic changes after the passage reaches the preferred minimum. Both strategies use
//! `max_tokens` as a hard limit and `min_tokens` as a preference. `overlap_tokens` limits
//! how many tokens a passage can repeat from a contiguous suffix of the previous passage.
//! A cut inside a word can leave
//! part of that word in the overlap.
//!
//! The overlap shrinks, down to nothing, when the passage would not fit with it, and it
//! never changes where a passage is cut. A text that the model knows nothing about still
//! becomes passages, because every unknown word counts as one token.
//!
//! # Sections
//!
//! [`Chunker::split_sections`] takes sections that the caller has already identified, such as
//! the chapters of a manual. They must partition the text, and no passage or overlap crosses
//! one.
//!
//! # Indexing the passages
//!
//! The chunker is independent of search. To index passages, split with the embedder of the
//! store and insert each passage text with the payload you need, such as its metadata. A hit
//! then leads back to the source through the byte range of its metadata.
#![no_std]
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

extern crate alloc;

mod chunker;
mod config;
mod passage;
mod ranges;
mod recursive;
mod semantic;

#[doc(inline)]
pub use chunker::Chunker;
#[doc(inline)]
pub use config::{ChunkConfig, ChunkError};
#[doc(inline)]
pub use passage::{Metadata, Passage, Section};
