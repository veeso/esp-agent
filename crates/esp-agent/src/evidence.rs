//! Extracts short, verbatim evidence from search hits. Re-exports
//! [`esp-agent-evidence`](esp_agent_evidence).
//!
//! This module needs the `evidence` feature, which enables `search`: the extractor reads the
//! hits of a [`Corpus`](crate::search::Corpus) search.
//!
//! # Extracting evidence
//!
//! [`EvidenceExtractor::new`] takes a reference to an [`Embedder`](crate::model::Embedder) and
//! creates an [`EvidenceExtractor`]. Search with the filters, hints, and ranking you need, then pass the
//! hits and the question to [`EvidenceExtractor::extract`]. Each [`EvidenceSpan`] is a verbatim
//! slice of one hit with its byte range, its hit, its corpus index, its payload, and its score,
//! and [`EvidenceLimits`] bound how many spans and bytes come back:
//!
//! ```rust,ignore
//! use esp_agent::evidence::{EvidenceExtractor, EvidenceLimits};
//! use esp_agent::search::Corpus;
//! use esp_agent::{Embedder, Model, Query, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//! static EMBEDDER: Embedder = Embedder::new(USEM);
//!
//! let mut corpus = Corpus::new(EMBEDDER);
//! corpus.insert("The motor automatically shuts down when its temperature exceeds 85°C.", ());
//! let question = "When does the motor shut down?";
//! let candidates = corpus.search(Query::new(question), 1)?;
//! let evidence = EvidenceExtractor::new(&EMBEDDER)
//!     .extract(question, &candidates, EvidenceLimits::new(2, 256))?;
//! ```
//!
//! Context cues expand spans to keep prerequisites, negations, and references. A span can
//! fall back to its whole passage, but the extractor rejects detected dangling references.
//! Keep governing conditions in the same hit as the instruction; the extractor cannot see
//! missing context across hit boundaries. [`EvidenceExtractor::with_settings`] sets the [`EvidencePolicy`], which holds
//! the similarity threshold, the identifier boost, and the [`ContextCues`] of the language, and
//! the [`ExtractorLimits`] that bound the work of one call.
//!
//! # Detecting abstention
//!
//! [`Evidence::is_abstention`] is `true` when no evidence was returned, even if a limit
//! prevented an otherwise suitable span from fitting.
//! [`Evidence::is_truncated`] is `true` when a limit left out candidates, sentences, or spans, and
//! [`Evidence::omitted`] counts what was left out:
//!
//! ```rust,ignore
//! if evidence.is_truncated() {
//!     // Report omissions, even if no evidence was returned.
//! }
//! if evidence.is_abstention() {
//!     // No evidence was returned.
//! }
//! ```
//!
//! # Tracing a span to its source
//!
//! The range of a span is relative to its hit. When the payload is the chunker's
//! `Metadata`, [`EvidenceSpan::source_range`] gives the range in the
//! source document.

#[doc(inline)]
pub use esp_agent_evidence::{
    ContextCues, Evidence, EvidenceError, EvidenceExtractor, EvidenceLimits, EvidencePolicy,
    EvidenceSpan, ExtractorLimits, Omitted, SpanContext,
};
