//! Verbatim evidence extraction for `esp-agent` on bare-metal ESP32 chips.
//!
//! The crate turns the hits of a search into short, attributed evidence: the sentences that
//! answer a question, with the prerequisites, negations, and safety qualifiers they depend on,
//! and the byte ranges that locate them in their source. It is extractive retrieval, not
//! learned span-level question answering: every span is a contiguous slice of one hit, and
//! the extractor never joins or rewrites text. It is a layer of
//! [`esp-agent`](https://docs.rs/esp-agent), which re-exports it with its `evidence` feature,
//! and it builds on [`esp-agent-model`](https://docs.rs/esp-agent-model),
//! [`esp-agent-ranking`](https://docs.rs/esp-agent-ranking), and
//! [`esp-agent-retrieval`](https://docs.rs/esp-agent-retrieval).
//!
//! # Extracting evidence
//!
//! Search a [`Corpus`](esp_agent_retrieval::Corpus) with the filters, hints, and ranking you
//! need, then pass the hits and the question to [`EvidenceExtractor::extract`]. The extractor
//! reads the hits, never the corpus. It embeds the question once, splits each hit into
//! sentences with their byte ranges, scores each sentence by its cosine similarity with the
//! question, and returns the sentences at or above the threshold as [`EvidenceSpan`]s:
//!
//! ```rust,ignore
//! use esp_agent_evidence::{EvidenceExtractor, EvidenceLimits};
//! use esp_agent_ranking::Query;
//!
//! let extractor = EvidenceExtractor::new(&embedder);
//! let question = "When does the motor shut down?";
//! let candidates = corpus.search(Query::new(question), 3)?;
//! let evidence = extractor.extract(question, &candidates, EvidenceLimits::new(2, 256))?;
//! for span in &evidence.spans {
//!     assert_eq!(span.text, &candidates[span.hit].text[span.range.clone()]);
//! }
//! ```
//!
//! A span is always one contiguous slice of one hit, with its range, the position of the hit,
//! its corpus index, its payload, and its score. Spans of one hit that touch merge into one,
//! and a span whose text another hit already holds, such as the overlap of two passages, is
//! returned once. When the payload is the `Metadata` of a chunker,
//! [`EvidenceSpan::source_range`] maps a span to the bytes of its source document.
//!
//! # Keeping context
//!
//! A selected sentence grows to the neighbors it depends on. A sentence that starts with an
//! opener such as "Then" continues the one before it. A qualifier such as "before" or
//! "do not" in an earlier sentence starts the span there, because a prerequisite or a
//! prohibition governs what follows. A following sentence that contains a qualifier belongs to
//! the span, along with any intervening sentences that start with an opener. A span of more than
//! [`ExtractorLimits::max_context_sentences`] sentences becomes the whole passage
//! ([`SpanContext::Passage`]) unless the passage starts with a dangling opener. The words are the
//! [`ContextCues`] of the [`EvidencePolicy`], which are English by default.
//!
//! Keep each procedure and its governing conditions together in the text of one hit. The
//! extractor cannot recover conditions omitted by the caller's passage boundaries, even if
//! search retrieves the neighboring passage.
//!
//! # Abstaining and reporting truncation
//!
//! [`Evidence::is_abstention`] is `true` when no span was returned, which can happen even when
//! the manual contains an answer.
//! [`Evidence::is_truncated`] is `true` when a limit left candidates, sentences, or spans out,
//! and [`Evidence::omitted`] counts what it left out. [`EvidenceLimits`] bound the output and
//! never cut a span. [`ExtractorLimits`] bound the work of one call, so its temporary memory
//! does not depend on the output limits. [`EvidenceExtractor::new`] creates the extractor
//! from an [`Embedder`](esp_agent_model::Embedder), and [`EvidenceExtractor::with_settings`] sets the
//! policy and the limits.

#![no_std]

extern crate alloc;

mod context;
mod evidence;
mod extractor;
mod sentences;
mod settings;

pub use evidence::{Evidence, EvidenceSpan, Omitted, SpanContext};
pub use extractor::EvidenceExtractor;
pub use settings::{ContextCues, EvidenceError, EvidenceLimits, EvidencePolicy, ExtractorLimits};
