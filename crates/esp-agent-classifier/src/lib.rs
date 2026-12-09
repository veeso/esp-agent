//! Semantic classification and routing for `esp-agent` on bare-metal ESP32 chips.
//!
//! The crate ranks firmware-defined labels by meaning. It is a layer of
//! [`esp-agent`](https://docs.rs/esp-agent), which re-exports it with its opt-in
//! `classifier` feature, and it builds on the embedder of
//! [`esp-agent-model`](https://docs.rs/esp-agent-model) only, so classification needs
//! neither document search nor conversation turns.
//!
//! # Classifying text
//!
//! A [`SemanticClassifier`] borrows an [`Embedder`](esp_agent_model::Embedder). Each label
//! gets a few example phrases, which the classifier embeds once when you add them. A query
//! comes back as the labels closest in meaning, best first, with their scores:
//!
//! ```rust,ignore
//! use esp_agent_classifier::SemanticClassifier;
//! use esp_agent_model::{Embedder, Model, model};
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
//! let ranked = classifier.classify("The bearing is making a strange noise", 2);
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
//! A label scores as its best example, so adding phrases never lowers it, and each label
//! appears once. Results come back by descending cosine similarity, and labels with equal
//! scores keep the order in which they were first added. A query with no known words scores
//! every label `0.0`.
//!
//! # Limits and memory
//!
//! [`ClassifierLimits`] bound a classifier: by default 16 labels and 64 examples in total.
//! An addition that would exceed a limit returns a [`ClassifierError`] and stores nothing.
//! Each example keeps its embedding, so it costs `dim * 4 + 4` bytes on the chips: 260 bytes
//! with potion-2M, and about 16.3 KiB for the 64 default examples. Results are bounded by
//! the number of labels. [`SemanticClassifier::add_prototype`] stores a vector you computed
//! elsewhere and refuses one of the wrong length or with a `NaN` or an infinity.
#![no_std]
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

extern crate alloc;

mod classifier;

#[doc(inline)]
pub use classifier::{ClassifiedResult, ClassifierError, ClassifierLimits, SemanticClassifier};
