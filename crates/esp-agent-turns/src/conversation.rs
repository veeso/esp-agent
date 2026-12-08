//! A conversation: the bounded memory of the turns a firmware runs.

use alloc::boxed::Box;
use alloc::string::String;
use core::fmt;

use esp_agent_model::Embedder;

use crate::commands::trim_vocabulary;
use crate::context::{
    Command, Context, Pending, TargetId, TargetMatch, TargetSelector, TurnHandler, TurnOutcome,
};
use crate::semantic::valid_threshold;
use crate::spelling::Words;

/// A conversation that recognizes commands and remembers their targets across turns.
///
/// A conversation owns an [`Embedder`], which ranks paraphrases of the commands by
/// meaning, and a bounded memory of the turns. `A` is the action type of the
/// [`TurnHandler`] that runs its commands. Build it with [`Conversation::new`], which keeps
/// no memory, or with [`Conversation::builder`] and
/// [`context`](ConversationBuilder::context), then run each line with
/// [`turn`](Self::turn).
///
/// A clone has its own memory: what one clone remembers or forgets does not change the
/// other.
pub struct Conversation<A> {
    embedder: Embedder,
    context: Context<A>,
}

impl<A: fmt::Debug> fmt::Debug for Conversation<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Conversation")
            .field("embedder", &self.embedder)
            .field("context", &self.context)
            .finish()
    }
}

impl<A: Clone> Clone for Conversation<A> {
    fn clone(&self) -> Self {
        Self {
            embedder: self.embedder,
            context: self.context.clone(),
        }
    }
}

/// Configures and builds a [`Conversation`].
///
/// Created by [`Conversation::builder`]. Without [`context`](Self::context) the
/// conversation keeps no memory between turns.
#[derive(Debug, Clone)]
pub struct ConversationBuilder {
    embedder: Embedder,
    max_targets: usize,
}

impl ConversationBuilder {
    /// Enables a memory that keeps up to `max_targets` targets in each list.
    ///
    /// The limit applies to the choices of a pending clarification and to the targets of
    /// the last successful command. Zero disables the memory, which is the default.
    #[must_use]
    pub const fn context(mut self, max_targets: usize) -> Self {
        self.max_targets = max_targets;
        self
    }

    /// Builds the conversation.
    #[must_use]
    pub fn build<A>(self) -> Conversation<A> {
        Conversation {
            embedder: self.embedder,
            context: Context::new(self.max_targets),
        }
    }
}

impl Conversation<()> {
    /// Starts configuring a conversation that ranks commands with `embedder`.
    ///
    /// The action type is chosen by [`build`](ConversationBuilder::build), usually inferred
    /// from the handler of the first [`turn`](Conversation::turn).
    #[must_use]
    pub const fn builder(embedder: Embedder) -> ConversationBuilder {
        ConversationBuilder {
            embedder,
            max_targets: 0,
        }
    }
}

impl<A> Conversation<A> {
    /// Creates a conversation that ranks commands with `embedder` and keeps no memory.
    #[must_use]
    pub const fn new(embedder: Embedder) -> Self {
        Self {
            embedder,
            context: Context::new(0),
        }
    }

    /// Returns the embedder that ranks the commands.
    #[must_use]
    pub const fn embedder(&self) -> &Embedder {
        &self.embedder
    }

    /// Handles one line of conversation and runs the command it holds, if any.
    ///
    /// The conversation first asks the handler whether the input is a [cancel
    /// phrase](TurnHandler::cancels). If it is, the conversation drops any pending
    /// clarification, keeps the remembered targets, passes the dropped action to
    /// [`TurnHandler::on_cancel`], and returns [`TurnOutcome::Cancelled`] without parsing
    /// the input or dispatching anything.
    ///
    /// A line that the conversation does not understand exactly is first corrected toward
    /// the [words](TurnHandler::visit_words) of the handler, with the fewest changed
    /// letters that make it a command, an answer, or a cancel phrase. Two equally close
    /// readings correct nothing, and neither does a `min_similarity` of `1.0`.
    ///
    /// Otherwise the handler's [`parse`](TurnHandler::parse) gets the original input, the
    /// conversation's embedder, and `min_similarity`, the lowest score at which the handler
    /// accepts a command. A score is a cosine similarity, and a command that the input
    /// spells exactly scores `1.0`. The minimum is inclusive and must be finite and within
    /// `0.0..=1.0`. Any other value recognizes no command, so the input is handled as the
    /// answer to a pending question, if there is one. A parsed command supersedes any
    /// pending clarification, but while a clarification is pending the handler is asked for
    /// exact commands only, with a minimum of `1.0`, so that a line which merely resembles
    /// a command is handled as the reply. Its targets then resolve as follows:
    ///
    /// * A resolved, non-empty group is dispatched once, whatever its size.
    /// * An ambiguous match becomes the pending clarification when its choices fit the
    ///   context limit, and the outcome is [`TurnOutcome::Clarify`]. Otherwise the user must
    ///   give a more specific command and the outcome is [`TurnOutcome::NeedTarget`].
    /// * A [`TargetSelector::Previous`] reference resolves only to a single remembered
    ///   target. A remembered group becomes a pending clarification with only the
    ///   [available](TurnHandler::target_available) members, even if only one remains.
    ///   With no remembered target or no available group members the outcome is
    ///   [`TurnOutcome::NeedTarget`].
    ///
    /// Before matching input that parses to no command against a pending clarification, the
    /// conversation drops choices the handler reports as
    /// [unavailable](TurnHandler::target_available). If none remain, it clears the question
    /// and returns [`TurnOutcome::NeedTarget`]. If exactly one choice matches, it runs the
    /// pending command on that target. Otherwise it repeats the remaining choices. With
    /// nothing pending the outcome is [`TurnOutcome::Unrecognized`].
    ///
    /// A successful dispatch replaces the remembered targets, or clears them when the full
    /// target list exceeds the context limit. A failed one keeps the previous memory. With
    /// the memory disabled, explicit commands work and nothing is ever remembered.
    pub fn turn<H>(
        &mut self,
        input: &str,
        min_similarity: f32,
        handler: &mut H,
    ) -> TurnOutcome<H::Success, H::Error>
    where
        H: TurnHandler<A>,
    {
        let corrected = self.correct(input, min_similarity, handler);
        let input = corrected.as_deref().unwrap_or(input);
        if handler.cancels(input) {
            let pending = self.take_pending();
            handler.on_cancel(pending);
            return TurnOutcome::Cancelled;
        }
        // A question is waiting for an answer, so only a line that spells a command whole
        // can replace it. A resemblance such as "no, the floor lamp" is an answer to repeat.
        let minimum = if self.context.pending.is_some() {
            1.0
        } else {
            min_similarity
        };
        let command = if valid_threshold(min_similarity) {
            handler.parse(input, &self.embedder, minimum)
        } else {
            None
        };
        match command {
            Some(command) => self.run_command(command, handler),
            None => self.answer(input, handler),
        }
    }

    /// Returns `input` without its typing mistakes, or `None` if there is nothing to
    /// correct.
    fn correct<H>(&self, input: &str, min_similarity: f32, handler: &H) -> Option<String>
    where
        H: TurnHandler<A>,
    {
        if !valid_threshold(min_similarity)
            || min_similarity >= 1.0
            || self.understands(input, handler)
        {
            return None;
        }
        let mut words = Words::default();
        handler.visit_words(&mut |word| words.add(word));
        let line = trim_vocabulary(input);
        words
            .correct(line, min_similarity, |line| self.understands(line, handler))
            .or_else(|| {
                // A paraphrase is ranked by meaning, but it can still misspell its device.
                let names = |name: &str| handler.resolve_targets(name) != TargetMatch::Missing;
                words.correct_part(line, min_similarity, names)
            })
    }

    /// Tells whether `line` is a cancel phrase, an exact command for a known target, or the
    /// answer to the pending question.
    fn understands<H>(&self, line: &str, handler: &H) -> bool
    where
        H: TurnHandler<A>,
    {
        if handler.cancels(line) {
            return true;
        }
        match handler.parse(line, &self.embedder, 1.0) {
            Some(command) => match command.target {
                TargetSelector::Previous => true,
                TargetSelector::Explicit(name) => {
                    handler.resolve_targets(name) != TargetMatch::Missing
                }
            },
            None => self.context.pending.as_ref().is_some_and(|pending| {
                let mut matching = pending.choices.iter().filter(|&&target| {
                    handler.target_available(target) && handler.matches_target(target, line)
                });
                matching.next().is_some() && matching.next().is_none()
            }),
        }
    }

    /// Drops the pending clarification and returns whether one was pending.
    ///
    /// Drops the question that a [`TurnOutcome::Clarify`] left pending, for example after
    /// a timeout. The remembered targets stay, and no handler is called.
    pub fn cancel(&mut self) -> bool {
        self.take_pending().is_some()
    }

    /// Drops the pending clarification and the remembered targets.
    ///
    /// The memory is left as in a newly built conversation with the same context limit,
    /// and no handler is called.
    pub fn forget(&mut self) {
        self.context.pending = None;
        self.context.last.clear();
    }

    /// Drops the pending clarification and returns its action.
    fn take_pending(&mut self) -> Option<A> {
        self.context.pending.take().map(|pending| pending.action)
    }

    /// Acts on a command that parsed, replacing any pending clarification.
    fn run_command<H>(
        &mut self,
        command: Command<'_, A>,
        handler: &mut H,
    ) -> TurnOutcome<H::Success, H::Error>
    where
        H: TurnHandler<A>,
    {
        self.context.pending = None;
        let matched = match command.target {
            TargetSelector::Explicit(selector) => handler.resolve_targets(selector),
            TargetSelector::Previous => match self.context.last.as_slice() {
                [] => TargetMatch::Missing,
                &[target] => return self.dispatch(command.action, &[target], handler),
                choices => TargetMatch::Ambiguous(
                    choices
                        .iter()
                        .copied()
                        .filter(|&target| handler.target_available(target))
                        .collect(),
                ),
            },
        };
        match matched {
            TargetMatch::Resolved(targets) if !targets.is_empty() => {
                self.dispatch(command.action, &targets, handler)
            }
            TargetMatch::Ambiguous(choices)
                if !choices.is_empty() && choices.len() <= self.context.max_targets =>
            {
                self.context.pending = Some(Box::new(Pending {
                    action: command.action,
                    choices: choices.clone(),
                }));
                TurnOutcome::Clarify(choices)
            }
            TargetMatch::Resolved(_) | TargetMatch::Ambiguous(_) | TargetMatch::Missing => {
                TurnOutcome::NeedTarget
            }
        }
    }

    /// Treats input that is not a command as the user's answer to a pending clarification.
    fn answer<H>(&mut self, input: &str, handler: &mut H) -> TurnOutcome<H::Success, H::Error>
    where
        H: TurnHandler<A>,
    {
        let Some(mut pending) = self.context.pending.take() else {
            return TurnOutcome::Unrecognized;
        };
        pending
            .choices
            .retain(|&target| handler.target_available(target));
        if pending.choices.is_empty() {
            return TurnOutcome::NeedTarget;
        }
        let mut matching = pending
            .choices
            .iter()
            .copied()
            .filter(|target| handler.matches_target(*target, input));
        if let (Some(target), None) = (matching.next(), matching.next()) {
            self.dispatch(pending.action, &[target], handler)
        } else {
            let choices = pending.choices.clone();
            self.context.pending = Some(pending);
            TurnOutcome::Clarify(choices)
        }
    }

    /// Runs `action` on `targets` and remembers them only if it succeeds and they fit.
    fn dispatch<H>(
        &mut self,
        action: A,
        targets: &[TargetId],
        handler: &mut H,
    ) -> TurnOutcome<H::Success, H::Error>
    where
        H: TurnHandler<A>,
    {
        match handler.dispatch(action, targets) {
            Ok(success) => {
                self.context.last.clear();
                if targets.len() <= self.context.max_targets {
                    self.context.last.extend_from_slice(targets);
                }
                TurnOutcome::Executed(success)
            }
            Err(error) => TurnOutcome::Failed(error),
        }
    }
}
