//! Conversation turns for `esp-agent` on bare-metal ESP32 chips.
//!
//! The crate recognizes the commands a firmware declares, resolves the devices they name,
//! asks which one the user means when a phrase is ambiguous, and remembers what a follow-up
//! such as "turn it off" refers to. It is the turn layer of
//! [`esp-agent`](https://docs.rs/esp-agent), which re-exports it with its `turns` feature,
//! and builds on the embedder of [`esp-agent-model`](https://docs.rs/esp-agent-model),
//! which ranks paraphrases by meaning.
//! It needs no stored texts.
//!
//! # Holding a conversation
//!
//! A [`Conversation`] owns an [`Embedder`] and a bounded memory, and
//! [`turn`](Conversation::turn) runs one line with a [`TurnHandler`] that the firmware
//! writes or declares. The handler parses commands from the original text, resolves
//! targets in its own catalog, and runs the actions. The second argument of `turn` is the
//! lowest similarity at which a command is accepted, and an exact command always scores
//! `1.0`:
//!
//! ```rust,ignore
//! use esp_agent_turns::{Conversation, Embedder, TurnOutcome};
//! use esp_agent_ranking::Query;
//!
//! let mut conversation = Conversation::builder(Embedder::new(POTION)).context(2).build();
//! match conversation.turn(Query::new("Turn on the lamp"), 0.20, &mut home)? {
//!     TurnOutcome::Clarify(choices) => ask_which(&choices),
//!     TurnOutcome::Executed(done) => report(done),
//!     _ => {}
//! }
//! ```
//!
//! # Completing a command
//!
//! `#[commands(drafts)]` on an action enum also reads unfinished commands, such as "dim the
//! lamp". `Action::parse_draft` returns a typed [`CommandDraft`] without running anything, and
//! [`ConversationBuilder::drafts`] builds a [`DraftConversation`], which asks for the target and
//! then for one value at a time.
//!
//! # Declaring devices and commands
//!
//! [`targets!`] builds a [`TargetCatalog`](esp_agent_entity_resolution::TargetCatalog) of
//! devices, the phrases that name them, and the aliases that pick one out of a question. `#[derive(TurnCommands)]` turns
//! `#[command("..")]` patterns on an action enum into [`TurnCommands::parse_command`], and
//! [`TurnCommands::handler`] joins the two with a callback that runs the action:
//!
//! ```rust,ignore
//! use esp_agent_entity_resolution::TargetCatalog;
//! use esp_agent_turns::{TurnCommands, targets};
//!
//! static LAMPS: TargetCatalog<u32> = targets! {
//!     device Desk = 1, "desk lamp" { aliases ["desk", "desk one"]; }
//!     device Floor = 2, "floor lamp" { aliases ["floor", "floor one"]; }
//!     choose "lamp" from [Desk, Floor];
//! };
//!
//! #[derive(TurnCommands)]
//! #[commands(previous = "it")]
//! enum Action {
//!     #[command("turn on {target}", "turn {target} on")]
//!     TurnOn,
//!     #[command("turn off {target}", "turn {target} off")]
//!     TurnOff,
//! }
//!
//! let mut handler = Action::handler(&LAMPS, |action, ids| home.dispatch(action, ids));
//! let outcome = conversation.turn(Query::new("Turn off the desk lamp"), 0.20, &mut handler)?;
//! ```
//!
//! Devices learned at run time go into an
//! [`EntityCatalog`](esp_agent_entity_resolution::EntityCatalog), built with [`target!`]. The
//! target type is the firmware's own: an integer, an enum, or any `Copy + Eq` type.
//! [`vocabulary!`] and [`RuntimeVocabulary`] declare the phrases of another language, and
//! [`CommandHandler::set_vocabulary`] switches between them while the conversation keeps
//! its memory.
#![no_std]
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

extern crate alloc;

mod commands;
mod context;
mod conversation;
mod draft_conversation;
mod drafts;
mod runtime_vocabulary;
mod semantic;
mod spelling;

#[doc(inline)]
pub use commands::{ActiveVocabulary, CommandHandler, TurnCommands, Vocabulary};
#[doc(inline)]
pub use context::{Command, TargetSelector, TurnHandler, TurnOutcome, TurnQuery};
#[doc(inline)]
pub use conversation::{Conversation, ConversationBuilder};
#[doc(inline)]
pub use draft_conversation::{DraftBuilder, DraftConversation, DraftTurnOutcome};
#[doc(inline)]
pub use drafts::{CommandDraft, DraftCommands, DraftError, DraftLimits, ParseOutcome, Rejection};
#[doc(no_inline)]
pub use esp_agent_model::Embedder;
#[doc(inline)]
pub use esp_agent_turns_macros::TurnCommands;
#[doc(inline)]
pub use runtime_vocabulary::{
    ActionSpec, NamedActions, RuntimeVocabulary, VocabularyError, VocabularyLimits,
};
#[doc(inline)]
pub use semantic::CommandCandidate;

/// Declares the devices of a firmware and the phrases that name them, and evaluates to a
/// [`TargetCatalog`](esp_agent_entity_resolution::TargetCatalog).
///
/// The body holds three kinds of declaration, in any order, each ending in a semicolon
/// except `device`, whose body is braced:
///
/// ```rust,ignore
/// use esp_agent::entity_resolution::TargetCatalog;
/// use esp_agent::turns::targets;
/// // With direct dependencies, use these imports instead:
/// // use esp_agent_entity_resolution::TargetCatalog;
/// // use esp_agent_turns::targets;
///
/// static LAMPS: TargetCatalog<u32> = targets! {
///     device Desk = 1, "desk lamp" {
///         aliases ["desk", "desk one"];
///     }
///     device Floor = 2, "floor lamp" {
///         aliases ["floor", "floor one"];
///     }
///     choose "lamp" from [Desk, Floor];
///     group ["living room", "living room lights"] = [Desk, Floor];
/// };
/// ```
///
/// * `device Name = id, "display name" { aliases [..]; }` declares a device with a stable
///   ID, a display name that also selects it in a command, and aliases that only pick it out
///   of a clarification. The ID is any constant expression of the target type, such as `1` or
///   `Lamp::Desk`. Two devices can share an alias.
/// * `choose "phrase" from [..];` makes the phrase ambiguous between its members, so the
///   [`Conversation`] asks the user to choose one.
/// * `group ["phrase", ..] = [..];` makes each phrase select all its members at once.
///
/// The declarations are checked while the firmware compiles. Duplicate identifiers or
/// device names, selectors that collide after normalization, empty selectors, and members
/// that name no declared device are compile errors that point at the declaration. The macro
/// compares integer literals by value and other IDs by the text of their expressions, so
/// distinct constant expressions that evaluate to the same ID may not be detected. The expansion is a
/// constant expression, so it can initialize a `static`.
#[macro_export]
macro_rules! targets {
    ($($input:tt)*) => {
        $crate::_private::catalog($crate::_private::compile_targets!([$crate] $($input)*))
    };
}

/// Builds an [`Entity`](esp_agent_entity_resolution::Entity) from values that firmware learns
/// at run time, to insert into an
/// [`EntityCatalog`](esp_agent_entity_resolution::EntityCatalog).
///
/// The arguments are those of `format!`: positional ones first, then named ones. The
/// positional order is `id`, `name`, `aliases`, and the named keys `id`, `name`, and
/// `aliases` can come in any order. `aliases` is optional, and a trailing comma is allowed.
///
/// ```rust,ignore
/// use esp_agent::entity_resolution::EntityCatalog;
/// use esp_agent::turns::target;
/// // With direct dependencies, use these imports instead:
/// // use esp_agent_entity_resolution::EntityCatalog;
/// // use esp_agent_turns::target;
///
/// let mut catalog = EntityCatalog::<u32, ()>::new();
/// for device in coordinator.devices() {
///     catalog.insert(target!(device.id, device.name, aliases = device.aliases))?;
/// }
/// ```
///
/// * `id` is the identifier of the target type, which the catalog infers.
/// * `name` is any value that is `Into<String>`, such as a `&str`, a `String`, or a
///   `&String`.
/// * `aliases` is any `IntoIterator` of values that are `Into<String>`, such as an array,
///   a `Vec<String>`, or a `&Vec<String>`.
///
/// The result has no scope: set one with
/// [`with_scope`](esp_agent_entity_resolution::Entity::with_scope). Each expression is
/// evaluated once, in the order written. A mistake in the argument list, such as a missing ID
/// or an unknown key, is a compile error. A conflict with the entries already in the catalog,
/// such as a duplicate ID, is a [`CatalogError`](esp_agent_entity_resolution::CatalogError)
/// that [`EntityCatalog::insert`](esp_agent_entity_resolution::EntityCatalog::insert) returns.
#[macro_export]
macro_rules! target {
    ($($input:tt)*) => {{
        $crate::_private::compile_target!(($crate::_private::Entity) $($input)*)
    }};
}

/// Declares the phrases of one language for an action enum, and evaluates to a
/// [`Vocabulary`].
///
/// Each entry names an enum variant and one or two clauses. Separate entries with
/// semicolons; the final semicolon is optional.
///
/// ```text
/// BODY := ITEM [; ITEM ..]
/// ITEM := ENTRY | cancel ["phrase", ..]
/// ENTRY := Enum::Variant [ { field: Type, .. } ] => CLAUSE [, CLAUSE]
/// CLAUSE := explicit ["pattern", ..] | previous ["phrase", ..]
/// ```
///
/// A body holds at least one entry and at most one `cancel` clause, with the capture-free
/// phrases that cancel a pending question (see [`TurnHandler::cancels`]).
///
/// * `explicit` patterns must hold a `{target}` capture, which becomes
///   [`TargetSelector::Explicit`].
/// * `previous` phrases must not hold `{target}`. A phrase such as "spegnila" refers to the
///   previous target as a whole and becomes [`TargetSelector::Previous`].
///
/// Patterns use the syntax of `#[command("..")]` (see [`TurnCommands`]), and a variant's
/// fields are listed with their types so `{field}` captures can be converted with
/// [`FromStr`](core::str::FromStr). A vocabulary has no previous word: "accendi lo" names a
/// target "lo", so write follow-ups as `previous` phrases. Spell the enum path identically
/// in every entry. Put generic arguments on the enum, as in `Dim::<u8>::Set`, not on the
/// variant. The arguments can use parameters from the enclosing scope, as in
/// `Dim::<T>::Set`. Literals match ignoring ASCII case only.
///
/// The expansion is a constant expression, so it can initialize a `static`. Problems such as
/// a missing `{target}`, a `{target}` in a `previous` phrase, or a duplicate field or
/// pattern are compile errors that point at the declaration.
///
/// If a nested macro emits a name that conflicts with the generated parser's input binding,
/// move the enum or field type into a caller-scope type alias and use the alias here.
///
/// ```rust,ignore
/// use esp_agent::turns::{CommandHandler, Vocabulary, vocabulary};
/// // With a direct esp-agent-turns dependency, use this import instead:
/// // use esp_agent_turns::{CommandHandler, Vocabulary, vocabulary};
///
/// static ITALIAN: Vocabulary<Action> = vocabulary! {
///     Action::TurnOn => explicit ["accendi {target}"], previous ["accendila", "accendilo"];
///     Action::TurnOff => explicit ["spegni {target}"], previous ["spegnila", "spegnilo"];
/// };
///
/// let handler = CommandHandler::new(&LAMPS, ITALIAN, |action, ids| home.dispatch(action, ids));
/// ```
#[macro_export]
macro_rules! vocabulary {
    ($($input:tt)*) => {
        $crate::_private::compile_vocabulary!([$crate] $($input)*)
    };
}

/// Support items for [`targets!`], [`target!`], and [`vocabulary!`]. Not part of the public
/// API.
#[doc(hidden)]
pub mod _private {
    pub use esp_agent_entity_resolution::_private::{RawCatalog, RawDevice, RawSelector, catalog};
    pub use esp_agent_entity_resolution::Entity;
    pub use esp_agent_turns_macros::{compile_target, compile_targets, compile_vocabulary};

    pub use crate::commands::{CaptureMatch, selector, split, trim_sentence, trim_vocabulary};
    pub use crate::drafts::parse_draft;
    pub use crate::runtime_vocabulary::RuntimeMatch;
    pub use crate::semantic::{Declared, ExactParse, PhraseSpec, TARGET_SLOT};
}
