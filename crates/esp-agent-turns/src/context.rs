//! The memory of a conversation and the types of a turn.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::Cell;
use core::fmt;

use esp_agent_entity_resolution::TargetMatch;
use esp_agent_model::Embedder;
use esp_agent_ranking::{LexicalIndex, Ranking, SearchError};

use crate::semantic::{CommandCandidate, check_ranking};

/// How a command names the targets it acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetSelector<'a> {
    /// A name, an alias, or a group such as a room, taken from the user's text.
    Explicit(&'a str),
    /// A singular reference such as "it" to the targets of the last successful command.
    Previous,
}

/// A command a [`TurnHandler`] extracted from the user's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a, T> {
    /// The action to run, with its arguments.
    pub action: T,
    /// The targets the action applies to.
    pub target: TargetSelector<'a>,
}

/// The result of one [`Conversation::turn`](crate::Conversation::turn).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnOutcome<Success, Error, Target> {
    /// The handler ran the action and returned this result.
    Executed(Success),
    /// The handler ran the action and it failed. The last successful targets stay remembered.
    Failed(Error),
    /// The user must choose one of these targets, and the next turn can answer.
    Clarify(Vec<Target>),
    /// The user must give a complete command naming a more specific target.
    NeedTarget,
    /// The text is neither a command nor an answer to a pending question.
    Unrecognized,
    /// The user cancelled. Any pending question is already dropped and the remembered
    /// targets stay.
    Cancelled,
}

/// A test on a [`CommandCandidate`], shared by the filter and the hint of a [`TurnQuery`].
type CandidateTest<'q> = &'q dyn Fn(&CommandCandidate<'_>) -> bool;

/// How one turn ranks the phrases of a vocabulary.
///
/// [`Conversation::turn`](crate::Conversation::turn) builds it from the
/// [`Query`](esp_agent_ranking::Query) of the turn and hands it to every
/// [`TurnHandler::parse`] call of that turn. It is `Copy`, so a handler passes it on freely. A
/// handler that delegates to [`Vocabulary::parse_turn`](crate::Vocabulary::parse_turn) passes it
/// unchanged.
///
/// It carries the [`Ranking`], the filter for fallback candidates, the hint for binding aliases,
/// and the postings of the vocabulary that a lexical or hybrid ranking reads. Use
/// [`accepts`](Self::accepts) to filter candidates before scoring. Use [`prefers`](Self::prefers)
/// only to put preferred aliases of the winning action and target mode first when trying to
/// bind the input.
#[derive(Clone, Copy)]
pub struct TurnQuery<'q> {
    ranking: Ranking,
    filter: Option<CandidateTest<'q>>,
    hint: Option<CandidateTest<'q>>,
    lexical: Option<&'q LexicalIndex>,
    lexical_matches_vocabulary: bool,
    /// The captured previous-target reference from the current exact parse, if any.
    pub(crate) previous_capture: Option<&'q Cell<Option<(usize, usize)>>>,
    /// Receives the number of captures of the phrase that a ranking picked, if any.
    pub(crate) ranked_captures: Option<&'q Cell<usize>>,
}

impl<'q> TurnQuery<'q> {
    /// Creates a query that ranks by `ranking`, with no filter, no hint, and no postings.
    #[must_use]
    pub const fn new(ranking: Ranking) -> Self {
        Self {
            ranking,
            filter: None,
            hint: None,
            lexical: None,
            lexical_matches_vocabulary: false,
            previous_capture: None,
            ranked_captures: None,
        }
    }

    /// Returns the query with the filter and the hint of a turn.
    pub(crate) const fn with_tests(
        mut self,
        filter: Option<CandidateTest<'q>>,
        hint: Option<CandidateTest<'q>>,
    ) -> Self {
        self.filter = filter;
        self.hint = hint;
        self
    }

    /// Returns the query with the postings that a lexical or hybrid ranking reads.
    ///
    /// The postings have one row for each command phrase literal, in phrase order, followed by
    /// one for each cancel phrase. Build them from the active vocabulary with
    /// [`Vocabulary::build_lexical_index`](crate::Vocabulary::build_lexical_index).
    #[must_use]
    pub const fn with_lexical_index(mut self, lexical: &'q LexicalIndex) -> Self {
        self.lexical = Some(lexical);
        self.lexical_matches_vocabulary = false;
        self
    }

    /// Attaches postings that the handler built and keeps with the vocabulary it parses.
    pub(crate) const fn with_owned_lexical_index(mut self, lexical: &'q LexicalIndex) -> Self {
        self.lexical = Some(lexical);
        self.lexical_matches_vocabulary = true;
        self
    }

    /// Returns the ranking of the turn.
    #[must_use]
    pub const fn ranking(&self) -> Ranking {
        self.ranking
    }

    pub(crate) const fn has_filter(&self) -> bool {
        self.filter.is_some()
    }

    /// Returns whether the filter accepts `candidate`. Without a filter, every candidate does.
    #[must_use]
    pub fn accepts(&self, candidate: &CommandCandidate<'_>) -> bool {
        self.filter.is_none_or(|filter| filter(candidate))
    }

    /// Returns whether the hint prefers `candidate`. Without a hint, no candidate is preferred.
    #[must_use]
    pub fn prefers(&self, candidate: &CommandCandidate<'_>) -> bool {
        self.hint.is_some_and(|hint| hint(candidate))
    }

    /// Returns the postings of the vocabulary, when the turn has them.
    #[must_use]
    pub const fn lexical_index(&self) -> Option<&'q LexicalIndex> {
        self.lexical
    }

    /// Returns postings whose row identity still needs checking against the vocabulary.
    pub(crate) const fn unverified_lexical_index(&self) -> Option<&'q LexicalIndex> {
        if self.lexical_matches_vocabulary {
            None
        } else {
            self.lexical
        }
    }
}

impl Default for TurnQuery<'_> {
    /// Ranks by [`Ranking::semantic`].
    fn default() -> Self {
        Self::new(Ranking::semantic())
    }
}

impl fmt::Debug for TurnQuery<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TurnQuery")
            .field("ranking", &self.ranking)
            .field("filter", &self.filter.is_some())
            .field("hint", &self.hint.is_some())
            .field("lexical", &self.lexical.is_some())
            .finish()
    }
}

/// The firmware side of a [`Conversation`](crate::Conversation): its vocabulary, its
/// catalog of targets, and the calls that act on them.
///
/// The library owns the order of events in a turn and the memory between turns. The
/// handler owns every decision about meaning. `parse` receives the conversation's embedder and
/// the minimum similarity of the turn, and must check the original input, including every
/// argument, before it returns a command. The handler gives each target one distinct
/// [`Target`](Self::Target) identifier and `dispatch` must reject an identifier that the
/// current catalog no longer holds.
pub trait TurnHandler<A> {
    /// The identifier of one target that firmware can act on.
    ///
    /// The firmware assigns identifiers from its own catalog, for example an enum. They are
    /// the only form in which the library keeps targets between turns, so the handler resolves
    /// them back to names.
    type Target: Copy + Eq;
    /// What a successful dispatch returns.
    type Success;
    /// What a failed dispatch returns.
    type Error;

    /// Returns whether all of `input` is a cancel phrase, such as "never mind".
    ///
    /// The conversation asks before it parses, so a cancel phrase wins over a command with the
    /// same text. The default accepts nothing.
    fn cancels(&self, _input: &str) -> bool {
        false
    }

    /// Cleans up the firmware's own state after the user cancelled.
    ///
    /// The conversation calls this once for each input that [`cancels`](Self::cancels) accepts,
    /// after it has already dropped its own pending question. `pending` is that question's action,
    /// or `None` when nothing was pending. Only clean up state that the firmware owns: neither this
    /// method nor the code handling [`TurnOutcome::Cancelled`] should call
    /// [`Conversation::cancel`](crate::Conversation::cancel) or
    /// [`Conversation::forget`](crate::Conversation::forget). The conversation's question is
    /// already gone, and `forget` would also drop the remembered targets that a cancel keeps. The
    /// default does nothing.
    fn on_cancel(&mut self, _pending: Option<A>) {}

    /// Extracts a command from `input`, or returns `None` if it is not one.
    ///
    /// `embedder` is the conversation's embedder, so scoring uses the tokenizer and the settings of
    /// the conversation. `min_similarity` is the lowest score that the conversation accepts, as
    /// [`Conversation::turn`](crate::Conversation::turn) documents. The conversation calls `parse`
    /// only with a finite value in `0.0..=1.0`. `query` says how to rank the phrases of the turn,
    /// and the conversation passes the same one to every call of the turn.
    ///
    /// A parser that understands exact text only acknowledges a match with the score
    /// `1.0`, which every valid minimum accepts, and returns `None` for anything else. A
    /// handwritten handler can delegate declared commands to
    /// [`Vocabulary::parse_turn`](crate::Vocabulary::parse_turn). The command must be
    /// complete: a score never supplies a missing argument.
    ///
    /// # Errors
    ///
    /// Returns the [`SearchError`] of a ranking that cannot run, such as a lexical ranking
    /// without postings. [`check_ranking`](Self::check_ranking) refuses these before the turn
    /// changes anything, so a handler that implements it faithfully never fails here.
    fn parse<'a>(
        &self,
        input: &'a str,
        embedder: &Embedder,
        min_similarity: f32,
        query: &TurnQuery<'_>,
    ) -> Result<Option<Command<'a, A>>, SearchError>;

    /// Checks that `ranking` can run before a turn changes anything.
    ///
    /// [`Conversation::turn`](crate::Conversation::turn) calls it first, so a refused ranking
    /// never cancels a question or clears a memory. The default validates the ranking and accepts
    /// semantic ranking. A handwritten handler that delegates to a vocabulary with command
    /// phrase literals can override this method to accept [`Ranking::word_overlap`] as well.
    /// A handler can accept lexical and hybrid rankings when it holds postings for its active
    /// vocabulary, as [`CommandHandler`](crate::CommandHandler) does with `with_lexical_index`.
    ///
    /// # Errors
    ///
    /// Returns [`SearchError::InvalidWeight`] for a weight that is not a finite number between
    /// 0 and 1, and [`SearchError::MissingLexicalIndex`] for a ranking that needs postings.
    /// Returns [`SearchError::UnsupportedRanking`] when word overlap needs command phrase literals.
    fn check_ranking(&self, ranking: Ranking) -> Result<(), SearchError> {
        check_ranking(ranking, || false, false)
    }

    /// Visits every word that the user can say: in commands, cancel phrases, and device names.
    ///
    /// When the conversation understands a line only after correcting its typing mistakes, it
    /// corrects them toward these words. It then calls [`parse`](Self::parse) several times
    /// in one turn, so `parse` must not change any state. A handwritten handler can delegate
    /// to [`Vocabulary::visit_words`](crate::Vocabulary::visit_words) and
    /// [`TargetLookup::visit_words`](esp_agent_entity_resolution::TargetLookup::visit_words). The default visits
    /// none, which turns the correction off.
    fn visit_words(&self, _visit: &mut dyn FnMut(&str)) {}

    /// Looks up the individual devices that `selector` names.
    ///
    /// For a group such as a room, return [`TargetMatch::Resolved`] with one ID for
    /// each matching device. The conversation uses these IDs as choices for later clarification.
    fn resolve_targets(&self, selector: &str) -> TargetMatch<Self::Target>;

    /// Returns whether `selector` names a target exactly, with no guess at its meaning.
    ///
    /// The conversation asks it to decide whether a line is understood or has typing mistakes
    /// to correct. A handler that resolves descriptions by meaning must answer `false` for
    /// a selector that only the meaning resolves, so that a misspelled name is corrected
    /// first. The default accepts every selector that [`resolve_targets`](Self::resolve_targets)
    /// does not report as [`TargetMatch::Missing`].
    fn names_target(&self, selector: &str) -> bool {
        !matches!(self.resolve_targets(selector), TargetMatch::Missing)
    }

    /// Returns whether the written selector is declared, even when ineligible.
    ///
    /// Spelling correction preserves such a selector and leaves eligibility to
    /// [`resolve_targets`](Self::resolve_targets). The default delegates to
    /// [`names_target`](Self::names_target).
    fn recognizes_target(&self, selector: &str) -> bool {
        self.names_target(selector)
    }

    /// Returns whether the derived patterns of the action are the vocabulary of the handler.
    ///
    /// A [`DraftConversation`](crate::DraftConversation) reads no line with the patterns while
    /// this is `false`, and leaves every command to [`parse`](Self::parse). The default is
    /// `true`, and a [`CommandHandler`](crate::CommandHandler) answers `true` only with the
    /// derived vocabulary.
    fn reads_derived_patterns(&self) -> bool {
        true
    }

    /// Returns whether a command that the patterns of the action read in `line` may run.
    ///
    /// A [`DraftConversation`](crate::DraftConversation) reads commands with the derived
    /// patterns and not with [`parse`](Self::parse), so a handler that restricts commands in
    /// `parse` applies the same rules here. `target` is the selector as written, when the
    /// line has one, and it is also asked about a reply that gives a missing target, the
    /// previous word included. A refused command drops the pending one and is left to `parse`,
    /// and a refused reply leaves its question open. The default accepts every line.
    fn accepts_pattern_command(&self, _line: &str, _target: Option<&str>) -> bool {
        true
    }

    /// Returns whether `selector` can be the target of an unfinished command.
    ///
    /// A [`DraftConversation`](crate::DraftConversation) asks only about a selector that holds
    /// a word which also introduces a value, such as the "to" of "the lamp next to the couch",
    /// when reading that word as a separator gives an invalid value, and about the words
    /// before such a word or before a number. The default delegates to
    /// [`recognizes_target`](Self::recognizes_target).
    fn accepts_draft_target(&self, selector: &str) -> bool {
        self.recognizes_target(selector)
    }

    /// Returns whether `target` can still be offered in a clarification.
    ///
    /// The conversation asks before offering remembered group members, matching a reply, or
    /// acting on the single remembered target of a follow-up such as "turn it off". It drops
    /// any choice for which this returns `false`, and a follow-up to an unavailable target
    /// needs a new one. The default keeps every choice. This does not replace validation in
    /// [`Self::dispatch`].
    fn target_available(&self, _target: Self::Target) -> bool {
        true
    }

    /// Returns whether `reply` is the canonical name of `target`, not an alias.
    ///
    /// The conversation checks canonical names of available choices before calling
    /// [`matches_target`](Self::matches_target). The default reports no canonical name match.
    fn matches_target_name(&self, _target: Self::Target, _reply: &str) -> bool {
        false
    }

    /// Tells whether `reply` picks `target` out of the choices a clarification offered.
    fn matches_target(&self, target: Self::Target, reply: &str) -> bool;

    /// Runs `action` once on all of `targets`.
    ///
    /// # Errors
    ///
    /// Returns the handler's error when the action cannot run. The conversation then remembers
    /// no new targets.
    fn dispatch(
        &mut self,
        action: A,
        targets: &[Self::Target],
    ) -> Result<Self::Success, Self::Error>;
}

/// A command waiting for the user to choose among its possible targets.
#[derive(Debug, Clone)]
pub(crate) struct Pending<A, T> {
    pub(crate) action: A,
    pub(crate) choices: Vec<T>,
}

/// The bounded memory of one conversation.
///
/// Holds at most `max_targets` choices of one pending command and `max_targets` targets
/// of the last successful command. Only identifiers and structured arguments are kept.
#[derive(Debug, Clone)]
pub(crate) struct Context<A, T> {
    pub(crate) max_targets: usize,
    pub(crate) pending: Option<Box<Pending<A, T>>>,
    pub(crate) last: Vec<T>,
}

impl<A, T> Context<A, T> {
    /// Creates an empty context that keeps up to `max_targets` targets per list.
    pub(crate) const fn new(max_targets: usize) -> Self {
        Self {
            max_targets,
            pending: None,
            last: Vec::new(),
        }
    }
}
