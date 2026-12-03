//! The agent firmware queries with prompts.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::commands::trim_vocabulary;
use crate::context::{
    Command, Context, Pending, TargetId, TargetMatch, TargetSelector, TurnHandler, TurnOutcome,
};
use crate::index::Hit;
use crate::knowledge::Knowledge;
use crate::model::Model;
use crate::retriever::TextHit;
use crate::scratch::Scratch;
use crate::semantic::valid_threshold;
use crate::spelling::Words;

/// The reason an [`Agent`] could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AgentError {
    /// The knowledge store was embedded with a different model than the agent's.
    ///
    /// Vectors of two models are not comparable, so the agent refuses the store instead of
    /// returning meaningless scores.
    ModelMismatch,
}

impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ModelMismatch => {
                f.write_str("the knowledge was embedded with a different model than the agent's")
            }
        }
    }
}

impl core::error::Error for AgentError {}

/// An agent that answers prompts with the texts of a [`Knowledge`] store closest in meaning.
///
/// An agent holds its [`Model`] and borrows a store, so any number of agents can share
/// one store without copying it. Build it with [`Agent::new`], which checks that the store
/// was embedded with the same model, then ask it with [`prompt`](Self::prompt). Hits come
/// back by descending cosine similarity, and equal scores keep their insertion order. A
/// prompt with no known words scores every entry `0.0`, so the hits are the first entries
/// in insertion order.
///
/// Hits borrow the store, not the agent, so they stay valid after the agent is dropped.
///
/// An agent also owns the memory of its conversation, which [`Agent::builder`] enables and
/// [`turn`](Self::turn) uses. The memory makes an agent cloneable only when its payload is,
/// and never `Copy`: a clone has its own independent conversation.
pub struct Agent<'k, T> {
    model: Model,
    knowledge: &'k Knowledge<T>,
    context: Context<T>,
}

impl<T: fmt::Debug> fmt::Debug for Agent<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Agent")
            .field("model", &self.model)
            .field("knowledge", &self.knowledge)
            .field("context", &self.context)
            .finish()
    }
}

impl<T: Clone> Clone for Agent<'_, T> {
    fn clone(&self) -> Self {
        Self {
            model: self.model,
            knowledge: self.knowledge,
            context: self.context.clone(),
        }
    }
}

/// Configures and builds an [`Agent`].
///
/// Created by [`Agent::builder`]. Without [`context`](Self::context) the agent keeps no
/// memory between turns.
pub struct AgentBuilder<'k, T> {
    model: Model,
    knowledge: &'k Knowledge<T>,
    max_targets: usize,
}

impl<T: fmt::Debug> fmt::Debug for AgentBuilder<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentBuilder")
            .field("model", &self.model)
            .field("knowledge", &self.knowledge)
            .field("max_targets", &self.max_targets)
            .finish()
    }
}

impl<'k, T> AgentBuilder<'k, T> {
    /// Enables conversation memory that keeps up to `max_targets` targets in each list.
    ///
    /// The limit applies to the choices of a pending clarification and to the targets of
    /// the last successful command. Zero disables the memory, which is the default.
    #[must_use]
    pub const fn context(mut self, max_targets: usize) -> Self {
        self.max_targets = max_targets;
        self
    }

    /// Builds the agent.
    ///
    /// # Errors
    ///
    /// Returns [`AgentError::ModelMismatch`] when the knowledge was not embedded with the
    /// builder's model, even if it is empty.
    pub fn build(self) -> Result<Agent<'k, T>, AgentError> {
        if self.model.same_as(self.knowledge.embedder().model()) {
            Ok(Agent {
                model: self.model,
                knowledge: self.knowledge,
                context: Context::new(self.max_targets),
            })
        } else {
            Err(AgentError::ModelMismatch)
        }
    }
}

impl<'k, T> Agent<'k, T> {
    /// Creates an agent that answers prompts from `knowledge` and keeps no conversation
    /// memory.
    ///
    /// # Errors
    ///
    /// Returns [`AgentError::ModelMismatch`] when `knowledge` was not embedded with
    /// `model`, even if it is empty. Two models are the same when they come from the
    /// same [`model!`](crate::model!) call.
    pub fn new(model: Model, knowledge: &'k Knowledge<T>) -> Result<Self, AgentError> {
        Self::builder(model, knowledge).build()
    }

    /// Starts configuring an agent that answers prompts from `knowledge`.
    #[must_use]
    pub const fn builder(model: Model, knowledge: &'k Knowledge<T>) -> AgentBuilder<'k, T> {
        AgentBuilder {
            model,
            knowledge,
            max_targets: 0,
        }
    }

    /// Handles one line of conversation and runs the command it holds, if any.
    ///
    /// The agent first asks the handler whether the input is a [cancel
    /// phrase](TurnHandler::cancels). If it is, the agent drops any pending clarification,
    /// keeps the remembered targets, passes the dropped action to
    /// [`TurnHandler::on_cancel`], and returns [`TurnOutcome::Cancelled`] without parsing
    /// the input or dispatching anything.
    ///
    /// A line that the agent does not understand exactly is first corrected toward the
    /// [words](TurnHandler::visit_words) of the handler, with the fewest changed letters that
    /// make it a command, an answer, or a cancel phrase. Two equally close readings correct
    /// nothing, and neither does a `min_similarity` of `1.0`.
    ///
    /// Otherwise the handler's [`parse`](TurnHandler::parse) gets the original input, the
    /// agent's embedder, and `min_similarity`, the lowest score at which the handler
    /// accepts a command. A score is a cosine similarity, and a command that the input spells
    /// exactly scores `1.0`. The minimum is inclusive and must be finite and within `0.0..=1.0`.
    /// Any other value recognizes no command, so the input is handled as the answer to a
    /// pending question, if there is one. A parsed command supersedes any pending
    /// clarification, but while a clarification is pending the handler is asked for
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
    /// Before matching input that parses to no command against a pending clarification,
    /// the agent drops choices the handler reports as [unavailable](TurnHandler::target_available).
    /// If none remain, it clears the question and returns [`TurnOutcome::NeedTarget`]. If
    /// exactly one choice matches, it runs the pending command on that target. Otherwise it
    /// repeats the remaining choices. With nothing pending the outcome is
    /// [`TurnOutcome::Unrecognized`].
    ///
    /// A successful dispatch replaces the remembered targets, or clears them when the full
    /// target list exceeds the context limit. A failed one keeps the previous memory. With
    /// the memory disabled, explicit commands work and nothing is ever remembered.
    ///
    /// The stored texts of the knowledge are not consulted: commands come only from the
    /// handler's vocabulary. [`prompt`](Self::prompt) searches the knowledge.
    pub fn turn<H>(
        &mut self,
        input: &str,
        min_similarity: f32,
        handler: &mut H,
    ) -> TurnOutcome<H::Success, H::Error>
    where
        H: TurnHandler<T>,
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
            handler.parse(input, self.knowledge.embedder(), minimum)
        } else {
            None
        };
        match command {
            Some(command) => self.run_command(command, handler),
            None => self.answer(input, handler),
        }
    }

    /// Returns `input` without its typing mistakes, or `None` if there is nothing to correct.
    fn correct<H>(&self, input: &str, min_similarity: f32, handler: &H) -> Option<String>
    where
        H: TurnHandler<T>,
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
        H: TurnHandler<T>,
    {
        if handler.cancels(line) {
            return true;
        }
        match handler.parse(line, self.knowledge.embedder(), 1.0) {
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
    /// The conversation memory is left as in a newly built agent with the same context
    /// limit, and no handler is called.
    pub fn forget(&mut self) {
        self.context.pending = None;
        self.context.last.clear();
    }

    /// Drops the pending clarification and returns its action.
    fn take_pending(&mut self) -> Option<T> {
        self.context.pending.take().map(|pending| pending.action)
    }

    /// Acts on a command that parsed, replacing any pending clarification.
    fn run_command<H>(
        &mut self,
        command: Command<'_, T>,
        handler: &mut H,
    ) -> TurnOutcome<H::Success, H::Error>
    where
        H: TurnHandler<T>,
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
        H: TurnHandler<T>,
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
        action: T,
        targets: &[TargetId],
        handler: &mut H,
    ) -> TurnOutcome<H::Success, H::Error>
    where
        H: TurnHandler<T>,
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

    /// Returns the `k` stored texts closest to `prompt`, best first.
    ///
    /// The prompt is embedded with the store's embedder, so it uses the settings that built
    /// the stored vectors. Fewer than `k` hits come back when fewer texts are stored, and
    /// none when `k` is zero.
    #[must_use]
    pub fn prompt(&self, prompt: &str, k: usize) -> Vec<TextHit<'k, T>> {
        self.knowledge.retriever().search(prompt, k)
    }

    /// Replaces the contents of `hits` with the `k` stored texts closest to `prompt`, best
    /// first.
    ///
    /// Like [`prompt`](Self::prompt), but embeds the prompt in the buffers of `scratch` and
    /// fills a vector you keep. With a warm `scratch` and a `hits` that has room for `k`
    /// hits, the call is allocation-free. One `scratch` can serve agents of different
    /// dimensions. Pass a hit's [`index`](Hit::index) to [`Knowledge::text`] to borrow the
    /// original text.
    pub fn prompt_with(
        &self,
        prompt: &str,
        k: usize,
        scratch: &mut Scratch,
        hits: &mut Vec<Hit<'k, T>>,
    ) {
        self.knowledge
            .retriever()
            .search_with(prompt, k, scratch, hits);
    }

    /// Returns the model the agent was built with.
    #[must_use]
    pub const fn model(&self) -> &Model {
        &self.model
    }

    /// Returns the store the agent answers from.
    #[must_use]
    pub const fn knowledge(&self) -> &'k Knowledge<T> {
        self.knowledge
    }
}
