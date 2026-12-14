//! Stores texts and searches them by meaning. Re-exports [`esp-agent-retrieval`](esp_agent_retrieval).
//!
//! This module needs the `search` feature, which is on by default. A [`Knowledge`] store holds
//! texts with a payload each, and any number of [`Agent`]s borrow it to return the stored texts
//! closest in meaning to a query.
//!
//! # Searching stored texts
//!
//! A [`Knowledge`] store pairs an [`Embedder`](crate::model::Embedder) with an [`Index`]. An
//! [`Agent`] takes the same [`Model`](crate::model::Model) and searches the store:
//!
//! ```rust,ignore
//! use esp_agent::model::{Embedder, Model, model};
//! use esp_agent::search::{Agent, Knowledge, SearchQuery};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//!
//! let mut knowledge = Knowledge::new(Embedder::new(USEM));
//! knowledge.insert("The thermostat lowers the heating to 17 degrees at night.", 1);
//! knowledge.insert("A watchdog reset in the log means the main task stopped responding.", 2);
//! let agent = Agent::new(USEM, &knowledge).expect("the store is embedded with USEM");
//! let best = agent.search(SearchQuery::new("What does a watchdog reset mean?", 1)).expect("a semantic search cannot fail");
//! ```
//!
//! [`Agent::new`] returns [`AgentError::ModelMismatch`] when the store was embedded with
//! another model, since vectors of two models cannot be compared.
//!
//! A plain search scores every stored entry by cosine similarity. Hits come back by descending
//! score, and entries with equal scores keep their insertion order. A `k` larger than the
//! number of entries returns every entry, and a `k` of zero returns none. A query with no
//! known words scores every entry `0.0`, so the hits are the first entries in insertion order.
//! An [`Index`] stores vectors you computed yourself in the same way.
//!
//! # Filtering by device context
//!
//! A [`SearchQuery`] can exclude entries before ranking and prefer others. A filter drops the
//! entries whose payload it rejects, and a missing match returns no hits. Within each group,
//! hits rank by descending cosine similarity and ties keep insertion order:
//!
//! ```rust,ignore
//! struct Manual {
//!     revision: u8,
//!     error: u16,
//! }
//!
//! let mut manuals = Knowledge::new(Embedder::new(USEM));
//! manuals.insert("Press Reset.", Manual { revision: 1, error: 7 });
//! manuals.insert("Hold Reset.", Manual { revision: 2, error: 7 });
//! manuals.insert("Check the cable.", Manual { revision: 2, error: 9 });
//! let agent = Agent::new(USEM, &manuals).unwrap();
//! let lookup = |revision| {
//!     agent.search(SearchQuery::new("Reset", 1).filter(|m: &Manual| m.revision == revision)).expect("a semantic search cannot fail")
//! };
//! assert_eq!(lookup(2)[0].text, "Hold Reset.");
//! assert!(lookup(3).is_empty());
//! ```
//!
//! # Reusing buffers
//!
//! A firmware loop can keep a [`Scratch`](crate::model::Scratch) and a hits vector alive
//! instead of allocating on every search:
//!
//! ```rust,ignore
//! extern crate alloc;
//!
//! use alloc::vec::Vec;
//! use esp_agent::model::Scratch;
//! use esp_agent::search::{Hit, SearchQuery};
//!
//! let mut scratch = Scratch::new();
//! let mut hits: Vec<Hit<'_, u32>> = Vec::with_capacity(3);
//! loop {
//!     agent.search(
//!         SearchQuery::new(&next_question(), 3)
//!             .scratch(&mut scratch)
//!             .context_hits(&mut hits),
//!     ).expect("a semantic search cannot fail");
//!     for hit in &hits {
//!         let text = agent.knowledge().text(hit.index).unwrap();
//!     }
//! }
//! ```
//!
//! For lexical and hybrid searches, also pass a [`LexicalScratch`]
//! as [`lexical_scratch`](SearchQuery::lexical_scratch).
//! Once the buffers are warm, [`Index::search_into`] and [`Agent::search`] reuse them and
//! allocate only if the scratch or the hits vector needs to grow. Reserve room for
//! `top_k.min(knowledge.len())` hits, even if fewer entries pass the filter. Use
//! [`Knowledge::text`] to borrow the original text at a hit's insertion position.
//!
//! # Combining exact terms with meaning
//!
//! Embeddings can rank `E43` above `E42` for a question about `E42`, because a
//! model knows little about codes. Build the store with a lexical index, which
//! keeps codes, numbers, and units whole, and search with the hybrid strategy. The
//! semantic and the lexical candidates are fused, filters apply to both, and every
//! hit reports the rank and score for each branch that kept it. Semantic search
//! stays the default.
//!
//! ```rust,ignore
//! use esp_agent::search::{FusionConfig, LexicalConfig, SearchStrategy};
//!
//! let mut manual = Knowledge::new(Embedder::new(USEM)).with_lexical_index(LexicalConfig::default());
//! manual.insert("Error E43 indicates excessive water temperature.", 43);
//! manual.insert("Error E42 indicates excessive motor temperature.", 42);
//! let agent = Agent::new(USEM, &manual).unwrap();
//! let hits = agent.search(
//!     SearchQuery::new("What should I do when I get error E42?", 2).with_strategy(
//!         SearchStrategy::Hybrid(FusionConfig::Weighted { semantic_weight: 0.7 }),
//!     ),
//! )?;
//! assert_eq!(*hits[0].payload, 42);
//! ```
//!
//! See [`LexicalIndex::heap_size`] to size the index.

#[doc(inline)]
pub use esp_agent_retrieval::{
    Agent, AgentError, Component, FusionConfig, Hit, Index, Knowledge, LexicalConfig, LexicalIndex,
    LexicalScratch, SearchError, SearchQuery, SearchStrategy, TextHit,
};
