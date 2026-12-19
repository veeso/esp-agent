//! On-device semantic search for `esp-agent` on bare-metal ESP32 chips.
//!
//! The crate stores texts by meaning and searches them for the ones closest to a query. It
//! is the retrieval layer of [`esp-agent`](https://docs.rs/esp-agent), which re-exports it
//! with its default `search` feature, and builds on the embedder of
//! [`esp-agent-model`](https://docs.rs/esp-agent-model).
//!
//! # Searching stored texts
//!
//! A [`Corpus`] pairs an [`Embedder`](esp_agent_model::Embedder) with an [`Index`]. It holds
//! arbitrary texts with a payload each, such as examples, logs, and manuals, and embeds both
//! its texts and its queries with the embedder it was built with, so the model is supplied
//! once. A [`Query`](esp_agent_ranking::Query) of the shared ranking crate borrows the text
//! of one request, and [`Corpus::search`] returns the stored texts closest in meaning:
//!
//! ```rust,ignore
//! use esp_agent_model::{Embedder, Model, model};
//! use esp_agent_ranking::Query;
//! use esp_agent_retrieval::Corpus;
//!
//! static POTION: Model = model!("model");
//!
//! let mut corpus = Corpus::new(Embedder::new(POTION));
//! corpus.insert("The thermostat lowers the heating to 17 degrees at night.", 1);
//! corpus.insert("A watchdog reset in the log means the main task stopped responding.", 2);
//! let best = corpus.search(Query::new("What does a watchdog reset mean?"), 1).expect("a semantic search cannot fail");
//! ```
//!
//! A plain search scores every stored entry by cosine similarity. Hits come back by descending
//! score, and entries with equal scores keep their insertion order. An [`Index`] stores
//! vectors you computed yourself in the same way.
//!
//! # Reusing buffers
//!
//! [`Index::search_into`] and [`Corpus::search_into`] fill a hits vector you keep.
//! [`Corpus::search_into`] embeds the query in a [`Scratch`](esp_agent_model::Scratch) and,
//! for lexical and hybrid rankings, works in a [`LexicalScratch`]. Once the buffers are warm
//! and the hits vector has room for `top_k` hits, a call does not allocate.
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
//! let mut manuals = Corpus::new(Embedder::new(POTION));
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
//! # Combining exact terms with meaning
//!
//! Embeddings can rank `E43` above `E42` for a question about `E42`, because the model
//! knows little about codes. A corpus built with
//! [`with_lexical_index`](Corpus::with_lexical_index) also keeps a BM25 index whose
//! tokens keep codes, numbers, and units whole. Pick a [`Ranking`](esp_agent_ranking::Ranking)
//! on the query: `lexical` ranks by shared terms, and `hybrid` or `reciprocal_rank` fuses the
//! semantic and lexical candidates. Filters apply to both branches. A hit's `semantic` and
//! `lexical` fields report the rank and score for each branch that kept it. If a branch
//! dropped the hit, its field is `None`.
//!
//! ```rust,ignore
//! use esp_agent_ranking::Ranking;
//! use esp_agent_retrieval::LexicalConfig;
//!
//! let mut manual = Corpus::new(Embedder::new(POTION)).with_lexical_index(LexicalConfig::default());
//! manual.insert("E42 indicates excessive motor temperature", 42);
//! manual.insert("E43 indicates excessive water temperature", 43);
//! let hits = manual.search(Query::new("E42 motor overheat").with_ranking(Ranking::hybrid(0.7)), 2)?;
//! ```
//!
//! The index grows with the corpus; [`LexicalIndex::heap_size`] reports its cost.
//!
//! # Loading a packed corpus
//!
//! A [`PackedCorpus`] is a read-only corpus over a corpus artifact that
//! `esp-agent-corpus-packer` wrote on the host: passages, vectors, and the optional lexical
//! index are already computed. [`PackedCorpus::from_bytes`] takes the `Embedder` that embeds
//! queries and the bytes, which may come from `include_bytes!` or a mapped flash partition at
//! any alignment and may be followed by erased flash. It validates the artifact once and
//! returns a [`PackedCorpusError`] for a damaged or truncated artifact or for an embedder
//! whose model or settings differ from the packing run. The corpus refers to the vectors
//! and the text inside the slice, and only two small tables, reported by
//! [`PackedCorpus::heap_size`], are allocated.
//!
//! ```rust,ignore
//! use esp_agent_retrieval::PackedCorpus;
//!
//! let corpus = PackedCorpus::from_bytes(Embedder::new(POTION), include_bytes!("manual.espcorpus"))?;
//! let passages = corpus.len();
//! let first = corpus.text(0);
//! ```
#![no_std]
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

extern crate alloc;

mod corpus;
mod packed;

#[doc(inline)]
pub use corpus::{Corpus, TextHit};
#[doc(inline)]
pub use esp_agent_ranking::{
    Component, FusionConfig, Hit, Index, LexicalConfig, LexicalIndex, LexicalScratch, SearchError,
    SearchStrategy,
};
#[doc(inline)]
pub use packed::{PackedCorpus, PackedCorpusError, PackedDocument, PackedPassage};
