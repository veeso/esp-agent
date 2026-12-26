//! Holds conversations and recognizes declared commands. Re-exports [`esp-agent-turns`](esp_agent_turns).
//!
//! This module needs the `turns` feature. A [`Conversation`] dispatches the commands it
//! recognizes to a firmware-provided [`TurnHandler`], and keeps a bounded memory so that a
//! later turn can refer to what an earlier one named.
//!
//! # Holding a conversation
//!
//! A [`Conversation`] keeps its own copy of the [`Embedder`](crate::model::Embedder) for ranking
//! paraphrases of the commands. [`Conversation::new`] takes an
//! [`Embedder`](crate::model::Embedder) and creates one without memory, and
//! [`Conversation::builder`] with [`context`](ConversationBuilder::context) gives it a bounded
//! memory. The handler parses commands and resolves targets in its catalog. The
//! firmware must validate and authorize the action before carrying it out. The conversation
//! can ask which target the user means, resolve the answer, and let a later command refer to a
//! single remembered target. The second argument of [`turn`](Conversation::turn) sets the
//! minimum similarity for accepting a command, and an exact command scores `1.0`. The result
//! is a [`TurnOutcome`]:
//!
//! ```rust,ignore
//! use esp_agent::turns::{Conversation, TurnOutcome};
//! use esp_agent::{Embedder, Model, Query, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//! static EMBEDDER: Embedder = Embedder::new(USEM);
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
//! A handler can be written by hand, or declared. [`targets!`] builds a `TargetCatalog` of
//! devices, the phrases that name them, and the aliases that pick one out of a question.
//! `#[derive(TurnCommands)]` turns `#[command("..")]` patterns on an action enum into
//! [`TurnCommands::parse_command`]. [`TurnCommands::handler`] joins the two with a callback
//! that runs the action on the firmware's devices:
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
//! The target type is the firmware's own: an integer, an enum, or any `Copy + Eq` type.
//! Devices that firmware learns after startup, from a scan or a coordinator, go into an
//! `EntityCatalog` instead. Build each `Entity` with [`target!`], insert it, and pass the
//! catalog to [`TurnCommands::handler`] exactly like a `targets!` catalog. The handler accepts
//! any `TargetLookup`.
//!
//! # Switching languages
//!
//! A device with a language setting can switch its commands at run time. [`vocabulary!`]
//! declares the phrases of one language, including `previous` phrases such as the Italian
//! "spegnila" that refer to the last target without naming it. Build the handler with
//! [`CommandHandler::new`] and select the language between turns with
//! [`CommandHandler::set_vocabulary`]. With turn memory enabled, the conversation remembers the
//! desk lamp from the first successful turn and keeps it across the switch:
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
//! The phrases of a language can also arrive at run time, for example from a coordinator. A
//! [`RuntimeVocabulary`] is built from strings, checks each one with the rules of
//! [`vocabulary!`] within [`VocabularyLimits`], and returns a [`VocabularyError`] instead of
//! aborting. `#[derive(TurnCommands)]` implements [`NamedActions`], so phrases name the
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
//! A turn ranks the command phrases with the [`Query`](crate::ranking::Query) it receives. The default
//! ranks by meaning. `CommandHandler::with_lexical_index` keeps BM25 postings of the
//! phrases, so a turn can also rank by exact words, and the filter and the hint of the
//! query see each phrase as a [`CommandCandidate`] with its cleaned `intent` and its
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
//! The macros and the handler are independent. A handwritten [`TurnHandler`] can call
//! [`Vocabulary::parse_turn`] or [`TurnCommands::parse_command`] from its `parse`, try input of
//! its own after it, and use a catalog for the two lookups. Generated exact
//! matchers borrow the input. Field conversions and handwritten parsers can allocate. Ranking
//! allocates temporary buffers. Both macros check their declarations while the firmware
//! compiles.
//!
//! # Completing a command
//!
//! `#[commands(drafts)]` on an action enum also reads unfinished commands, such as "dim the
//! lamp". `Action::parse_draft` returns a typed [`CommandDraft`] without running anything, and
//! [`ConversationBuilder::drafts`] builds a [`DraftConversation`], which asks for the target and
//! then for one value at a time. It returns a [`DraftTurnOutcome`], keeps typed values and target
//! IDs for one session, and reports a [`DraftError`] for a line over its [`DraftLimits`].
//! Firmware calls [`DraftConversation::cancel`] when a question expires:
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

/// Support items for the turn macros and `#[derive(TurnCommands)]`, which name this module
/// when the firmware depends only on the facade. Not part of the public API.
#[doc(hidden)]
pub use esp_agent_turns::_private;
#[doc(inline)]
pub use esp_agent_turns::{
    ActionSpec, ActiveVocabulary, Command, CommandCandidate, CommandDraft, CommandHandler,
    Conversation, ConversationBuilder, DraftBuilder, DraftCommands, DraftConversation, DraftError,
    DraftLimits, DraftTurnOutcome, NamedActions, ParseOutcome, Rejection, RuntimeVocabulary,
    TargetSelector, TurnCommands, TurnHandler, TurnOutcome, TurnQuery, Vocabulary, VocabularyError,
    VocabularyLimits, target, targets, vocabulary,
};
