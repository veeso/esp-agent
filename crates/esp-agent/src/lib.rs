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
//! Today you can turn text into vectors, search stored texts by meaning, classify text and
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
//! needs only this dependency. The crate root holds only these modules:
//!
//! * [`model`] re-exports [`esp-agent-model`](esp_agent_model), which opens a model and embeds
//!   text: [`Model`](model::Model), [`Encoding`](model::Encoding), [`Embedder`](model::Embedder),
//!   [`WordPieceTokenizer`](model::WordPieceTokenizer), [`Scratch`](model::Scratch), and
//!   [`model!`](model::model!).
//! * `search` re-exports [`esp-agent-retrieval`](esp_agent_retrieval), which searches stored
//!   texts: [`Knowledge`](search::Knowledge), [`Index`](search::Index), and
//!   [`Agent`](search::Agent). It exists with the `search` feature, which is on by default.
//! * `chunker` re-exports `esp-agent-chunker`, which splits documents into token-bounded passages
//!   that trace back to their source: `Chunker`, `ChunkConfig`, `Passage`, `Section`, and
//!   `ChunkError`. It exists only with the `chunker` feature.
//! * `classifier` re-exports `esp-agent-classifier`, which ranks firmware-defined labels by
//!   meaning and decides on the ranking with `SemanticClassifier`, `MatchPolicy`,
//!   `ClassifierLimits`, and `ClassifierError`. It exists only with the `classifier` feature.
//! * `turns` re-exports [`esp-agent-turns`](esp_agent_turns), which holds conversations:
//!   [`Conversation`](turns::Conversation), the catalogs, the vocabularies, and the turn
//!   macros. It exists only with the `turns` feature.
//!
//! Retrieval, turns, the chunker, and the classifier all build on the model crate. Firmware can use any
//! of them independently or combine them, with a different type for search payloads and
//! command actions. To use a subset of the facade, pick one of the feature sets below,
//! or depend directly on the layer crates you need.
//!
//! # Feature flags
//!
//! | name         | description                                                                      | default |
//! |--------------|----------------------------------------------------------------------------------|---------|
//! | `search`     | Enable the `search` module: knowledge stores, indexes, and search agents.        | ✔       |
//! | `turns`      | Enable the `turns` module: conversations, catalogs, and vocabularies.            |         |
//! | `chunker`    | Enable the `chunker` module: splitting documents into traceable passages.        |         |
//! | `classifier` | Enable the `classifier` module: classification and routing by meaning.           |         |
//! | `f16`        | Pool model tables of `f16` weights.                                              |         |
//! | `int8`       | Pool model tables of 8-bit codes.                                                |         |
//!
//! The model layer is always available. The examples below use `usem-500k-en`
//! with the `int8` feature. For classifier-only firmware, add this entry under
//! `[dependencies]`.
//!
//! ```toml
//! esp-agent = { version = "0.8", default-features = false, features = ["classifier", "int8"] }
//! ```
//!
//! | Configuration   | Default features | Additional features                      | Exposes                                       |
//! | --------------- | ---------------- | ---------------------------------------- | --------------------------------------------- |
//! | search only     | enabled          | `int8`                                   | model and search                              |
//! | model only      | disabled         | `int8`                                   | model                                         |
//! | turns only      | disabled         | `int8`, `turns`                          | model and turns                               |
//! | chunker only    | disabled         | `chunker`, `int8`                        | model and chunker                             |
//! | classifier only | disabled         | `classifier`, `int8`                     | model and classifier                          |
//! | combined        | enabled          | `chunker`, `classifier`, `int8`, `turns` | model, search, turns, classifier, and chunker |
//!
//! A layer whose feature is off is not compiled. `f16` and `int8` add no layer, only the
//! pooling of their [encodings](model::Encoding), and combine with any configuration.
//!
//! # Embedding a model
//!
//! The library ships no model. The firmware embeds its own with [`model!`](model::model!), which takes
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
//! [`model!`](model::model!) embeds the model in the app image, so the application partition must be
//! large enough for both the firmware and its model. The compiled model data takes about
//! 0.64 MiB for usem-500k-en and 7.64 MiB for potion-2M in F32.
//! [`Model::from_bytes`](model::Model::from_bytes) loads a packed image from elsewhere, such as a flash partition of its own, as the
//! [guide](https://esp-agent.veeso.dev/partitions.html) explains. A [`Scratch`](model::Scratch) retains
//! heap capacity for use across embedding and search calls.
//!
//! # Embedding text
//!
//! An [`Embedder`](model::Embedder) pairs a [`Model`](model::Model) with an [`EmbedderConfig`](model::EmbedderConfig) that can change at run
//! time:
//!
//! ```rust,ignore
//! use esp_agent::model::{Embedder, Model, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//!
//! let mut embedder = Embedder::new(USEM);
//! embedder.config_mut().max_length = 128;
//! let vector = embedder.embed("Replace the pump bearing when vibration rises above 7 millimeters per second.");
//! ```
//!
//! # Searching stored texts
//!
//! This section needs the `search` feature, which is on by default.
//!
//! A [`Knowledge`](search::Knowledge) store pairs an [`Embedder`](model::Embedder) with an [`Index`](search::Index). It holds texts with a
//! payload each, and any number of [`Agent`](search::Agent)s can borrow it. An agent takes the same
//! [`Model`](model::Model) and returns the stored texts closest in meaning to a query:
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
//! [`Agent::new`](search::Agent::new) returns [`AgentError::ModelMismatch`](search::AgentError::ModelMismatch) when the store was embedded with
//! another model, since vectors of two models cannot be compared.
//!
//! A plain search scores every stored entry by cosine similarity, so scores stay correct when
//! the embedder's `normalize` setting is off. Hits come back by descending score, and
//! entries with equal scores keep their insertion order. A `k` larger than the number of
//! entries returns every entry, and a `k` of zero returns none. A query with no known
//! words scores every entry `0.0`, so the hits are the first entries in insertion order.
//! An [`Index`](search::Index) stores vectors you computed yourself in the same way.
//!
//! # Filtering by device context
//!
//! The filter excludes passages for other revisions before ranking. A missing
//! revision returns no hits. A hint puts preferred eligible passages first.
//! Within each group, hits rank by descending cosine similarity and ties keep
//! insertion order. Using the same `USEM` model as above, look up the reset
//! instructions for revision 2 and check what happens for revision 3.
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
//! See [`search::LexicalIndex::heap_size`] to size the index.
//!
//! # Splitting documents into passages
//!
//! This section needs the `chunker` feature. It does not need `search`.
//!
//! A `Chunker` cuts a document into passages that fit a token budget. Each passage is an exact
//! slice of the source, with its document ID, its position, its byte range, and an optional
//! section tag. Tokens are counted on the original slice with the tokenizer of the embedder
//! you give, unknown words included:
//!
//! ```rust,ignore
//! use esp_agent::chunker::{ChunkConfig, Chunker};
//! use esp_agent::model::Embedder;
//!
//! let embedder = Embedder::new(USEM);
//! let config = ChunkConfig::Recursive {
//!     min_tokens: 16,
//!     max_tokens: 96,
//!     overlap_tokens: 8,
//!     separators: &["\n\n", "\n", " "],
//! };
//! let chunker = Chunker::new(&embedder, config)?;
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
//! # Classifying and routing text
//!
//! This section needs the `classifier` feature.
//!
//! A `SemanticClassifier` ranks labels you define by how close their example phrases are
//! in meaning to a query. It needs no document store and no conversation. The same
//! classifier sorts a message into a category or routes a request to diagnostics, a manual
//! lookup, or device control:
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
//! A label scores as its best example and appears once. Results come back by descending
//! cosine similarity, and labels with equal scores keep the order in which they were first
//! added. A `top_k` of zero, or a classifier with no labels, returns no results.
//! `SemanticClassifier::similarity` compares two texts, and
//! `SemanticClassifier::add_prototype` stores a vector you computed elsewhere and refuses
//! one that another model embedded.
//!
//! `ClassifierLimits` bound the classifier: 16 labels and 64 examples by default. An
//! addition that would exceed a limit returns a `ClassifierError` and stores nothing. Each
//! cached example costs `dim * 4 + 4` bytes, which is 260 bytes with a 64-dimension model and about
//! 16.3 KiB for the 64 default examples. Classification is prototype-based and does not
//! guarantee zero-shot generalization, and a score is a similarity, not a safety decision.
//!
//! When firmware needs a decision instead of a ranking, `SemanticClassifier::decide`
//! applies a `MatchPolicy` to the same ranking:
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
//! A query is unknown when it is empty, when the model knows none or too few of its words,
//! when the classifier has no labels, or when no label scores at least the minimum
//! similarity. A query that embeds to the zero vector is also unknown, even when the minimum
//! similarity is zero. With several viable labels, a lead under the minimum margin, or equal
//! scores, is ambiguous. Otherwise the best label is matched. The default policy (0.20 similarity,
//! 0.15 margin, and 0.5 known-token ratio) is a starting point measured with Potion 2M. A
//! decision is a label, not a command or a safety decision.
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
//! [`TurnHandler`](turns::TurnHandler). It owns an [`Embedder`](model::Embedder) for ranking paraphrases of the commands.
//! [`Conversation::builder`](turns::Conversation::builder) with [`context`](turns::ConversationBuilder::context) gives it a
//! bounded memory. The handler parses commands and resolves targets in its catalog.
//! The firmware must validate and authorize the action before carrying it out. The
//! conversation can ask which target the user means, resolve the answer, and let a later
//! command refer to a single remembered target. The second argument of
//! [`turn`](turns::Conversation::turn) sets the minimum similarity for accepting a command.
//! An exact command scores `1.0`.
//!
//! ```rust,ignore
//! use esp_agent::model::Embedder;
//! use esp_agent::turns::{Conversation, TurnOutcome};
//!
//! let mut conversation = Conversation::builder(Embedder::new(USEM)).context(2).build();
//! match conversation.turn("Turn on the lamp", 0.20, &mut home) {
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
//! A handler can be written by hand, or declared. [`targets!`](turns::targets!) builds a [`TargetCatalog`](turns::TargetCatalog)
//! of devices, the phrases that name them, and the replies that pick one out of a
//! question. `#[derive(TurnCommands)]` turns `#[command("..")]` patterns on an action enum
//! into [`TurnCommands::parse_command`](turns::TurnCommands::parse_command). [`TurnCommands::handler`](turns::TurnCommands::handler) joins the two with a
//! callback that runs the action on the firmware's devices:
//!
//! ```rust,ignore
//! use esp_agent::turns::{TargetCatalog, TurnCommands, targets};
//!
//! static LAMPS: TargetCatalog = targets! {
//!     device Desk = 1, "desk lamp" { replies ["desk", "desk one"]; }
//!     device Floor = 2, "floor lamp" { replies ["floor", "floor one"]; }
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
//! let outcome = conversation.turn("Dim it to 12%", 0.20, &mut handler);
//! ```
//!
//! Devices that firmware learns after startup, from a scan or a coordinator, go into a
//! [`DynamicTargetCatalog`](turns::DynamicTargetCatalog) instead. Build each entry with [`target!`](turns::target!), insert it, and pass
//! the catalog to [`TurnCommands::handler`](turns::TurnCommands::handler) exactly like a `targets!` catalog. The handler
//! accepts any [`TargetLookup`](turns::TargetLookup).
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
//! assert!(matches!(conversation.turn("Turn on desk lamp", 0.20, &mut handler), TurnOutcome::Executed(_)));
//!
//! handler.set_vocabulary(ITALIAN);
//! // Dispatches TurnOff on the same desk lamp.
//! assert!(matches!(conversation.turn("Spegnila", 0.20, &mut handler), TurnOutcome::Executed(_)));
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
//! The macros and the handler are independent. A handwritten [`TurnHandler`](turns::TurnHandler) can call
//! [`Vocabulary::parse_turn`](turns::Vocabulary::parse_turn) or [`TurnCommands::parse_command`](turns::TurnCommands::parse_command) from its `parse`, try input of its
//! own after it, and use a catalog for the two lookups. That is the way to ask a question the
//! conversation does not manage, such as the value a command is missing. The firmware example in
//! the repository asks "To what brightness?" this way. Generated exact matchers borrow the input.
//! Field conversions and handwritten parsers can allocate. Ranking allocates temporary buffers.
//! Both macros check their declarations while the firmware compiles.
//!
//! # Reusing buffers
//!
//! The one-call methods allocate fresh buffers on every call. A firmware loop can keep a
//! [`Scratch`](model::Scratch) and a hits vector alive instead:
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
//! For lexical and hybrid searches, also pass a [`LexicalScratch`](search::LexicalScratch)
//! as [`lexical_scratch`](search::SearchQuery::lexical_scratch).
//! Once the buffers are warm, [`WordPieceTokenizer::encode_with`](model::WordPieceTokenizer::encode_with), [`Embedder::embed_with`](model::Embedder::embed_with),
//! [`Index::search_into`](search::Index::search_into), and [`Agent::search`](search::Agent::search) with the `scratch` and `context_hits` of a [`SearchQuery`](search::SearchQuery) reuse their buffers. A call
//! allocates only if the scratch or hits vector needs to grow. Reserve room for
//! `top_k.min(knowledge.len())` hits, even if fewer entries pass the filter. Use [`Knowledge::text`](search::Knowledge::text) to borrow
//! the original text at a hit's insertion position.
//!
//! [`Index::search_into`](search::Index::search_into), [`Agent::search`](search::Agent::search), and [`Knowledge::text`](search::Knowledge::text) need the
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
pub mod model;
#[cfg(feature = "search")]
#[cfg_attr(docsrs, doc(cfg(feature = "search")))]
pub mod search;
#[cfg(feature = "turns")]
#[cfg_attr(docsrs, doc(cfg(feature = "turns")))]
pub mod turns;
