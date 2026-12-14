//! Ranks firmware-defined labels by meaning and decides on the ranking, to classify text and
//! route requests. Re-exports [`esp-agent-classifier`](esp_agent_classifier).
//!
//! This module needs the `classifier` feature.
//!
//! # Classifying and routing text
//!
//! A [`SemanticClassifier`] ranks labels you define by how close their example phrases are in
//! meaning to a query. It needs no document store and no conversation. The same classifier
//! sorts a message into a category or routes a request to diagnostics, a manual lookup, or
//! device control:
//!
//! ```rust,ignore
//! use esp_agent::classifier::SemanticClassifier;
//! use esp_agent::model::Embedder;
//!
//! #[derive(Clone, PartialEq, Eq)]
//! enum Fault {
//!     Mechanical,
//!     Electrical,
//! }
//!
//! let embedder = Embedder::new(USEM);
//! let mut classifier = SemanticClassifier::new(&embedder);
//! classifier.add_examples(Fault::Mechanical, &["motor noise", "bearing vibration"])?;
//! classifier.add_examples(Fault::Electrical, &["short circuit", "voltage drop"])?;
//! let ranked = classifier.classify("The bearing is making a strange noise", 2);
//! // ranked[0].label is the candidate route, not a safety decision.
//! ```
//!
//! A label scores as its best example and appears once. Results come back as
//! [`ClassifiedResult`]s by descending cosine similarity, and labels with equal scores keep the
//! order in which they were first added. A `top_k` of zero, or a classifier with no labels,
//! returns no results. [`SemanticClassifier::similarity`] compares two texts, and
//! [`SemanticClassifier::add_prototype`] stores a vector you computed elsewhere and refuses one
//! that another model embedded.
//!
//! [`ClassifierLimits`] bound the classifier: 16 labels and 64 examples by default. An
//! addition that would exceed a limit returns a [`ClassifierError`] and stores nothing. Each
//! cached example costs `dim * 4 + 4` bytes, which is 260 bytes with a 64-dimension model and
//! about 16.3 KiB for the 64 default examples. Classification is prototype-based and does not
//! guarantee zero-shot generalization, and a score is a similarity, not a safety decision.
//!
//! # Matching, clarifying, or rejecting a request
//!
//! When firmware needs a decision instead of a ranking, [`SemanticClassifier::decide`] applies
//! a [`MatchPolicy`] to the same ranking:
//!
//! ```rust,ignore
//! use esp_agent::classifier::{MatchDecision, MatchPolicy};
//!
//! match classifier.decide("turn on the pump", &MatchPolicy::default())? {
//!     MatchDecision::Matched(route, evidence) => { /* act on route.label */ }
//!     MatchDecision::Ambiguous(routes, evidence) => { /* ask which one was meant */ }
//!     MatchDecision::Unknown(reason, evidence) => { /* say it is not supported */ }
//! }
//! ```
//!
//! A query is unknown, with an [`UnknownReason`], when it is empty, when the model knows none
//! or too few of its words, when the classifier has no labels, or when no label scores at
//! least the minimum similarity. A query that embeds to the zero vector is also unknown, even
//! when the minimum similarity is zero. With several viable labels, a lead under the minimum
//! margin, or equal scores, is ambiguous. Otherwise the best label is matched. The default
//! policy (0.20 similarity, 0.15 margin, and 0.5 known-token ratio) is a starting point
//! measured with Potion 2M, and [`PolicyError`] reports an invalid one. The [`Evidence`] of a
//! [`MatchDecision`] holds the numbers behind it. A decision is a label, not a command or a
//! safety decision.

#[doc(inline)]
pub use esp_agent_classifier::{
    ClassifiedResult, ClassifierError, ClassifierLimits, Evidence, MatchDecision, MatchPolicy,
    PolicyError, SemanticClassifier, UnknownReason,
};
