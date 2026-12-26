//! A modular, offline natural-language runtime for resource-constrained firmware.
//!
//! Use this `no_std` crate to build on-device text interfaces for embedded and edge
//! systems, such as device controls and maintenance consoles. Firmware supplies the
//! text, validates and authorizes requests, and controls drivers and hardware effects.
//! It also provides chip setup, linker configuration, and a global allocator.
//!
//! The project aims to combine static embeddings and deterministic rules so firmware
//! can retrieve relevant instructions, resolve incomplete requests, and present
//! structured responses within its resource budget.
//!
//! Today you can turn text into vectors, search stored texts by meaning, extract verbatim
//! evidence from the hits, classify text and
//! route requests to labels, match, clarify, or reject them by policy, and recognize
//! declared commands with context for follow-ups. The [semantic search console],
//! [technical fault console], [request matcher], and [home assistant] show these
//! capabilities in example firmware.
//!
//! The model layer builds on [`static-models-bm`](https://github.com/qdrant-labs/static-models-bm)
//! by [AstraBert](https://github.com/AstraBert) at [qdrant-labs](https://github.com/qdrant-labs).
//!
//! [semantic search console]: https://esp-agent.veeso.dev/search.html#example-with-the-semantic-search-console
//! [technical fault console]: https://esp-agent.veeso.dev/classification.html#classify-a-technical-fault
//! [request matcher]: https://esp-agent.veeso.dev/classification.html#match-clarify-or-reject-a-request
//! [home assistant]: https://esp-agent.veeso.dev/turns.html#example-with-the-home-assistant
//!
//! # Crates
//!
//! `esp-agent` exposes each layer crate as a module named after its capability, so firmware
//! needs only this dependency. The crate root holds these capability modules, [`Embedder`],
//! [`EmbedderConfig`], [`Model`], [`model!`], and, with the `ranking` feature, `Query` and
//! `Ranking`. Specialized types stay in their modules:
//!
//! * [`model`](mod@model) re-exports [`esp-agent-model`](esp_agent_model), which opens a model and embeds
//!   text: [`Model`], [`Encoding`](model::Encoding), [`Embedder`],
//!   [`WordPieceTokenizer`](model::WordPieceTokenizer), [`Scratch`](model::Scratch), and
//!   [`model!`].
//! * `search` re-exports [`esp-agent-retrieval`](esp_agent_retrieval), which searches stored
//!   texts: [`Corpus`](search::Corpus), [`PackedCorpus`](search::PackedCorpus), and
//!   [`Index`](search::Index). It exists with the `search` feature, which is on by default. The
//!   `corpus-packer` feature adds the `pack_corpus!` macro, which packs documents while the
//!   firmware compiles.
//! * `chunker` re-exports `esp-agent-chunker`, which splits documents into token-bounded passages
//!   that trace back to their source: `Chunker`, `ChunkConfig`, `Passage`, `Section`, and
//!   `ChunkError`. It exists only with the `chunker` feature.
//! * `classifier` re-exports `esp-agent-classifier`, which ranks firmware-defined labels by
//!   meaning and decides on the ranking with `SemanticClassifier`, `MatchPolicy`,
//!   `ClassifierLimits`, and `ClassifierError`. It exists only with the `classifier` feature.
//! * `evidence` re-exports `esp-agent-evidence`, which extracts short, verbatim, attributed evidence
//!   from the hits of a search: `EvidenceExtractor`, `EvidenceLimits`, `Evidence`, and
//!   `EvidenceSpan`. It exists only with the `evidence` feature, which enables `search`.
//! * `entity_resolution` re-exports `esp-agent-entity-resolution`, which holds the catalogs of
//!   the entities a firmware knows and resolves informal references to their identifiers:
//!   `Entity`, `EntityCatalog`, `EntityResolver`, `Resolution`, and `ResolveScope`. It exists
//!   only with the `entity-resolution` feature, which `turns` enables.
//! * `turns` re-exports [`esp-agent-turns`](esp_agent_turns), which holds conversations:
//!   [`Conversation`](turns::Conversation), the vocabularies, and the turn macros. It exists
//!   only with the `turns` feature.
//!
//! Retrieval, entity resolution, evidence, turns, the chunker, and the classifier all build on the model crate. Firmware can use any
//! of them independently or combine them, with a different type for search payloads and
//! command actions. To use a subset of the facade, pick one of the feature sets below,
//! or depend directly on the layer crates you need.
//!
//! # Feature flags
//!
//! | name                | description                                                                                                                       | default |
//! | ------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ------- |
//! | `search`            | Enable the `search` module: corpora of texts, and the search of them.                                                             | ✔       |
//! | `turns`             | Enable the `turns` module: conversations and vocabularies. It enables `entity-resolution`.                                        |         |
//! | `entity-resolution` | Enable the `entity_resolution` module: entity catalogs and the resolution of references to their identifiers. `turns` enables it. |         |
//! | `ranking`           | Enable the `ranking` module. `search`, `classifier`, `entity-resolution`, and `turns` enable it.                                   |         |
//! | `chunker`           | Enable the `chunker` module: splitting documents into traceable passages.                                                         |         |
//! | `classifier`        | Enable the `classifier` module: classification and routing by meaning.                                                            |         |
//! | `corpus-packer`     | Enable `search::pack_corpus!`, which packs documents into a read-only corpus while the firmware compiles. It enables `search`.    |         |
//! | `evidence`          | Enable the `evidence` module: verbatim evidence from search hits. It enables `search`.                                            |         |
//! | `f16`               | Pool model tables of `f16` weights.                                                                                               |         |
//! | `int8`              | Pool model tables of 8-bit codes.                                                                                                 |         |
//!
//! The model layer is always available. The examples below use `usem-500k-en`
//! with the `int8` feature. For classifier-only firmware, add this entry under
//! `[dependencies]`.
//!
//! ```toml
//! esp-agent = { version = "0.10", default-features = false, features = ["classifier", "int8"] }
//! ```
//!
//! | Configuration          | Default features | Additional features                                  | Exposes                                                                             |
//! | ---------------------- | ---------------- | ---------------------------------------------------- | ----------------------------------------------------------------------------------- |
//! | search only            | enabled          | `int8`                                               | model, ranking, and search                                                          |
//! | model only             | disabled         | `int8`                                               | model                                                                               |
//! | ranking only           | disabled         | `int8`, `ranking`                                    | model and ranking                                                                   |
//! | turns only             | disabled         | `int8`, `turns`                                      | model, ranking, entity resolution, and turns                                        |
//! | entity resolution only | disabled         | `entity-resolution`, `int8`                          | model, ranking, and entity resolution                                               |
//! | chunker only           | disabled         | `chunker`, `int8`                                    | model and chunker                                                                   |
//! | evidence only          | disabled         | `evidence`, `int8`                                   | model, ranking, search, and evidence                                                |
//! | classifier only        | disabled         | `classifier`, `int8`                                 | model, ranking, and classifier                                                      |
//! | combined               | enabled          | `chunker`, `classifier`, `evidence`, `int8`, `turns` | model, ranking, search, entity resolution, turns, classifier, chunker, and evidence |
//!
//! A layer whose feature is off is not compiled. `f16` and `int8` add no layer, only the
//! pooling of their [encodings](model::Encoding), and combine with any configuration.
//!
//! # Creating components
//!
//! Firmware creates one [`Embedder`], which pairs a [`Model`] with its settings, and passes it
//! to the constructor of each component it needs. [`Embedder::new`] is a `const fn`, so the
//! embedder can sit in a `static` next to the model. The embedder is `Copy`: each component
//! keeps its own copy of the settings and shares only the static model data. The examples below
//! use this `EMBEDDER`. Each constructor exists with the feature of its capability:
//!
//! ```rust,ignore
//! use esp_agent::search::Corpus;
//! use esp_agent::{Embedder, Model, Query, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//! static EMBEDDER: Embedder = Embedder::new(USEM);
//!
//! let mut manual = Corpus::new(EMBEDDER);
//! manual.insert("The motor stops above 90 degrees.", 42_u16);
//! let hits = manual.search(Query::new("Why did the motor stop?"), 3)?;
//! ```
//!
//! | Component            | Feature             | Constructor                                                                  |
//! | -------------------- | ------------------- | ---------------------------------------------------------------------------- |
//! | `Corpus`             | `search`            | `Corpus::new(e)`, `Corpus::with_capacity(e, n)`                              |
//! | `PackedCorpus`       | `search`            | `PackedCorpus::from_bytes(e, bytes)`                                         |
//! | `SemanticClassifier` | `classifier`        | `SemanticClassifier::new(&e)`, `SemanticClassifier::with_limits(&e, limits)` |
//! | `EntityResolver`     | `entity-resolution` | `EntityResolver::new(&e, catalog, policy)`, `EntityResolver::with_limits`    |
//! | `Conversation`       | `turns`             | `Conversation::new(e)`, `Conversation::builder(e)`                           |
//! | `Chunker`            | `chunker`           | `Chunker::new(&e, config)`                                                   |
//! | `EvidenceExtractor`  | `evidence`          | `EvidenceExtractor::new(&e)`, `EvidenceExtractor::with_settings`             |
//!
//! In the table, `e` is an [`Embedder`], and `&e` is a borrow of it that the constructor copies.
//! The `ranking` module has no constructor, because it holds only types that the components and
//! the queries use. The library does not route requests or keep memory for you. The application
//! owns its components: it keeps them in a struct of its own, such as a `Corpus` and a
//! `Conversation` side by side, and decides when to run them and when to replace them. The
//! [Building an agent](https://esp-agent.veeso.dev/building-an-agent.html) guide shows how.
//!
//! # Embedding a model
//!
//! The library ships no model. The firmware embeds its own with [`model!`], which takes
//! a folder that holds `tokenizer.json` (a WordPiece tokenizer with the `##` continuation
//! prefix) and `model.safetensors` (one `f32` matrix with a row for every token). A
//! relative path is resolved against the crate that calls the macro, which is the firmware.
//! The macro validates the folder while the firmware compiles, and its result can
//! initialize a `static`. Call it once per model: the same firmware can embed several.
//!
//! The table stays in flash, where it is read in place. The default encoding keeps its
//! `f32` weights. With the `int8` feature, `model!("model", encoding = "int8-row")` stores
//! one-byte weights with a scale per row. The `f16` feature enables the `"f16"` encoding.
//! The vocabulary is compiled into a sorted binary blob that is also read in place.
//! [`model!`] embeds the model in the app image, so the application partition must be
//! large enough for both the firmware and its model. The compiled model data takes about
//! 0.64 MiB for usem-500k-en and 7.64 MiB for potion-2M in F32.
//! [`Model::from_bytes`](model::Model::from_bytes) loads a packed image from elsewhere, such as a flash partition of its own, as the
//! [guide](https://esp-agent.veeso.dev/partitions.html) explains. A [`Scratch`](model::Scratch) retains
//! heap capacity for use across embedding and search calls.
//!
//! # Embedding text
//!
//! An [`Embedder`] pairs a [`Model`] with an [`EmbedderConfig`]. [`Embedder::new`] uses the
//! default settings, and [`Embedder::with_config`] takes your own. `Embedder::config_mut`
//! changes the settings of an embedder at run time:
//!
//! ```rust,ignore
//! use esp_agent::{Embedder, EmbedderConfig, Model, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//!
//! let mut config = EmbedderConfig::default();
//! config.max_length = 128;
//! let embedder = Embedder::with_config(USEM, config);
//! let vector = embedder.embed("Replace the pump bearing when vibration rises above 7 millimeters per second.");
//! ```
//!
//! The embedder also gives scratch buffers, tokenization, and pooling, and
//! `Embedder::similarity` compares two texts.
//!
//! # Searching stored texts
//!
//! This section needs the `search` feature, which is on by default.
//!
//! A [`Corpus`](search::Corpus) pairs an [`Embedder`] with an [`Index`](search::Index). It holds
//! arbitrary texts with a payload each and embeds both its texts and its queries with that
//! embedder, so the model is supplied once. `Corpus::new(embedder)` creates it, and
//! `Corpus::with_capacity(embedder, n)` reserves space for `n` texts. A [`Query`] borrows the
//! text of one request, and the corpus returns the stored texts closest in meaning to it:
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
//! A plain search scores every stored entry by cosine similarity, so scores stay correct when
//! the embedder's `normalize` setting is off. Hits come back by descending score, and
//! entries with equal scores keep their insertion order. A `top_k` larger than the number of
//! entries returns every entry, and a `top_k` of zero returns none. A query with no known
//! words scores every entry `0.0`, so the hits are the first entries in insertion order.
//! Hits borrow the corpus, never the query. An [`Index`](search::Index) stores vectors you
//! computed yourself in the same way.
//!
//! # Filtering by device context
//!
//! The filter excludes passages for other revisions before ranking. A missing
//! revision returns no hits. A hint puts preferred eligible passages first.
//! Within each group, hits rank by descending cosine similarity and ties keep
//! insertion order. Using the same embedder as above, look up the reset
//! instructions for revision 2 and check what happens for revision 3.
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
//! # Combining exact terms with meaning
//!
//! Embeddings can rank `E43` above `E42` for a question about `E42`, because a
//! model knows little about codes. Build the corpus with a lexical index, which
//! keeps codes, numbers, and units whole, and rank with [`Ranking::hybrid`](ranking::Ranking::hybrid). The
//! semantic and the lexical candidates are fused, filters apply to both, and every
//! hit reports the rank and score for each branch that kept it. Semantic ranking
//! stays the default.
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
//! See [`search::LexicalIndex::heap_size`] to size the index.
//!
//! # Packing knowledge on the host
//!
//! This section needs the `corpus-packer` feature, which enables `search`.
//!
//! Firmware can use a `Chunker` to split documents before inserting their passages into a
//! `Corpus`, which embeds and indexes them in RAM. The `search::pack_corpus!` macro does
//! that work while the firmware compiles and writes a read-only artifact into the firmware
//! image. It expands to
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
//! Relative paths resolve against the folder of the `Cargo.toml` of the crate being compiled,
//! and a document is named by its path as written. Pass the `encoding` that the firmware model
//! uses. The optional `embedder`, `chunker`, and `lexical` arguments set the embedder
//! settings, the chunking strategy, and the lexical index. The build tracks every source and
//! the model files, so changing one packs the corpus again.
//!
//! # Loading a packed corpus
//!
//! This section needs the `search` feature.
//!
//! `PackedCorpus::from_bytes(embedder, bytes)` loads an artifact that was packed earlier, such
//! as a `.espcorpus` file in the firmware image or in a flash partition. It validates the
//! artifact once and returns a `PackedCorpusError` if it is damaged or was packed for another
//! model or other embedder settings, or if its metadata tables do not fit on the heap.
//! The vectors, source text, and lexical index stay in flash:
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
//! A packed corpus is searched with the filters, hints, and rankings of a `Corpus`, and its
//! hits are `TextHit`s with a `PackedPassage` payload that names the document and the byte
//! range.
//!
//! # Splitting documents into passages
//!
//! This section needs the `chunker` feature. It does not need `search`.
//!
//! A `Chunker` cuts a document into passages that fit a token budget. Each passage is an exact
//! slice of the source, with its document ID, its position, its byte range, and an optional
//! section tag. Tokens are counted on the original slice with the tokenizer of the embedder
//! of the embedder, unknown words included. `Chunker::new(&embedder, config)` creates it and
//! validates the configuration:
//!
//! ```rust,ignore
//! use esp_agent::chunker::{ChunkConfig, Chunker};
//!
//! let config = ChunkConfig::Recursive {
//!     min_tokens: 16,
//!     max_tokens: 96,
//!     overlap_tokens: 8,
//!     separators: &["\n\n", "\n", " "],
//! };
//! let chunker = Chunker::new(&EMBEDDER, config)?;
//! let text = "Device log\nTemperature sensor connected.\n";
//! for passage in chunker.split(1, text)? {
//!     assert_eq!(passage.text, &text[passage.metadata.range]);
//! }
//! ```
//!
//! `ChunkConfig::Recursive` cuts at the separators you list, in priority order, and never
//! embeds text. `ChunkConfig::Semantic` splits oversized sentences and lines before embedding
//! each resulting unit once. It cuts when the next unit would exceed the budget or the topic
//! changes after the passage reaches the preferred minimum. `max_tokens` is a hard limit
//! that includes the overlap, `min_tokens` is a preference, and the overlap repeats a
//! contiguous suffix of the previous passage and shrinks when
//! the passage would not fit with it. `Chunker::split_sections` takes sections you have
//! already identified, which must partition the text, and never crosses one.
//!
//! # Extracting evidence
//!
//! This section needs the `evidence` feature, which enables `search`.
//!
//! An `EvidenceExtractor` turns the hits of a search into short, verbatim evidence: the sentences
//! that answer a question, with the prerequisites and negations they depend on, and the byte range
//! that locates each one in its hit. It is extractive retrieval, so a span is always one
//! contiguous slice of one hit, never joined to another and never cut to fit a limit.
//! `EvidenceExtractor::new(&embedder)` creates it. Search with the filters, hints, and ranking you need, then pass the
//! hits and the question to `extract`:
//!
//! ```rust,ignore
//! use esp_agent::Query;
//! use esp_agent::evidence::{EvidenceExtractor, EvidenceLimits};
//! use esp_agent::search::Corpus;
//!
//! let mut corpus = Corpus::new(EMBEDDER);
//! corpus.insert("The motor automatically shuts down when its temperature exceeds 85°C.", ());
//! let question = "When does the motor shut down?";
//! let candidates = corpus.search(Query::new(question), 1)?;
//! let evidence = EvidenceExtractor::new(&EMBEDDER)
//!     .extract(question, &candidates, EvidenceLimits::new(2, 256))?;
//! ```
//!
//! Each `EvidenceSpan` holds its text, its byte range, its hit, the corpus index and payload of
//! the hit, and its score. `EvidenceLimits` bound the spans and the bytes of the output, and
//! `ExtractorLimits` bound the candidates, the sentences, and the context that one call reads.
//! Call `EvidenceExtractor::with_settings(&embedder, policy, limits)` for your own
//! `EvidencePolicy`: the similarity threshold, the weight of the identifiers of the question, and
//! the `ContextCues` of the language.
//!
//! Context cues expand spans to keep prerequisites, negations, and references. A span can
//! fall back to the whole passage, but the extractor rejects detected dangling references.
//! Keep governing conditions in the same hit as the instruction; the extractor cannot see
//! missing context across hit boundaries. Abstention and truncation can occur together:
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
//! `Evidence::is_truncated` is `true` when a limit left candidates, sentences, or spans out, and
//! `Evidence::omitted` counts them. With the `chunker` feature, store the `Metadata` of each
//! passage as its payload, and `EvidenceSpan::source_range` maps a span to its source document.
//!
//! # Classifying and routing text
//!
//! This section needs the `classifier` feature.
//!
//! A `SemanticClassifier` ranks labels you define by how close their example phrases are
//! in meaning to a query. It needs no document store and no conversation. The same
//! classifier sorts a message into a category or routes a request to diagnostics, a manual
//! lookup, or device control. `SemanticClassifier::new(&embedder)` creates it, and
//! `SemanticClassifier::with_limits(&embedder, limits)` sets your own limits. The classifier
//! keeps its own copy of the embedder:
//!
//! ```rust,ignore
//! use esp_agent::Query;
//! use esp_agent::classifier::SemanticClassifier;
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
//! `RankedLabel`s by descending cosine similarity, and labels with equal scores keep the
//! order in which they were first added. A `top_k` of zero, or a classifier with no labels,
//! returns no results.
//! `SemanticClassifier::similarity` compares two texts, and
//! `SemanticClassifier::add_prototype` stores a vector you computed elsewhere and refuses
//! one that another model embedded.
//!
//! The [`Query`] of a classification carries the same [`Ranking`],
//! filter, and hint as a corpus search. A filter excludes labels, and a hint ranks the labels
//! it prefers first. `SemanticClassifier::with_lexical_index` keeps BM25 postings of the
//! example texts, so a lexical or hybrid ranking can tell `E42` from `E43`:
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
//! example, so a classifier with postings refuses `add_prototype`. A ranking that cannot run
//! is a `SearchError`, never an empty result.
//!
//! `ClassifierLimits` bound the classifier: 16 labels and 64 examples by default. An
//! addition that would exceed a limit returns a `ClassifierError` and stores nothing. Each
//! cached example keeps its vector, label position, and example ordinal. On a 32-bit chip,
//! that is `dim * 4 + 8` bytes of payload, or 264 bytes with a 64-dimension model and 16,896
//! bytes for the 64 default examples. Classification is prototype-based and does not
//! guarantee zero-shot generalization, and a score is a similarity, not a safety decision.
//!
//! When firmware needs a decision instead of a ranking, `SemanticClassifier::decide`
//! applies a `MatchPolicy` to the same ranking:
//!
//! ```rust,ignore
//! use esp_agent::Query;
//! use esp_agent::classifier::{MatchDecision, MatchPolicy};
//!
//! match classifier.decide(Query::new("turn on the pump"), &MatchPolicy::default())? {
//!     MatchDecision::Matched(route, evidence) => { /* act on route.label */ }
//!     MatchDecision::Ambiguous(routes, evidence) => { /* ask which one was meant */ }
//!     MatchDecision::Unknown(reason, evidence) => { /* say it is not supported */ }
//! }
//! ```
//!
//! A query is unknown when it is empty, when the model knows none or too few of its words,
//! when the classifier has no labels, or when no label scores at least the minimum
//! similarity. A query that embeds to the zero vector is also unknown, even when the minimum
//! similarity is zero. With several viable labels, a lead under the minimum margin, or equal
//! scores, is ambiguous. Otherwise the best label is matched. The default policy (0.20 similarity,
//! 0.15 margin, and 0.5 known-token ratio) is a starting point measured with Potion 2M. A
//! decision is a label, not a command or a safety decision. A policy calibrates cosine
//! similarities, so `decide` accepts only the semantic ranking. A filter excludes labels
//! before the decision, and a hint never decides.
//!
#![cfg_attr(
    feature = "classifier",
    doc = "See [`SemanticClassifier`](classifier::SemanticClassifier), [`MatchPolicy`](classifier::MatchPolicy), [`MatchDecision`](classifier::MatchDecision), [`ClassifierLimits`](classifier::ClassifierLimits), and [`ClassifierError`](classifier::ClassifierError) for the classifier API."
)]
//!
//! # Holding a conversation
//!
//! This section and the next one need the `turns` feature.
//!
//! A [`Conversation`](turns::Conversation) dispatches recognized commands to a firmware-provided
//! [`TurnHandler`](turns::TurnHandler). It keeps its own copy of the embedder for ranking paraphrases of
//! the commands. `Conversation::new(embedder)` creates one without memory, and
//! [`Conversation::builder(embedder)`](turns::Conversation::builder) with
//! [`context`](turns::ConversationBuilder::context) gives it a bounded memory. The handler parses commands and resolves targets in its catalog.
//! The firmware must validate and authorize the action before carrying it out. The
//! conversation can ask which target the user means, resolve the answer, and let a later
//! command refer to a single remembered target. The second argument of
//! [`turn`](turns::Conversation::turn) sets the minimum similarity for accepting a command.
//! An exact command scores `1.0`.
//!
//! ```rust,ignore
//! use esp_agent::Query;
//! use esp_agent::turns::{Conversation, TurnOutcome};
//!
//! let mut conversation = Conversation::builder(EMBEDDER).context(2).build();
//! match conversation.turn(Query::new("Turn on the lamp"), 0.20, &mut home)? {
//!     TurnOutcome::Clarify(choices) => ask_which(&choices),
//!     TurnOutcome::Executed(done) => report(done),
//!     _ => {}
//! }
//! ```
//!
//! Each clone of a conversation has its own memory.
//!
//! # Declaring devices and commands
//!
//! A handler can be written by hand, or declared. [`targets!`](turns::targets!) builds a `TargetCatalog`
//! of devices, the phrases that name them, and the aliases that pick one out of a
//! question. `#[derive(TurnCommands)]` turns `#[command("..")]` patterns on an action enum
//! into [`TurnCommands::parse_command`](turns::TurnCommands::parse_command). [`TurnCommands::handler`](turns::TurnCommands::handler) joins the two with a
//! callback that runs the action on the firmware's devices:
//!
//! ```rust,ignore
//! use esp_agent::entity_resolution::TargetCatalog;
//! use esp_agent::turns::{TurnCommands, targets};
//!
//! static LAMPS: TargetCatalog<u32> = targets! {
//!     device Desk = 1, "desk lamp" { aliases ["desk", "desk one"]; }
//!     device Floor = 2, "floor lamp" { aliases ["floor", "floor one"]; }
//!     choose "lamp" from [Desk, Floor];
//!     group ["living room"] = [Desk, Floor];
//! };
//!
//! #[derive(TurnCommands)]
//! #[commands(previous = "it")]
//! enum Action {
//!     #[command("turn on {target}", "turn {target} on")]
//!     TurnOn,
//!     #[command("turn off {target}", "turn {target} off")]
//!     TurnOff,
//!     #[command("dim {target} to {level}%")]
//!     SetBrightness { level: Percent },
//! }
//!
//! let mut handler = Action::handler(&LAMPS, |action, ids| home.dispatch(action, ids));
//! let outcome = conversation.turn(Query::new("Dim it to 12%"), 0.20, &mut handler)?;
//! ```
//!
//! Devices that firmware learns after startup, from a scan or a coordinator, go into a
//! `EntityCatalog` instead. Build each `Entity` with [`target!`](turns::target!), insert it, and pass
//! the catalog to [`TurnCommands::handler`](turns::TurnCommands::handler) exactly like a `targets!` catalog. The handler
//! accepts any `TargetLookup`.
//!
//! A device with a language setting can switch its commands at run time. [`vocabulary!`](turns::vocabulary!)
//! declares the phrases of one language, including `previous` phrases such as the Italian
//! "spegnila" that refer to the last target without naming it. Build the handler with
//! [`CommandHandler::new`](turns::CommandHandler::new) and select the language between turns with
//! [`CommandHandler::set_vocabulary`](turns::CommandHandler::set_vocabulary). With turn memory enabled, the conversation remembers
//! the desk lamp from the first successful turn and keeps it across the switch:
//!
//! ```rust,ignore
//! use esp_agent::turns::{CommandHandler, TurnOutcome, Vocabulary, vocabulary};
//!
//! static ITALIAN: Vocabulary<Action> = vocabulary! {
//!     Action::TurnOn => explicit ["accendi {target}"], previous ["accendila", "accendilo"];
//!     Action::TurnOff => explicit ["spegni {target}"], previous ["spegnila", "spegnilo"];
//! };
//!
//! let mut handler = CommandHandler::new(&LAMPS, Vocabulary::<Action>::derived(), |action, ids| {
//!     home.dispatch(action, ids)
//! });
//! assert!(matches!(conversation.turn(Query::new("Turn on desk lamp"), 0.20, &mut handler)?, TurnOutcome::Executed(_)));
//!
//! handler.set_vocabulary(ITALIAN);
//! // Dispatches TurnOff on the same desk lamp.
//! assert!(matches!(conversation.turn(Query::new("Spegnila"), 0.20, &mut handler)?, TurnOutcome::Executed(_)));
//! ```
//!
//! The phrases of a language can also arrive at run time, for example from a coordinator.
//! A [`RuntimeVocabulary`](turns::RuntimeVocabulary) is built from strings, checks each one with the rules of
//! [`vocabulary!`](turns::vocabulary!) within [`VocabularyLimits`](turns::VocabularyLimits), and returns a [`VocabularyError`](turns::VocabularyError) instead of
//! aborting. `#[derive(TurnCommands)]` implements [`NamedActions`](turns::NamedActions), so phrases name the
//! variants directly:
//!
//! ```rust,ignore
//! use esp_agent::turns::RuntimeVocabulary;
//!
//! let mut german = RuntimeVocabulary::<Action>::new();
//! german.insert_explicit("TurnOff", "schalte {target} aus")?;
//! german.insert_previous("TurnOff", "ausschalten")?;
//! handler.set_vocabulary(german);
//! ```
//!
//! A turn ranks the command phrases with the [`Query`] it receives. The default
//! ranks by meaning. `CommandHandler::with_lexical_index` keeps BM25 postings of the
//! phrases, so a turn can also rank by exact words, and the filter and the hint of the
//! query see each phrase as a [`CommandCandidate`](turns::CommandCandidate) with its cleaned `intent` and its
//! literal `phrase`. A filter removes phrases before they compete, and a hint only orders
//! equal evidence. Hybrid ranking alone does not tell "on" from "off", so the firmware states
//! that rule itself:
//!
//! ```rust,ignore
//! let mut handler = CommandHandler::new(&LIGHTS, Vocabulary::<Lamp>::derived(), dispatch)
//!     .with_lexical_index(LexicalConfig::default())?;
//! let query = Query::new("switch the lights off")
//!     .with_ranking(Ranking::hybrid(0.7))
//!     .filter(|candidate: &CommandCandidate<'_>| {
//!         match (candidate.intent_contains("on"), candidate.intent_contains("off")) {
//!             (true, true) => false,
//!             (true, false) => candidate.phrase_contains("on"),
//!             (false, true) => candidate.phrase_contains("off"),
//!             (false, false) => true,
//!         }
//!     });
//! let outcome = conversation.turn(query, 0.4, &mut handler)?;
//! handler.try_set_vocabulary(other_vocabulary)?;
//! ```
//!
//! `try_set_vocabulary` builds the postings of the new vocabulary first and swaps both together,
//! so a failed reservation keeps the previous pair. A ranking that cannot run, such as a
//! lexical ranking on a handler without postings, returns a `SearchError` before the turn
//! changes anything.
//!
//! The macros and the handler are independent. A handwritten [`TurnHandler`](turns::TurnHandler) can call
//! [`Vocabulary::parse_turn`](turns::Vocabulary::parse_turn) or [`TurnCommands::parse_command`](turns::TurnCommands::parse_command) from its `parse`, try input of its
//! own after it, and use a catalog for the two lookups. Generated exact matchers borrow the input.
//! Field conversions and handwritten parsers can allocate. Ranking allocates temporary buffers.
//! Both macros check their declarations while the firmware compiles.
//!
//! # Completing a command
//!
//! `#[commands(drafts)]` on an action enum also reads unfinished commands, such as "dim the
//! lamp". `Action::parse_draft` returns a typed [`CommandDraft`](turns::CommandDraft) without
//! running anything, and [`ConversationBuilder::drafts`](turns::ConversationBuilder::drafts)
//! builds a [`DraftConversation`](turns::DraftConversation), which asks for the target and then
//! for one value at a time. It returns a [`DraftTurnOutcome`](turns::DraftTurnOutcome), keeps
//! typed values and target IDs for one session, and reports a
//! [`DraftError`](turns::DraftError) for a line over its [`DraftLimits`](turns::DraftLimits).
//! Firmware calls [`DraftConversation::cancel`](turns::DraftConversation::cancel) when a
//! question expires:
//!
//! ```rust,ignore
//! use esp_agent::turns::{DraftLimits, DraftTurnOutcome};
//!
//! let mut conversation = Conversation::builder(EMBEDDER)
//!     .context(8)
//!     .drafts(DraftLimits::default())
//!     .build();
//! match conversation.turn(Query::new("dim the desk lamp"), 0.75, &mut handler)? {
//!     DraftTurnOutcome::NeedField(ActionField::SetBrightnessLevel) => ask_level(),
//!     _ => {}
//! }
//! ```
//!
//! The firmware example in the repository asks "To what brightness?" this way.
//!
//! # Resolving entities
//!
//! An `Entity` is something the firmware knows by an identifier of its
//! own type `T`, such as an enum: a lamp, a subsystem, a manual section, or an error code. It has
//! a name, aliases, an optional description, and an optional scope `S`, such as a room. An
//! `EntityCatalog` holds them, with groups that select several
//! entities at once and choices that ask which one the user means.
//! With the `entity-resolution` feature, `EntityResolver::new(&embedder, catalog, policy)` creates
//! an `EntityResolver` that owns the catalog and turns an informal reference into identifiers the firmware already
//! trusts:
//!
//! ```rust,ignore
//! use esp_agent::entity_resolution::{
//!     Entity, EntityCatalog, EntityResolver, ResolvePolicy, Resolution, ResolveScope,
//! };
//! use esp_agent::ranking::Query;
//!
//! #[derive(Debug, Clone, Copy, PartialEq, Eq)]
//! enum Lamp { Couch, Ceiling, Kitchen }
//!
//! #[derive(Debug, Clone, Copy, PartialEq, Eq)]
//! enum Room { Living, Kitchen }
//!
//! let mut catalog = EntityCatalog::new();
//! catalog.insert(
//!     Entity::new(Lamp::Couch, "floor lamp")
//!         .with_alias("standing lamp")
//!         .with_description("A floor lamp next to the couch")
//!         .with_scope(Room::Living),
//! )?;
//! catalog.insert(
//!     Entity::new(Lamp::Ceiling, "ceiling lamp")
//!         .with_alias("main light")
//!         .with_scope(Room::Living),
//! )?;
//! catalog.insert(
//!     Entity::new(Lamp::Kitchen, "kitchen lamp")
//!         .with_alias("main light")
//!         .with_scope(Room::Kitchen),
//! )?;
//!
//! let mut resolver = EntityResolver::new(&EMBEDDER, catalog, ResolvePolicy::DEFAULT)?;
//! let living = ResolveScope::Within(Room::Living);
//! assert_eq!(
//!     resolver.resolve(Query::new("the standing lamp"), living)?,
//!     Resolution::Resolved(vec![Lamp::Couch])
//! );
//! ```
//!
//! `EntityResolver::with_limits(&EMBEDDER, catalog, policy, limits)` sets your own limits.
//!
//! A reference resolves in this order: the exact name, a group phrase, a choice phrase, an alias,
//! then the meaning of the names, aliases, and descriptions. A `ResolveScope`
//! keeps only the entities of one scope, and an entity without a scope matches only
//! `ResolveScope::Global`. A group phrase selects all its members in any scope. A reference that
//! fits several entities is `Resolution::Ambiguous` instead of a guess, and the scope can remove the
//! ambiguity:
//!
//! ```rust,ignore
//! // "main light" names the ceiling lamp and the kitchen lamp, so the user must choose.
//! assert_eq!(
//!     resolver.resolve(Query::new("main light"), ResolveScope::Global)?,
//!     Resolution::Ambiguous(vec![Lamp::Ceiling, Lamp::Kitchen])
//! );
//! // In the kitchen, it names one lamp.
//! assert_eq!(
//!     resolver.resolve(Query::new("main light"), ResolveScope::Within(Room::Kitchen))?,
//!     Resolution::Resolved(vec![Lamp::Kitchen])
//! );
//! ```
//!
//! The resolver embeds the name, each alias, and the description of every entity once. Change the
//! catalog through the resolver, with `insert`, `update`, `remove`, and `clear`, and it re-embeds
//! only the entities that changed, so it never returns an identifier it no longer holds:
//!
//! ```rust,ignore
//! resolver.remove(Lamp::Couch);
//! resolver.update(
//!     Entity::new(Lamp::Kitchen, "kitchen lamp")
//!         .with_alias("main light")
//!         .with_alias("pantry light")
//!         .with_scope(Room::Kitchen),
//! )?;
//! ```
//!
//! A `ResolvePolicy` sets the minimum similarity and the margin
//! within which entities stay ambiguous, and `ResolverLimits`
//! bound the entities and the cached prototypes. The defaults are starting points to measure again
//! for each model. The resolver is a `TargetLookup`, so `TurnCommands::handler` accepts it and
//! descriptions resolve by meaning inside a conversation. Set the scope that conversation lookups use
//! with `set_scope`. Pending choices and remembered targets must still be in scope when used;
//! an explicit group still selects all its members. The firmware keeps the authority over identity
//! and capabilities: it validates and authorizes every action on the identifiers that come back.
//!
//! # Reusing buffers
//!
//! The one-call methods allocate fresh buffers on every call. A firmware loop can keep a
//! [`Scratch`](model::Scratch), a [`LexicalScratch`](search::LexicalScratch), and a hits vector alive instead:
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
//! Once the buffers are warm, [`WordPieceTokenizer::encode_with`](model::WordPieceTokenizer::encode_with), [`Embedder::embed_with`],
//! [`Index::search_into`](search::Index::search_into), and [`Corpus::search_into`](search::Corpus::search_into) reuse their buffers. A call
//! allocates only if a scratch or the hits vector needs to grow. Reserve room for
//! `top_k.min(corpus.len())` hits, even if fewer entries pass the filter. Use [`Corpus::text`](search::Corpus::text) to borrow
//! the original text at a hit's insertion position.
//!
//! [`Index::search_into`](search::Index::search_into), [`Corpus::search_into`](search::Corpus::search_into), and [`Corpus::text`](search::Corpus::text) need the
//! `search` feature, while the tokenizer and embedder calls work in every configuration.
#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

#[cfg(feature = "chunker")]
#[cfg_attr(docsrs, doc(cfg(feature = "chunker")))]
pub mod chunker;
#[cfg(feature = "classifier")]
#[cfg_attr(docsrs, doc(cfg(feature = "classifier")))]
pub mod classifier;
#[cfg(feature = "entity-resolution")]
#[cfg_attr(docsrs, doc(cfg(feature = "entity-resolution")))]
pub mod entity_resolution;
#[cfg(feature = "evidence")]
#[cfg_attr(docsrs, doc(cfg(feature = "evidence")))]
pub mod evidence;
pub mod model;
#[cfg(feature = "ranking")]
#[cfg_attr(docsrs, doc(cfg(feature = "ranking")))]
pub mod ranking;
#[cfg(feature = "search")]
#[cfg_attr(docsrs, doc(cfg(feature = "search")))]
pub mod search;
#[cfg(feature = "turns")]
#[cfg_attr(docsrs, doc(cfg(feature = "turns")))]
pub mod turns;

#[doc(inline)]
pub use esp_agent_model::{Embedder, EmbedderConfig, Model, model};
#[cfg(feature = "ranking")]
#[cfg_attr(docsrs, doc(cfg(feature = "ranking")))]
#[doc(inline)]
pub use esp_agent_ranking::{Query, Ranking};
