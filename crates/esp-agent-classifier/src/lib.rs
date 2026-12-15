//! Semantic classification and routing for `esp-agent` on bare-metal ESP32 chips.
//!
//! The crate ranks firmware-defined labels by meaning and decides whether a query matches one
//! of them. It is a layer of
//! [`esp-agent`](https://docs.rs/esp-agent), which re-exports it with its opt-in
//! `classifier` feature, and it builds on the embedder of
//! [`esp-agent-model`](https://docs.rs/esp-agent-model) only, so classification needs
//! neither document search nor conversation turns.
//!
//! # Classifying text
//!
//! A [`SemanticClassifier`] keeps its own copy of an [`Embedder`](esp_agent_model::Embedder),
//! so it outlives the embedder it was built from. Each label
//! gets a few example phrases, which the classifier embeds once when you add them. A query
//! comes back as the labels closest in meaning, best first, with their scores:
//!
//! ```rust,ignore
//! use esp_agent_classifier::SemanticClassifier;
//! use esp_agent_model::{Embedder, Model, model};
//! use esp_agent_ranking::Query;
//!
//! static POTION: Model = model!("model");
//!
//! #[derive(Clone, PartialEq, Eq)]
//! enum Fault {
//!     Mechanical,
//!     Electrical,
//! }
//!
//! let embedder = Embedder::new(POTION);
//! let mut classifier = SemanticClassifier::new(&embedder);
//! classifier.add_examples(Fault::Mechanical, &["motor noise", "bearing vibration"])?;
//! classifier.add_examples(Fault::Electrical, &["short circuit", "voltage drop"])?;
//! let ranked = classifier.classify(Query::new("The bearing is making a strange noise"), 2)?;
//! // ranked[0].label is the candidate route, not a safety decision.
//! ```
//!
//! The same classifier routes a request to diagnostics, a manual lookup, or device
//! control: use the destinations as labels and act on the label that comes back.
//!
//! A score is a similarity, not a safety decision. Classification is prototype-based: it
//! compares a query with the examples you give and has no trained head, so it does not
//! guarantee zero-shot generalization.
//!
//! # Ranking
//!
//! A [`Query`](esp_agent_ranking::Query) carries the [`Ranking`](esp_agent_ranking::Ranking), a
//! filter that excludes labels, and a hint that ranks preferred labels first.
//! [`with_lexical_index`](SemanticClassifier::with_lexical_index) keeps BM25 postings of the
//! example texts, and must come before the first example, so a lexical or hybrid ranking can
//! tell `E42` from `E43`. A classifier with postings refuses prototypes, which have no text.
//! A ranking that cannot run is a [`SearchError`](esp_agent_ranking::SearchError), never an
//! empty result.
//!
//! A label scores as its best example, so adding phrases never lowers it, and each label
//! appears once. Results come back by descending cosine similarity, and labels with equal
//! scores keep the order in which they were first added. A query with no known words scores
//! every label `0.0`.
//!
//! # Deciding on a query
//!
//! A [`MatchPolicy`] sets the thresholds, and [`decide`](SemanticClassifier::decide) returns
//! a [`MatchDecision`] for the same classifier:
//!
//! ```rust,ignore
//! use esp_agent_classifier::{MatchDecision, MatchPolicy};
//!
//! match classifier.decide(Query::new("turn on the pump"), &MatchPolicy::default())? {
//!     MatchDecision::Matched(route, evidence) => { /* act on route.label */ }
//!     MatchDecision::Ambiguous(routes, evidence) => { /* ask which one was meant */ }
//!     MatchDecision::Unknown(reason, evidence) => { /* say it is not supported */ }
//! }
//! ```
//!
//! A query is [`Unknown`](MatchDecision::Unknown) when it is empty, when the model knows
//! none or too few of its words, when the classifier has no labels, or when no label scores
//! at least [`min_similarity`](MatchPolicy::min_similarity). A query that embeds to the zero
//! vector is also unknown, even when the minimum similarity is zero. Otherwise one viable
//! label is [`Matched`](MatchDecision::Matched). With several viable labels, a lead under
//! [`min_margin`](MatchPolicy::min_margin), or equal scores, makes the decision
//! [`Ambiguous`](MatchDecision::Ambiguous), holding the labels to choose from. Every
//! decision carries its [`Evidence`]: the best score, the lead over the runner-up, and the
//! share of known tokens.
//!
//! A policy calibrates cosine similarities, so [`decide`](SemanticClassifier::decide) accepts
//! only the semantic ranking. A filter excludes labels before the decision, and a hint never
//! decides.
//!
//! A decision names a label. It is not a command and not a safety decision: firmware still
//! checks the request against its own rules and device state before it acts. The
//! [defaults](MatchPolicy::DEFAULT) are starting points measured with potion-2M. Measure
//! them again for another model. [`classify`](SemanticClassifier::classify) is the raw
//! ranking, without a policy.
//!
//! # Limits and memory
//!
//! [`ClassifierLimits`] bound a classifier: by default 16 labels and 64 examples in total.
//! An addition that would exceed a limit returns a [`ClassifierError`] and stores nothing.
//! Each example keeps its vector, label position, and example ordinal. On a 32-bit chip,
//! that is `dim * 4 + 8` bytes of payload, or 264 bytes with a 64-dimension model and 16,896
//! bytes for the 64 default examples. Results are bounded by
//! the number of labels. [`SemanticClassifier::add_prototype`] stores a vector you computed
//! elsewhere and refuses one from another model, one of the wrong length, or one with a
//! `NaN` or an infinity.
#![no_std]
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

extern crate alloc;

mod classifier;
mod policy;

#[doc(inline)]
pub use classifier::{ClassifierError, ClassifierLimits, RankedLabel, SemanticClassifier};
#[doc(inline)]
pub use policy::{Evidence, MatchDecision, MatchPolicy, PolicyError, UnknownReason};
