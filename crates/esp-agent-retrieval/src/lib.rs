//! On-device semantic search for `esp-agent` on bare-metal ESP32 chips.
//!
//! The crate stores texts by meaning and searches them for the ones closest to a query. It
//! is the retrieval layer of [`esp-agent`](https://docs.rs/esp-agent), which re-exports it
//! with its default `search` feature, and builds on the embedder of
//! [`esp-agent-model`](https://docs.rs/esp-agent-model).
//!
//! # Searching stored texts
//!
//! A [`Knowledge`] store pairs an [`Embedder`](esp_agent_model::Embedder) with an
//! [`Index`]. It holds texts with a payload each, and any number of [`Agent`]s can borrow
//! it. An agent takes the same [`Model`](esp_agent_model::Model) and returns the stored
//! texts closest in meaning to a query:
//!
//! ```rust,ignore
//! use esp_agent_model::{Embedder, Model, model};
//! use esp_agent_retrieval::{Agent, Knowledge, SearchQuery};
//!
//! static POTION: Model = model!("model");
//!
//! let mut knowledge = Knowledge::new(Embedder::new(POTION));
//! knowledge.insert("The thermostat lowers the heating to 17 degrees at night.", 1);
//! knowledge.insert("A watchdog reset in the log means the main task stopped responding.", 2);
//! let agent = Agent::new(POTION, &knowledge).expect("the store is embedded with POTION");
//! let best = agent.search(SearchQuery::new("What does a watchdog reset mean?", 1)).expect("a semantic search cannot fail");
//! ```
//!
//! [`Agent::new`] returns [`AgentError::ModelMismatch`] when the store was embedded with
//! another model, since vectors of two models cannot be compared.
//!
//! A plain search scores every stored entry by cosine similarity. Hits come back by descending
//! score, and entries with equal scores keep their insertion order. An [`Index`] stores
//! vectors you computed yourself in the same way.
//!
//! # Reusing buffers
//!
//! [`Index::search_into`] and [`Agent::search`] with the [`scratch`](SearchQuery::scratch)
//! and [`context_hits`](SearchQuery::context_hits) of a [`SearchQuery`] fill a hits vector
//! you keep. Semantic and hybrid searches embed the query in a [`Scratch`](esp_agent_model::Scratch).
//! For lexical and hybrid searches, also pass a [`LexicalScratch`] as [`lexical_scratch`](SearchQuery::lexical_scratch).
//! Once the buffers are warm, a call allocates only if they need to grow.
//!
//! # Filtering by device context
//!
//! The filter excludes passages for other revisions before ranking. A missing
//! revision returns no hits. A hint puts preferred eligible passages first.
//! Within each group, hits rank by descending cosine similarity and ties keep
//! insertion order. Using the same `POTION` model as above, look up the reset
//! instructions for revision 2 and check what happens for revision 3.
//!
//! ```rust,ignore
//! struct Manual {
//!     revision: u8,
//!     error: u16,
//! }
//!
//! let mut manuals = Knowledge::new(Embedder::new(POTION));
//! manuals.insert("Press Reset.", Manual { revision: 1, error: 7 });
//! manuals.insert("Hold Reset.", Manual { revision: 2, error: 7 });
//! manuals.insert("Check the cable.", Manual { revision: 2, error: 9 });
//! let agent = Agent::new(POTION, &manuals).unwrap();
//! let lookup = |revision| {
//!     agent.search(SearchQuery::new("Reset", 1).filter(|m: &Manual| m.revision == revision)).expect("a semantic search cannot fail")
//! };
//! assert_eq!(lookup(2)[0].text, "Hold Reset.");
//! assert!(lookup(3).is_empty());
//! ```
//!
//! # Combining exact terms with meaning
//!
//! Embeddings can rank `E43` above `E42` for a question about `E42`, because the model
//! knows little about codes. A store built with
//! [`with_lexical_index`](Knowledge::with_lexical_index) also keeps a BM25 index whose
//! tokens keep codes, numbers, and units whole. Pick a [`SearchStrategy`] on the query:
//! `Lexical` ranks by shared terms, and `Hybrid` fuses the semantic and lexical candidates by
//! weighted score or reciprocal rank. Filters apply to both branches. A hit's `semantic` and
//! `lexical` fields report the rank and score for each branch that kept it. If a branch
//! dropped the hit, its field is `None`.
//!
//! ```rust,ignore
//! use esp_agent_retrieval::{FusionConfig, LexicalConfig, SearchStrategy};
//!
//! let mut manual = Knowledge::new(Embedder::new(POTION)).with_lexical_index(LexicalConfig::default());
//! manual.insert("E42 indicates excessive motor temperature", 42);
//! manual.insert("E43 indicates excessive water temperature", 43);
//! let agent = Agent::new(POTION, &manual).unwrap();
//! let hits = agent.search(
//!     SearchQuery::new("E42 motor overheat", 2)
//!         .with_strategy(SearchStrategy::Hybrid(FusionConfig::Weighted { semantic_weight: 0.7 })),
//! )?;
//! ```
//!
//! The index grows with the store; [`LexicalIndex::heap_size`] reports its cost.
#![no_std]
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

extern crate alloc;

mod agent;
mod hybrid;
mod index;
mod knowledge;
mod lexical;
mod query;
mod retriever;

#[doc(inline)]
pub use agent::{Agent, AgentError};
#[doc(inline)]
pub use index::{Component, Hit, Index};
#[doc(inline)]
pub use knowledge::Knowledge;
#[doc(inline)]
pub use lexical::{LexicalConfig, LexicalIndex, LexicalScratch};
#[doc(inline)]
pub use query::{FusionConfig, SearchError, SearchQuery, SearchStrategy};
#[doc(inline)]
pub use retriever::TextHit;
