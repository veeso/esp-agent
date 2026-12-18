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
//! device control. [`SemanticClassifier::new`] creates it from a reference to an
//! [`Embedder`](crate::model::Embedder), and [`SemanticClassifier::with_limits`] sets your own
//! limits. The classifier keeps its own copy of the embedder:
//!
//! ```rust,ignore
//! use esp_agent::classifier::SemanticClassifier;
//! use esp_agent::{Embedder, Model, Query, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//! static EMBEDDER: Embedder = Embedder::new(USEM);
//!
//! #[derive(Clone, PartialEq, Eq)]
//! enum Fault {
//!     Mechanical,
//!     Electrical,
//! }
//!
//! let mut classifier = SemanticClassifier::new(&EMBEDDER);
//! classifier.add_examples(Fault::Mechanical, &["motor noise", "bearing vibration"])?;
//! classifier.add_examples(Fault::Electrical, &["short circuit", "voltage drop"])?;
//! let ranked = classifier.classify(Query::new("The bearing is making a strange noise"), 2)?;
//! // ranked[0].label is the candidate route, not a safety decision.
//! ```
//!
//! A label scores as its best example and appears once. Results come back as
//! [`RankedLabel`]s by descending cosine similarity, and labels with equal scores keep the
//! order in which they were first added. A `top_k` of zero, or a classifier with no labels,
//! returns no results. [`SemanticClassifier::similarity`] compares two texts, and
//! [`SemanticClassifier::add_prototype`] stores a vector you computed elsewhere and refuses one
//! that another model embedded.
//!
//! The [`Query`](crate::ranking::Query) of a classification carries the same
//! [`Ranking`](crate::ranking::Ranking), filter, and hint as a corpus search. A filter excludes
//! labels, and a hint ranks the labels it prefers first.
//! [`SemanticClassifier::with_lexical_index`] keeps BM25 postings of the example texts, so a
//! lexical or hybrid ranking can tell `E42` from `E43`:
//!
//! ```rust,ignore
//! use esp_agent::classifier::SemanticClassifier;
//! use esp_agent::ranking::LexicalConfig;
//! use esp_agent::{Query, Ranking};
//!
//! let mut classifier = SemanticClassifier::new(&EMBEDDER).with_lexical_index(LexicalConfig::default())?;
//! classifier.add_examples(42_u16, &["water error E42"])?;
//! classifier.add_examples(43_u16, &["motor error E43"])?;
//! classifier.add_examples(0_u16, &["motor service manual"])?;
//! let query = Query::new("motor error E42")
//!     .with_ranking(Ranking::hybrid(0.7))
//!     .filter(|label: &u16| *label != 0);
//! let labels = classifier.classify(query, 2)?;
//! ```
//!
//! The postings must exist before the first example, and they need the text of every
//! example, so a classifier with postings refuses [`SemanticClassifier::add_prototype`]. A
//! ranking that cannot run is a [`SearchError`](crate::ranking::SearchError), never an empty
//! result.
//!
//! [`ClassifierLimits`] bound the classifier: 16 labels and 64 examples by default. An
//! addition that would exceed a limit returns a [`ClassifierError`] and stores nothing. Each
//! cached example keeps its vector, label position, and example ordinal. On a 32-bit chip,
//! that is `dim * 4 + 8` bytes of payload, or 264 bytes with a 64-dimension model and 16,896
//! bytes for the 64 default examples. Classification is prototype-based and does not
//! guarantee zero-shot generalization, and a score is a similarity, not a safety decision.
//!
//! # Matching, clarifying, or rejecting a request
//!
//! When firmware needs a decision instead of a ranking, [`SemanticClassifier::decide`] applies
//! a [`MatchPolicy`] to the same ranking:
//!
//! ```rust,ignore
//! use esp_agent::classifier::{MatchDecision, MatchPolicy};
//! use esp_agent::ranking::Query;
//!
//! match classifier.decide(Query::new("turn on the pump"), &MatchPolicy::default())? {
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
//! safety decision. A policy calibrates cosine similarities, so
//! [`SemanticClassifier::decide`] accepts only the semantic ranking. A filter excludes labels
//! before the decision, and a hint never decides.

#[doc(inline)]
pub use esp_agent_classifier::{
    ClassifierError, ClassifierLimits, Evidence, MatchDecision, MatchPolicy, PolicyError,
    RankedLabel, SemanticClassifier, UnknownReason,
};
