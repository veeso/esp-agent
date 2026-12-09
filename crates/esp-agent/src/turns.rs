//! Holds conversations and recognizes declared commands. Re-exports `esp-agent-turns`.

/// Support items for the turn macros and `#[derive(TurnCommands)]`, which name this module
/// when the firmware depends only on the facade. Not part of the public API.
#[doc(hidden)]
pub use esp_agent_turns::_private;
#[doc(inline)]
pub use esp_agent_turns::{
    ActionSpec, ActiveVocabulary, CatalogError, Command, CommandHandler, Conversation,
    ConversationBuilder, DynamicTarget, DynamicTargetCatalog, NamedActions, RuntimeVocabulary,
    TargetCatalog, TargetId, TargetLookup, TargetMatch, TargetSelector, TurnCommands, TurnHandler,
    TurnOutcome, Vocabulary, VocabularyError, VocabularyLimits, target, targets, vocabulary,
};
