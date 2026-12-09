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
//! route requests to labels, and recognize declared commands with context for follow-ups.
//! The [semantic search console], [technical fault console], and [home assistant] show
//! these capabilities in example firmware.
//!
//! The model layer builds on [`static-models-bm`](https://github.com/qdrant-labs/static-models-bm)
//! by [AstraBert](https://github.com/AstraBert) at [qdrant-labs](https://github.com/qdrant-labs).
//!
//! [semantic search console]: https://esp-agent.veeso.dev/search.html#example-with-the-semantic-search-console
//! [technical fault console]: https://esp-agent.veeso.dev/classification.html#classify-a-technical-fault
//! [home assistant]: https://esp-agent.veeso.dev/turns.html#example-with-the-home-assistant
//!
//! # Crates
//!
//! `esp-agent` re-exports four layer crates, so firmware needs only this dependency:
//!
//! * [`esp-agent-model`](esp_agent_model) opens a model and embeds text: [`Model`],
//!   [`Embedder`], [`WordPieceTokenizer`], [`Scratch`], and [`model!`].
//! * [`esp-agent-retrieval`](esp_agent_retrieval) searches stored texts: [`Knowledge`],
//!   [`Index`], and [`Agent`]. It is re-exported with the `search` feature, which is on
//!   by default.
//! * [`esp-agent-classifier`](#classifying-and-routing-text) ranks firmware-defined labels by
//!   meaning: `SemanticClassifier`, `ClassifierLimits`, and `ClassifierError`. It is
//!   re-exported only with the `classifier` feature.
//! * [`esp-agent-turns`](esp_agent_turns) holds conversations: [`Conversation`], the
//!   catalogs, the vocabularies, and the turn macros. It is re-exported only with the
//!   `turns` feature.
//!
//! Retrieval, turns, and the classifier all build on the model crate. Firmware can use any
//! of them independently or combine them, with a different type for search payloads and
//! command actions. To use a subset of the facade, pick one of the feature sets below,
//! or depend directly on the layer crates you need.
//!
//! # Feature flags
//!
//! | name     | description                                                                    | default |
//! |----------|--------------------------------------------------------------------------------|---------|
//! | `search` | Re-export `esp-agent-retrieval`: knowledge stores, indexes, and search agents. | ✔       |
//! | `turns`  | Re-export `esp-agent-turns`: conversations, catalogs, and vocabularies.        |         |
//! | `classifier` | Re-export `esp-agent-classifier`: classification and routing by meaning.   |         |
//!
//! The model layer is always available. With a checkout next to your firmware project,
//! add this entry under `[dependencies]` for classifier-only firmware.
//!
//! ```toml
//! esp-agent = { path = "../esp-agent/crates/esp-agent", default-features = false, features = ["classifier"] }
//! ```
//!
//! | Configuration   | Default features | Additional features   | Exposes                              |
//! |-----------------|------------------|-----------------------|--------------------------------------|
//! | default         | enabled          |                       | model and search                     |
//! | minimal         | disabled         |                       | model                                |
//! | turns only      | disabled         | `turns`               | model and turns                      |
//! | classifier only | disabled         | `classifier`          | model and classifier                 |
//! | combined        | enabled          | `classifier`, `turns` | model, search, turns, and classifier |
//!
//! A layer whose feature is off is not compiled.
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
//! The table is included as-is and stays in flash, where it is read in place. The
//! vocabulary is compiled into a sorted binary blob that is also read in place.
//! [`model!`] embeds the model in the app image, so the application partition must be
//! large enough to hold every model: potion-2M takes about 7.2 MiB. [`Model::from_bytes`]
//! loads a packed image from elsewhere, such as a flash partition of its own, as the
//! [guide](https://esp-agent.veeso.dev/partitions.html) explains. A [`Scratch`] retains
//! heap capacity for use across embedding and search calls.
//!
//! # Embedding text
//!
//! An [`Embedder`] pairs a [`Model`] with an [`EmbedderConfig`] that can change at run
//! time:
//!
//! ```rust,ignore
//! use esp_agent::{Embedder, Model, model};
//!
//! static POTION: Model = model!("model");
//!
//! let mut embedder = Embedder::new(POTION);
//! embedder.config_mut().max_length = 128;
//! let vector = embedder.embed("Qdrant is a vector search engine written in Rust.");
//! ```
//!
//! # Searching stored texts
//!
//! This section needs the `search` feature, which is on by default.
//!
//! A [`Knowledge`] store pairs an [`Embedder`] with an [`Index`]. It holds texts with a
//! payload each, and any number of [`Agent`]s can borrow it. An agent takes the same
//! [`Model`] and returns the stored texts closest in meaning to a query:
//!
//! ```rust,ignore
//! use esp_agent::{Agent, Embedder, Knowledge, Model, model};
//!
//! static POTION: Model = model!("model");
//!
//! let mut knowledge = Knowledge::new(Embedder::new(POTION));
//! knowledge.insert("Paris is the capital of France.", 1);
//! knowledge.insert("Water boils at 100 degrees Celsius.", 2);
//! let agent = Agent::new(POTION, &knowledge).expect("the store is embedded with POTION");
//! let best = agent.search("Which city is France's capital?", 1);
//! ```
//!
//! [`Agent::new`] returns [`AgentError::ModelMismatch`] when the store was embedded with
//! another model, since vectors of two models cannot be compared.
//!
//! A search scores every stored entry by cosine similarity, so scores stay correct when
//! the embedder's `normalize` setting is off. Hits come back by descending score, and
//! entries with equal scores keep their insertion order. A `k` larger than the number of
//! entries returns every entry, and a `k` of zero returns none. A query with no known
//! words scores every entry `0.0`, so the hits are the first entries in insertion order.
//! An [`Index`] stores vectors you computed yourself in the same way.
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
//! use esp_agent::{Embedder, SemanticClassifier};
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
//! A label scores as its best example and appears once. Results come back by descending
//! cosine similarity, and labels with equal scores keep the order in which they were first
//! added. A `top_k` of zero, or a classifier with no labels, returns no results.
//! `SemanticClassifier::similarity` compares two texts, and
//! `SemanticClassifier::add_prototype` stores a vector you computed elsewhere.
//!
//! `ClassifierLimits` bound the classifier: 16 labels and 64 examples by default. An
//! addition that would exceed a limit returns a `ClassifierError` and stores nothing. Each
//! cached example costs `dim * 4 + 4` bytes, which is 260 bytes with potion-2M and about
//! 16.3 KiB for the 64 default examples. Classification is prototype-based and does not
//! guarantee zero-shot generalization, and a score is a similarity, not a safety decision.
//!
#![cfg_attr(
    feature = "classifier",
    doc = "See [`SemanticClassifier`], [`ClassifierLimits`], and [`ClassifierError`] for the classifier API."
)]
//!
//! # Holding a conversation
//!
//! This section and the next one need the `turns` feature.
//!
//! A [`Conversation`] dispatches recognized commands to a firmware-provided
//! [`TurnHandler`]. It owns an [`Embedder`] for ranking paraphrases of the commands.
//! [`Conversation::builder`] with [`context`](ConversationBuilder::context) gives it a
//! bounded memory. The handler parses commands and resolves targets in its catalog.
//! The firmware must validate and authorize the action before carrying it out. The
//! conversation can ask which target the user means, resolve the answer, and let a later
//! command refer to a single remembered target. The second argument of
//! [`turn`](Conversation::turn) sets the minimum similarity for accepting a command.
//! An exact command scores `1.0`.
//!
//! ```rust,ignore
//! use esp_agent::{Conversation, Embedder, TurnOutcome};
//!
//! let mut conversation = Conversation::builder(Embedder::new(POTION)).context(2).build();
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
//! A handler can be written by hand, or declared. [`targets!`] builds a [`TargetCatalog`]
//! of devices, the phrases that name them, and the replies that pick one out of a
//! question. `#[derive(TurnCommands)]` turns `#[command("..")]` patterns on an action enum
//! into [`TurnCommands::parse_command`]. [`TurnCommands::handler`] joins the two with a
//! callback that runs the action on the firmware's devices:
//!
//! ```rust,ignore
//! use esp_agent::{TargetCatalog, TurnCommands, targets};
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
//! [`DynamicTargetCatalog`] instead. Build each entry with [`target!`], insert it, and pass
//! the catalog to [`TurnCommands::handler`] exactly like a `targets!` catalog. The handler
//! accepts any [`TargetLookup`].
//!
//! A device with a language setting can switch its commands at run time. [`vocabulary!`]
//! declares the phrases of one language, including `previous` phrases such as the Italian
//! "spegnila" that refer to the last target without naming it. Build the handler with
//! [`CommandHandler::new`] and select the language between turns with
//! [`CommandHandler::set_vocabulary`]. With turn memory enabled, the conversation remembers
//! the desk lamp from the first successful turn and keeps it across the switch:
//!
//! ```rust,ignore
//! use esp_agent::{CommandHandler, TurnOutcome, Vocabulary, vocabulary};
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
//! A [`RuntimeVocabulary`] is built from strings, checks each one with the rules of
//! [`vocabulary!`] within [`VocabularyLimits`], and returns a [`VocabularyError`] instead of
//! aborting. `#[derive(TurnCommands)]` implements [`NamedActions`], so phrases name the
//! variants directly:
//!
//! ```rust,ignore
//! use esp_agent::RuntimeVocabulary;
//!
//! let mut german = RuntimeVocabulary::<Action>::new();
//! german.insert_explicit("TurnOff", "schalte {target} aus")?;
//! german.insert_previous("TurnOff", "ausschalten")?;
//! handler.set_vocabulary(german);
//! ```
//!
//! The macros and the handler are independent. A handwritten [`TurnHandler`] can call
//! [`Vocabulary::parse_turn`] or [`TurnCommands::parse_command`] from its `parse`, try input of its
//! own after it, and use a catalog for the two lookups. That is the way to ask a question the
//! conversation does not manage, such as the value a command is missing. The firmware example in
//! the repository asks "To what brightness?" this way. Generated exact matchers borrow the input.
//! Field conversions and handwritten parsers can allocate. Ranking allocates temporary buffers.
//! Both macros check their declarations while the firmware compiles.
//!
//! # Reusing buffers
//!
//! The one-call methods allocate fresh buffers on every call. A firmware loop can keep a
//! [`Scratch`] and a hits vector alive instead:
//!
//! ```rust,ignore
//! extern crate alloc;
//!
//! use alloc::vec::Vec;
//! use esp_agent::{Hit, Scratch};
//!
//! let mut scratch = Scratch::new();
//! let mut hits: Vec<Hit<'_, u32>> = Vec::with_capacity(3);
//! loop {
//!     agent.search_with(&next_question(), 3, &mut scratch, &mut hits);
//!     for hit in &hits {
//!         let text = agent.knowledge().text(hit.index).unwrap();
//!     }
//! }
//! ```
//!
//! Once the buffers are warm, [`WordPieceTokenizer::encode_with`], [`Embedder::embed_with`],
//! [`Index::search_into`], and [`Agent::search_with`] reuse their buffers. A call
//! allocates only if the scratch or hits vector needs to grow. Reserving room for `k`
//! hits covers any search returning up to `k` entries. Use [`Knowledge::text`] to borrow
//! the original text at a hit's insertion position.
//!
//! [`Index::search_into`], [`Agent::search_with`], and [`Knowledge::text`] need the
//! `search` feature, while the tokenizer and embedder calls work in every configuration.
#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

#[cfg(feature = "classifier")]
#[cfg_attr(docsrs, doc(cfg(feature = "classifier")))]
#[doc(inline)]
pub use esp_agent_classifier::{
    ClassifiedResult, ClassifierError, ClassifierLimits, SemanticClassifier,
};
#[doc(inline)]
pub use esp_agent_model::{
    Embedder, EmbedderConfig, Model, ModelError, Scratch, WordPieceTokenizer, cosine_similarity,
    model, normalize,
};
#[cfg(feature = "search")]
#[cfg_attr(docsrs, doc(cfg(feature = "search")))]
#[doc(inline)]
pub use esp_agent_retrieval::{Agent, AgentError, Hit, Index, Knowledge, TextHit};
/// Support items for the turn macros and `#[derive(TurnCommands)]`, which name this crate
/// when the firmware depends only on it. Not part of the public API.
#[cfg(feature = "turns")]
#[doc(hidden)]
pub use esp_agent_turns::_private;
#[cfg(feature = "turns")]
#[cfg_attr(docsrs, doc(cfg(feature = "turns")))]
#[doc(inline)]
pub use esp_agent_turns::{
    ActionSpec, ActiveVocabulary, CatalogError, Command, CommandHandler, Conversation,
    ConversationBuilder, DynamicTarget, DynamicTargetCatalog, NamedActions, RuntimeVocabulary,
    TargetCatalog, TargetId, TargetLookup, TargetMatch, TargetSelector, TurnCommands, TurnHandler,
    TurnOutcome, Vocabulary, VocabularyError, VocabularyLimits, target, targets, vocabulary,
};
