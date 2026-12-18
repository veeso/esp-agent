//! Stores texts and searches them by meaning. Re-exports [`esp-agent-retrieval`](esp_agent_retrieval).
//!
//! This module needs the `search` feature, which is on by default, and enables
//! [`ranking`](crate::ranking). A [`Corpus`] holds arbitrary texts with a payload each, such as
//! examples, logs, and manuals, and searches them with a [`Query`](crate::ranking::Query).
//!
//! # Searching stored texts
//!
//! A [`Corpus`] pairs an [`Embedder`](crate::model::Embedder) with an [`Index`]. It embeds its
//! texts and its queries with that one embedder, so the model is supplied once.
//! [`Corpus::new`] creates it, and [`Corpus::with_capacity`] reserves space for a known number
//! of texts:
//!
//! ```rust,ignore
//! use esp_agent::search::Corpus;
//! use esp_agent::{Embedder, Model, Query, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//! static EMBEDDER: Embedder = Embedder::new(USEM);
//!
//! let mut corpus = Corpus::new(EMBEDDER);
//! corpus.insert("The thermostat lowers the heating to 17 degrees at night.", 1);
//! corpus.insert("A watchdog reset in the log means the main task stopped responding.", 2);
//! let best = corpus.search(Query::new("What does a watchdog reset mean?"), 1).expect("a semantic search cannot fail");
//! ```
//!
//! A plain search scores every stored entry by cosine similarity. Hits come back by descending
//! score, and entries with equal scores keep their insertion order. A `top_k` larger than the
//! number of entries returns every entry, and a `top_k` of zero returns none. A query with no
//! known words scores every entry `0.0`, so the hits are the first entries in insertion order.
//! Hits borrow the corpus, never the query. An [`Index`] stores vectors you computed yourself in
//! the same way.
//!
//! # Filtering by device context
//!
//! A [`Query`](crate::ranking::Query) can exclude entries before ranking and prefer others. A
//! filter drops the entries whose payload it rejects, and a missing match returns no hits. A hint
//! puts preferred eligible entries first. Within each group, hits rank by descending cosine
//! similarity and ties keep insertion order:
//!
//! ```rust,ignore
//! struct Manual {
//!     revision: u8,
//!     error: u16,
//! }
//!
//! let mut manuals = Corpus::new(EMBEDDER);
//! manuals.insert("Press Reset.", Manual { revision: 1, error: 7 });
//! manuals.insert("Hold Reset.", Manual { revision: 2, error: 7 });
//! manuals.insert("Check the cable.", Manual { revision: 2, error: 9 });
//! let lookup = |revision| {
//!     manuals.search(Query::new("Reset").filter(|m: &Manual| m.revision == revision), 1).expect("a semantic search cannot fail")
//! };
//! assert_eq!(lookup(2)[0].text, "Hold Reset.");
//! assert!(lookup(3).is_empty());
//! ```
//!
//! # Reusing buffers
//!
//! A firmware loop can keep a [`Scratch`](crate::model::Scratch), a [`LexicalScratch`], and a
//! hits vector alive instead of allocating on every search:
//!
//! ```rust,ignore
//! extern crate alloc;
//!
//! use alloc::vec::Vec;
//! use esp_agent::model::Scratch;
//! use esp_agent::ranking::Query;
//! use esp_agent::search::{Hit, LexicalScratch};
//!
//! let mut scratch = Scratch::new();
//! let mut lexical = LexicalScratch::new();
//! let mut hits: Vec<Hit<'_, u32>> = Vec::with_capacity(3);
//! loop {
//!     corpus.search_into(Query::new(&next_question()), 3, &mut scratch, &mut lexical, &mut hits)
//!         .expect("a semantic search cannot fail");
//!     for hit in &hits {
//!         let text = corpus.text(hit.index).unwrap();
//!     }
//! }
//! ```
//!
//! Once the buffers are warm, [`Index::search_into`] and [`Corpus::search_into`] reuse them and
//! allocate only if a scratch or the hits vector needs to grow. Reserve room for
//! `top_k.min(corpus.len())` hits, even if fewer entries pass the filter. Use
//! [`Corpus::text`] to borrow the original text at a hit's insertion position.
//!
//! # Combining exact terms with meaning
//!
//! Embeddings can rank `E43` above `E42` for a question about `E42`, because a
//! model knows little about codes. Build the corpus with a lexical index, which
//! keeps codes, numbers, and units whole, and rank with
//! [`Ranking::hybrid`](crate::ranking::Ranking::hybrid). The semantic and the lexical candidates
//! are fused, filters apply to both, and every hit reports the rank and score for each branch
//! that kept it. Semantic ranking stays the default.
//!
//! ```rust,ignore
//! use esp_agent::search::{Corpus, LexicalConfig};
//! use esp_agent::{Query, Ranking};
//!
//! let mut corpus = Corpus::new(EMBEDDER).with_lexical_index(LexicalConfig::default());
//! corpus.insert("Error E42: motor overheating", 42_u16);
//! corpus.insert("Error E43: water overheating", 43_u16);
//!
//! let query = Query::new("Motor error E42")
//!     .with_ranking(Ranking::hybrid(0.7))
//!     .filter(|code: &u16| *code != 43)
//!     .hint(|code| *code == 42);
//! let hits = corpus.search(query, 3)?;
//! assert_eq!(*hits[0].payload, 42);
//! ```
//!
//! See [`LexicalIndex::heap_size`] to size the index.

#[doc(inline)]
pub use esp_agent_retrieval::{
    Component, Corpus, FusionConfig, Hit, Index, LexicalConfig, LexicalIndex, LexicalScratch,
    SearchError, SearchStrategy, TextHit,
};
