//! Splits documents into traceable, token-bounded passages that firmware can index. Re-exports
//! [`esp-agent-chunker`](esp_agent_chunker).
//!
//! This module needs the `chunker` feature. It does not need `search`, but its passages are
//! ready to index in a [`Corpus`](crate::search::Corpus).
//!
//! # Splitting documents into passages
//!
//! A [`Chunker`] cuts a document into [`Passage`]s that fit a token budget. Each passage is an
//! exact slice of the source, with its document ID, its position, its byte range, and an
//! optional section tag, all in its [`Metadata`]. Tokens are counted on the original slice
//! with the tokenizer of the embedder, unknown words included.
//! [`Chunker::new`] takes a reference to the embedder, copies it, and validates the
//! configuration:
//!
//! ```rust,ignore
//! use esp_agent::chunker::{ChunkConfig, Chunker};
//! use esp_agent::{Embedder, Model, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//! static EMBEDDER: Embedder = Embedder::new(USEM);
//!
//! let config = ChunkConfig::Recursive {
//!     min_tokens: 16,
//!     max_tokens: 96,
//!     overlap_tokens: 8,
//!     separators: &["\n\n", "\n", " "],
//! };
//! let chunker = Chunker::new(&EMBEDDER, config)?;
//! let text = "Device log\nTemperature sensor connected.\n";
//! for passage in chunker.split(1, text)? {
//!     assert_eq!(passage.text, &text[passage.metadata.range]);
//! }
//! ```
//!
//! [`ChunkConfig::Recursive`] cuts at the separators you list, in priority order, and never
//! embeds text. [`ChunkConfig::Semantic`] splits oversized sentences and lines before embedding
//! each resulting unit once. It cuts when the next unit would exceed the budget or the topic
//! changes after the passage reaches the preferred minimum. `max_tokens` is a hard limit
//! that includes the overlap, `min_tokens` is a preference, and the overlap repeats a
//! contiguous suffix of the previous passage and shrinks when the passage would not fit with
//! it. [`Chunker::new`] and the split methods return a [`ChunkError`] for an invalid
//! configuration or input.
//!
//! # Splitting known sections
//!
//! [`Chunker::split_sections`] takes [`Section`]s you have already identified, which must
//! partition the text, and never crosses one. Each passage carries the tag of its section, so a
//! search hit traces back to the section and the bytes it came from.

#[doc(inline)]
pub use esp_agent_chunker::{ChunkConfig, ChunkError, Chunker, Metadata, Passage, Section};
