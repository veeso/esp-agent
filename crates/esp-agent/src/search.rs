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
//!
//! # Packing knowledge on the host
//!
//! Firmware can use a `Chunker` to split documents before inserting their passages into a
//! [`Corpus`], which embeds and indexes them in RAM. With the `corpus-packer` feature, which
//! enables `search`, the `pack_corpus!` macro does that work while the firmware compiles
//! and writes a read-only artifact into the firmware image. It expands to
//! `PackedCorpus::from_bytes(embedder, bytes)`, so it evaluates to a
//! `Result<PackedCorpus<'static>, PackedCorpusError>`:
//!
//! ```rust,ignore
//! use esp_agent::search::{PackedCorpus, pack_corpus};
//! use esp_agent::{Embedder, Model, Query, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//! static EMBEDDER: Embedder = Embedder::new(USEM);
//!
//! let corpus: PackedCorpus = pack_corpus!(
//!     EMBEDDER,
//!     model = "model",
//!     encoding = "int8-row",
//!     sources = ["manuals/px-200.md", "manuals/vx-50.md"],
//!     chunker = recursive {
//!         min_tokens: 32,
//!         max_tokens: 128,
//!         overlap_tokens: 16,
//!         separators: ["\n\n", "\n", " "],
//!     },
//! )?;
//! let hits = corpus.search(Query::new("What does error E42 mean?"), 3)?;
//! ```
//!
//! The first argument is the embedder that the firmware uses at run time. `model` is the model
//! folder and `sources` is one path or a list of paths to UTF-8 documents. Relative paths
//! resolve against the folder of the `Cargo.toml` of the crate being compiled, as they do for
//! [`model!`](crate::model!). Pass the `encoding` that the firmware model uses. A document is
//! named by its path as written, and passages never cross documents. The optional `embedder`
//! argument sets `max_length` and `normalize`, `chunker` picks a `recursive` or a `semantic`
//! strategy with its token limits, and `lexical` is `true` by default, `false` to leave the
//! lexical index out, or `{ candidates: n }`. Without `chunker`, passages have a preferred
//! minimum of 32 tokens, a maximum of 128, and up to 16 overlap tokens. They split at paragraphs,
//! lines, and spaces. The build tracks every source
//! and the model files, so changing one packs the corpus again.
//!
//! A corpus is also searched through [`PackedCorpus::search`] with the filters, hints, and
//! rankings of [`Corpus`], and its hits are [`TextHit`]s that work with the evidence extractor.
//! Without the lexical index, a lexical or hybrid query fails with
//! [`SearchError::MissingLexicalIndex`]. Programs that pack on the host, such as a build tool,
//! use the `esp-agent-corpus-packer` crate and its `CorpusPackerConfig` directly.
//!
//! # Loading a packed corpus
//!
//! An artifact that was packed earlier, such as a `.espcorpus` file in the firmware image or in
//! a flash partition, loads with [`PackedCorpus::from_bytes`]. It takes the [`Embedder`](crate::model::Embedder) that
//! embeds the queries and the bytes, validates the artifact once, and returns a
//! [`PackedCorpusError`] if the artifact is damaged or was packed for another model or other
//! embedder settings, or if its metadata tables do not fit on the heap. The vectors, source
//! text, and lexical index stay in flash. [`PackedCorpus::heap_size`] reports the size of
//! the metadata tables:
//!
//! ```rust,ignore
//! use esp_agent::search::PackedCorpus;
//! use esp_agent::{Embedder, Model, Query, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//!
//! let embedder = Embedder::new(USEM);
//! let corpus = PackedCorpus::from_bytes(embedder, include_bytes!("manual.espcorpus"))?;
//! let hits = corpus.search(Query::new("What does error E42 mean?"), 3)?;
//! ```
//!
//! Each hit carries a [`PackedPassage`] that names its document and byte range, and
//! [`PackedCorpus::documents`] lists the [`PackedDocument`]s with their names and texts.
//! [`PackedCorpus::as_bytes`] returns the artifact exactly, without the erased flash after it.

/// Packs documents into a corpus artifact while the firmware compiles and expands to the
/// expression that loads it with [`PackedCorpus::from_bytes`].
///
/// The macro evaluates to a `Result<PackedCorpus<'static>, PackedCorpusError>`. See the
/// [module guide](crate::search#packing-knowledge-on-the-host) for its arguments.
#[cfg(feature = "corpus-packer")]
#[cfg_attr(docsrs, doc(cfg(feature = "corpus-packer")))]
#[doc(inline)]
pub use esp_agent_corpus_packer_macros::pack_corpus;
#[doc(inline)]
pub use esp_agent_retrieval::{
    Component, Corpus, FusionConfig, Hit, Index, LexicalConfig, LexicalIndex, LexicalScratch,
    PackedCorpus, PackedCorpusError, PackedDocument, PackedPassage, SearchError, SearchStrategy,
    TextHit,
};
