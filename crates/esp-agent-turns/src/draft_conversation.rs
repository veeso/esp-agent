//! A conversation that completes typed command drafts across turns.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use core::fmt;
use core::marker::PhantomData;

use esp_agent_entity_resolution::TargetMatch;
use esp_agent_model::Embedder;
use esp_agent_ranking::{Predicate, Query};

use crate::commands::{selector, trim_sentence, trim_vocabulary};
use crate::context::{TargetSelector, TurnHandler, TurnQuery};
use crate::conversation::{Previous, correct, matching_choice, previous_targets, with_turn_query};
use crate::drafts::{
    Budget, Candidate, Catalog, DraftCommands, DraftError, DraftLimits, Ending, Rejection, Scan,
    arguments, conflicting_target, conflicting_value, endings, name_fields, next_missing,
    refuses_correction, removes_negation, scan,
};
use crate::semantic::{CommandCandidate, valid_threshold};
use crate::spelling::offset;

/// The result of one [`DraftConversation::turn`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftTurnOutcome<Success, Error, Target, Field> {
    /// The handler ran the action and returned this result.
    Executed(Success),
    /// The handler ran the action and it failed. The last successful targets stay remembered.
    Failed(Error),
    /// The user must choose one of these targets, and the next turn can answer.
    Clarify(Vec<Target>),
    /// The user must give a complete command naming a more specific target.
    NeedTarget,
    /// The command waits for this value, and the next turn can give it.
    NeedField(Field),
    /// The command or the answer was refused and nothing ran. An answer that was refused
    /// leaves its question pending.
    Rejected(Rejection<Field>),
    /// The text is neither a command nor an answer to a pending question.
    Unrecognized,
    /// The user cancelled. Any pending question is already dropped and the remembered
    /// targets stay.
    Cancelled,
}

/// What a turn of a [`DraftConversation`] returns for the handler `H` of the action `A`.
type Turned<A, H> = Result<
    DraftTurnOutcome<
        <H as TurnHandler<A>>::Success,
        <H as TurnHandler<A>>::Error,
        <H as TurnHandler<A>>::Target,
        <A as DraftCommands>::Field,
    >,
    DraftError,
>;

/// Configures and builds a [`DraftConversation`].
///
/// Created by [`ConversationBuilder::drafts`](crate::ConversationBuilder::drafts).
#[derive(Debug, Clone)]
pub struct DraftBuilder {
    pub(crate) embedder: Embedder,
    pub(crate) max_targets: usize,
    pub(crate) limits: DraftLimits,
}

impl DraftBuilder {
    /// Builds the conversation.
    #[must_use]
    pub fn build<A: DraftCommands, T>(self) -> DraftConversation<A, T> {
        DraftConversation {
            embedder: self.embedder,
            limits: self.limits,
            max_targets: self.max_targets,
            pending: None,
            last: Vec::new(),
        }
    }
}

/// The command that waits: all of it, or the arguments it has so far.
enum Request<A: DraftCommands> {
    Complete(A),
    Partial(A::Pending),
}

/// The targets of a command that waits.
enum Targets<T> {
    /// The command named none.
    Missing,
    /// The user must choose one of these.
    Choices(Vec<T>),
    /// The command runs on these, and waits for a value.
    Resolved(Vec<T>),
}

/// The catalog of a handler, as the reading of a line asks it.
struct HandlerCatalog<'h, A, H>(&'h H, PhantomData<fn() -> A>);

impl<A, H: TurnHandler<A>> Catalog for HandlerCatalog<'_, A, H> {
    fn names(&self, selector: &str) -> bool {
        self.0.names_target(selector)
    }

    fn accepts(&self, selector: &str) -> bool {
        self.0.accepts_draft_target(selector)
    }
}

struct Pending<A: DraftCommands, T> {
    request: Request<A>,
    targets: Targets<T>,
}

/// A conversation that also asks for the values that a command misses.
///
/// Build it with [`ConversationBuilder::drafts`](crate::ConversationBuilder::drafts). Like a
/// [`Conversation`](crate::Conversation) it remembers the targets of the last successful
/// command and asks which target the user means. It also keeps one unfinished command, whose
/// typed values and target IDs it owns, so it never borrows an earlier line. It asks for the
/// target first and then for one value at a time.
///
/// It keeps no clock: firmware calls [`cancel`](Self::cancel) when a question expires and
/// [`forget`](Self::forget) when a session ends, and its handler checks permissions and device
/// state before it acts.
pub struct DraftConversation<A: DraftCommands, T> {
    embedder: Embedder,
    limits: DraftLimits,
    max_targets: usize,
    pending: Option<Pending<A, T>>,
    last: Vec<T>,
}

impl<A: DraftCommands, T: fmt::Debug> fmt::Debug for DraftConversation<A, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DraftConversation")
            .field("embedder", &self.embedder)
            .field("limits", &self.limits)
            .field("max_targets", &self.max_targets)
            .field("last", &self.last)
            .finish_non_exhaustive()
    }
}

impl<A: DraftCommands, T> DraftConversation<A, T> {
    /// Returns the embedder that ranks the commands.
    #[must_use]
    pub const fn embedder(&self) -> &Embedder {
        &self.embedder
    }

    /// Returns the targets of the command that waits for a value.
    ///
    /// It is empty while nothing waits and while the targets are not yet chosen.
    #[must_use]
    pub fn pending_targets(&self) -> &[T] {
        match &self.pending {
            Some(Pending {
                targets: Targets::Resolved(targets),
                ..
            }) => targets,
            _ => &[],
        }
    }

    /// Returns the value that the pending command asks for, if it waits for one.
    ///
    /// It is `None` while nothing waits and while the user chooses between targets.
    #[must_use]
    pub fn pending_field(&self) -> Option<A::Field> {
        let pending = self.pending.as_ref()?;
        match (&pending.targets, &pending.request) {
            (Targets::Missing, _) => Some(A::TARGET),
            (Targets::Resolved(_), Request::Partial(args)) => {
                next_missing::<A>(args).map(|field| A::field(A::action(args), field))
            }
            _ => None,
        }
    }

    /// Drops the pending command and returns whether one was pending.
    ///
    /// Call it when a question expires. The remembered targets stay, and no handler is called.
    pub fn cancel(&mut self) -> bool {
        self.pending.take().is_some()
    }

    /// Drops the pending command and the remembered targets, and calls no handler.
    pub fn forget(&mut self) {
        self.pending = None;
        self.last.clear();
    }
}

impl<A, T> DraftConversation<A, T>
where
    A: DraftCommands,
    T: Copy + Eq,
{
    /// Handles one line of conversation and runs the command that it completes, if any.
    ///
    /// The arguments are those of [`Conversation::turn`](crate::Conversation::turn). A line is
    /// read in this order:
    ///
    /// 1. A [cancel phrase](TurnHandler::cancels) drops the pending command.
    /// 2. A command spelled with the patterns of `A`, complete or unfinished, replaces the
    ///    pending command, even if the filter of the query refuses it. An unfinished one is
    ///    kept and its first missing value asked for.
    ///    A line that is recognizably a command and must not run is
    ///    [`DraftTurnOutcome::Rejected`], and no weaker match is tried. One that
    ///    [`accepts_pattern_command`](TurnHandler::accepts_pattern_command) refuses also drops
    ///    the pending command, and only `parse` can still read it. While the user chooses a
    ///    target, a line that picks one is the answer, unless it spells a complete command.
    /// 3. A valid answer fills the value that the pending command asks for. If the handler
    ///    [reads another vocabulary](TurnHandler::reads_derived_patterns), an exact command of
    ///    [`parse`](TurnHandler::parse) replaces the pending command first.
    /// 4. The handler's [`parse`](TurnHandler::parse) reads other complete commands, such as
    ///    paraphrases. While the user chooses a target it gets exact commands only.
    /// 5. Anything else answers the pending question.
    ///
    /// The targets of a command are checked with [`TurnHandler::target_available`] again
    /// before a kept command runs, and only a successful dispatch changes the remembered
    /// targets.
    ///
    /// # Errors
    ///
    /// Returns a [`DraftError`] for a ranking that cannot run, a line over a limit, an
    /// unfinished command with more targets than the context keeps, or a failed memory
    /// reservation of kept state or returned targets. Nothing was dispatched.
    ///
    /// Typing correction and ranking by meaning allocate temporary buffers that the input
    /// limit and the vocabulary bound, and exhausting memory there aborts, as in
    /// [`Conversation::turn`](crate::Conversation::turn). The field conversions, lookups, and
    /// dispatch of the firmware must bound their own data and allocations.
    pub fn turn<F, H, Hd>(
        &mut self,
        query: Query<'_, CommandCandidate<'static>, F, H, CommandCandidate<'static>>,
        min_similarity: f32,
        handler: &mut Hd,
    ) -> Turned<A, Hd>
    where
        F: for<'c> Predicate<CommandCandidate<'c>>,
        H: for<'c> Predicate<CommandCandidate<'c>>,
        Hd: TurnHandler<A, Target = T>,
    {
        handler.check_ranking(query.ranking())?;
        let outcome = with_turn_query(query, |input, turn_query| {
            self.run_turn(input, min_similarity, turn_query, handler)
        });
        // A line too large to read may have been a new command, so the old one is dropped.
        if matches!(
            outcome,
            Err(DraftError::InputLimit | DraftError::FieldLimit | DraftError::WorkLimit)
        ) {
            self.pending = None;
        }
        outcome
    }

    fn run_turn<Hd>(
        &mut self,
        input: &str,
        min_similarity: f32,
        query: &TurnQuery<'_>,
        handler: &mut Hd,
    ) -> Turned<A, Hd>
    where
        Hd: TurnHandler<A, Target = T>,
    {
        let budget = Budget::new(input, &self.limits)?;
        // The line as written is read first, so that the retries of its spelling correction
        // only spend the steps that are left.
        let written = self.read(input, handler, &budget)?;
        let corrected = self.correct(input, &written, min_similarity, query, handler, &budget)?;
        let fresh;
        let (input, scanned, budget) = match &corrected {
            Some(line) => {
                fresh = Budget::new(line, &self.limits)?;
                (line.as_str(), self.read(line, handler, &fresh)?, &fresh)
            }
            None => (input, written, &budget),
        };
        if handler.cancels(input) {
            let action = match self.pending.take() {
                Some(Pending {
                    request: Request::Complete(action),
                    ..
                }) => Some(action),
                _ => None,
            };
            handler.on_cancel(action);
            return Ok(DraftTurnOutcome::Cancelled);
        }
        if !valid_threshold(min_similarity) {
            return self.answer(input, handler, budget);
        }
        match scanned {
            Scan::Complete(candidate) => return self.accept(&candidate, true, handler),
            Scan::Incomplete(candidate) => {
                // The line replaces the old question even if the filter refuses it.
                self.pending = None;
                if accepted_by_filter::<A>(trim_sentence(input), &candidate, query)? {
                    return self.accept(&candidate, false, handler);
                }
            }
            Scan::Rejected(rejection) => {
                self.pending = None;
                return Ok(DraftTurnOutcome::Rejected(name_fields::<A>(rejection)));
            }
            Scan::Denied => {
                self.pending = None;
                return Ok(DraftTurnOutcome::Rejected(Rejection::Conflicting));
            }
            Scan::HandlerOnly => self.pending = None,
            Scan::Unrecognized => {}
        }
        // A value that answers the pending question is never read as a paraphrase. The derived
        // patterns were read above, but only `parse` knows the exact commands of another
        // vocabulary.
        let is_value = self.is_value(input);
        if !is_value || !handler.reads_derived_patterns() {
            let minimum = match &self.pending {
                Some(Pending {
                    targets: Targets::Choices(_) | Targets::Missing,
                    ..
                }) => 1.0,
                _ if is_value => 1.0,
                _ => min_similarity,
            };
            let captures = Cell::new(0);
            let mut query = *query;
            query.ranked_captures = Some(&captures);
            if let Some(command) = handler.parse(input, &self.embedder, minimum, &query)? {
                // The limit bounds the derived patterns, however the line matched them.
                if handler.reads_derived_patterns() && captures.get() > self.limits.max_fields {
                    return Err(DraftError::FieldLimit);
                }
                self.pending = None;
                let request = Request::Complete(command.action);
                return self.select(request, Some(command.target), handler);
            }
        }
        self.answer(input, handler, budget)
    }

    /// Reads `line` with the command patterns, asking `handler` about names that hold a
    /// separator.
    fn read<'a, Hd>(
        &self,
        line: &'a str,
        handler: &Hd,
        budget: &Budget,
    ) -> Result<Scan<'a>, DraftError>
    where
        Hd: TurnHandler<A, Target = T>,
    {
        if !handler.reads_derived_patterns() {
            return Ok(Scan::Unrecognized);
        }
        let catalog = HandlerCatalog(handler, PhantomData);
        Ok(match scan::<A>(line, &self.limits, budget, &catalog)? {
            // An alias that only answers the question can hold the words of a pattern.
            Scan::Incomplete(_) | Scan::Rejected(_) | Scan::Denied
                if self.picks_choice(line, handler) =>
            {
                Scan::Unrecognized
            }
            // So can a text value, as in "my turn not yours".
            Scan::Denied if self.is_value(line) => Scan::Unrecognized,
            Scan::Denied => Scan::Rejected(Rejection::Conflicting),
            Scan::Complete(candidate) | Scan::Incomplete(candidate)
                if !handler.accepts_pattern_command(line, candidate.target) =>
            {
                Scan::HandlerOnly
            }
            scanned => scanned,
        })
    }

    /// Returns `input` without its typing mistakes, or `None` if there is nothing to
    /// correct. `written` is what `input` itself holds, and a denial or a second clause that
    /// it was refused for is never corrected away. Neither is a negation in any other line.
    fn correct<Hd>(
        &self,
        input: &str,
        written: &Scan<'_>,
        min_similarity: f32,
        query: &TurnQuery<'_>,
        handler: &Hd,
        budget: &Budget,
    ) -> Result<Option<String>, DraftError>
    where
        Hd: TurnHandler<A, Target = T>,
    {
        if let Scan::Rejected(rejection) = *written
            && refuses_correction::<A>(input, rejection, budget)
        {
            return Ok(None);
        }
        let corrected = correct(
            input,
            min_similarity,
            query,
            handler,
            |line, accepts| {
                if handler.cancels(line) {
                    return Ok(accepts(None));
                }
                // The first probe is the line as written, which was read already.
                let corrected;
                let scanned = if core::ptr::eq(line, input) {
                    written
                } else {
                    corrected = self.read(line, handler, budget)?;
                    &corrected
                };
                Ok::<_, DraftError>(match scanned {
                    Scan::Complete(candidate) | Scan::Incomplete(candidate) => {
                        accepts(candidate.target.map(|name| {
                            let target = selector(name, A::PREVIOUS);
                            if target == TargetSelector::Previous
                                && let Some(capture) = query.previous_capture
                            {
                                capture.set(offset(line, name).map(|start| (start, name.len())));
                            }
                            target
                        }))
                    }
                    Scan::Rejected(_) | Scan::Denied => false,
                    Scan::HandlerOnly | Scan::Unrecognized => {
                        match handler.parse(line, &self.embedder, 1.0, query)? {
                            Some(command) => accepts(Some(command.target)),
                            None => self.answers(line, handler) && accepts(None),
                        }
                    }
                })
            },
            |line, visit| match self.read(line, handler, budget) {
                Ok(Scan::Complete(candidate) | Scan::Incomplete(candidate)) => {
                    if let Some(name) = candidate.target {
                        visit(selector(name, A::PREVIOUS));
                    }
                    true
                }
                Ok(Scan::HandlerOnly | Scan::Unrecognized) => {
                    match handler.parse(line, &self.embedder, 1.0, query) {
                        Ok(Some(command)) => {
                            visit(command.target);
                            true
                        }
                        _ => false,
                    }
                }
                _ => false,
            },
        )?;
        // A search that ran out of steps may have missed a second reading of the line.
        if budget.exhausted() {
            return Err(DraftError::WorkLimit);
        }
        // The answer "not tub" is no misspelled "hot tub".
        Ok(corrected.filter(|line| !removes_negation(input, line)))
    }

    /// Tells whether `line` picks one of the targets that the pending question offers.
    fn picks_choice<Hd>(&self, line: &str, handler: &Hd) -> bool
    where
        Hd: TurnHandler<A, Target = T>,
    {
        let Some(Pending {
            targets: Targets::Choices(choices),
            ..
        }) = &self.pending
        else {
            return false;
        };
        let available = choices
            .iter()
            .copied()
            .filter(|&target| handler.target_available(target));
        matching_choice(available, line, handler).is_some()
    }

    /// Tells whether `line` answers the pending question.
    fn answers<Hd>(&self, line: &str, handler: &Hd) -> bool
    where
        Hd: TurnHandler<A, Target = T>,
    {
        match &self.pending {
            Some(Pending {
                targets: Targets::Choices(_),
                ..
            }) => self.picks_choice(line, handler),
            Some(Pending {
                targets: Targets::Missing,
                ..
            }) => handler.recognizes_target(trim_vocabulary(line)),
            _ => self.is_value(line),
        }
    }

    /// Tells whether `line` is a valid value for the field that the pending command asks for,
    /// even if the patterns read more than one value in it.
    fn is_value(&self, line: &str) -> bool {
        let Some(Pending {
            request: Request::Partial(args),
            targets: Targets::Resolved(_),
        }) = &self.pending
        else {
            return false;
        };
        next_missing::<A>(args).is_some_and(|field| {
            reply_values::<A>(A::action(args), field, line)
                .next()
                .is_some()
        })
    }

    /// Replaces the pending command with one that the patterns spelled.
    fn accept<Hd>(
        &mut self,
        candidate: &Candidate<'_>,
        complete: bool,
        handler: &mut Hd,
    ) -> Turned<A, Hd>
    where
        Hd: TurnHandler<A, Target = T>,
    {
        self.pending = None;
        let args = match arguments::<A>(candidate) {
            Ok(args) => args,
            Err(rejection) => return Ok(DraftTurnOutcome::Rejected(rejection)),
        };
        let request = if complete {
            let Some(action) = A::finish(args) else {
                return Ok(DraftTurnOutcome::Unrecognized);
            };
            Request::Complete(action)
        } else {
            Request::Partial(args)
        };
        let target = candidate.target.map(|name| selector(name, A::PREVIOUS));
        self.select(request, target, handler)
    }

    /// Finds the targets of a new command.
    fn select<Hd>(
        &mut self,
        request: Request<A>,
        target: Option<TargetSelector<'_>>,
        handler: &mut Hd,
    ) -> Turned<A, Hd>
    where
        Hd: TurnHandler<A, Target = T>,
    {
        let matched = match target {
            None => {
                if self.max_targets == 0 {
                    return Err(DraftError::StateLimit);
                }
                self.pending = Some(Pending {
                    request,
                    targets: Targets::Missing,
                });
                return Ok(DraftTurnOutcome::NeedField(A::TARGET));
            }
            Some(TargetSelector::Explicit(name)) => handler.resolve_targets(name),
            Some(TargetSelector::Previous) => match previous_targets(&self.last, handler) {
                Previous::Nothing => return Ok(DraftTurnOutcome::NeedTarget),
                Previous::One(target) => TargetMatch::Resolved(copy(&[target])?),
                Previous::Several(choices) => {
                    let mut available = copy(choices)?;
                    available.retain(|&target| handler.target_available(target));
                    TargetMatch::Ambiguous(available)
                }
            },
        };
        self.assign(request, matched, handler)
    }

    /// Runs, asks about, or refuses a command according to what its selector matched.
    fn assign<Hd>(
        &mut self,
        request: Request<A>,
        matched: TargetMatch<T>,
        handler: &mut Hd,
    ) -> Turned<A, Hd>
    where
        Hd: TurnHandler<A, Target = T>,
    {
        match matched {
            TargetMatch::Resolved(targets) if !targets.is_empty() => {
                self.advance(request, targets, handler)
            }
            TargetMatch::Ambiguous(choices) if !choices.is_empty() => {
                if choices.len() > self.max_targets {
                    return match request {
                        Request::Complete(_) => Ok(DraftTurnOutcome::NeedTarget),
                        Request::Partial(_) => Err(DraftError::StateLimit),
                    };
                }
                let shown = copy(&choices)?;
                self.pending = Some(Pending {
                    request,
                    targets: Targets::Choices(choices),
                });
                Ok(DraftTurnOutcome::Clarify(shown))
            }
            _ => Ok(DraftTurnOutcome::NeedTarget),
        }
    }

    /// Runs a command whose targets are known, or asks for its next value.
    fn advance<Hd>(
        &mut self,
        request: Request<A>,
        targets: Vec<T>,
        handler: &mut Hd,
    ) -> Turned<A, Hd>
    where
        Hd: TurnHandler<A, Target = T>,
    {
        let action = match request {
            Request::Complete(action) => action,
            Request::Partial(args) => {
                if let Some(field) = next_missing::<A>(&args) {
                    if targets.len() > self.max_targets {
                        return Err(DraftError::StateLimit);
                    }
                    let field = A::field(A::action(&args), field);
                    self.pending = Some(Pending {
                        request: Request::Partial(args),
                        targets: Targets::Resolved(targets),
                    });
                    return Ok(DraftTurnOutcome::NeedField(field));
                }
                let Some(action) = A::finish(args) else {
                    return Ok(DraftTurnOutcome::Unrecognized);
                };
                action
            }
        };
        self.dispatch(action, &targets, handler)
    }

    /// Treats input that is not a command as the user's answer to the pending question.
    fn answer<Hd>(&mut self, input: &str, handler: &mut Hd, budget: &Budget) -> Turned<A, Hd>
    where
        Hd: TurnHandler<A, Target = T>,
    {
        let Some(Pending { request, targets }) = self.pending.take() else {
            return Ok(DraftTurnOutcome::Unrecognized);
        };
        match targets {
            Targets::Choices(mut choices) => {
                choices.retain(|&target| handler.target_available(target));
                if choices.is_empty() {
                    return Ok(DraftTurnOutcome::NeedTarget);
                }
                if let Some(target) = matching_choice(choices.iter().copied(), input, handler) {
                    choices.retain(|&choice| choice == target);
                    return self.advance(request, choices, handler);
                }
                let shown = copy(&choices);
                self.pending = Some(Pending {
                    request,
                    targets: Targets::Choices(choices),
                });
                Ok(DraftTurnOutcome::Clarify(shown?))
            }
            Targets::Missing => {
                let name = trim_vocabulary(input);
                let accepted = handler.accepts_pattern_command(input, Some(name));
                let target = selector(name, A::PREVIOUS);
                if accepted && target == TargetSelector::Previous {
                    return self.select(request, Some(target), handler);
                }
                let action = match &request {
                    Request::Complete(_) => None,
                    Request::Partial(args) => Some(A::action(args)),
                };
                let catalog = HandlerCatalog(&*handler, PhantomData);
                let refused = !accepted || conflicting_target::<A>(name, action, &catalog, budget);
                if budget.exhausted() {
                    return Err(DraftError::WorkLimit);
                }
                let matched = if refused {
                    TargetMatch::Missing
                } else {
                    handler.resolve_targets(name)
                };
                if matched == TargetMatch::Missing {
                    self.pending = Some(Pending {
                        request,
                        targets: Targets::Missing,
                    });
                    return Ok(DraftTurnOutcome::Rejected(Rejection::InvalidField(
                        A::TARGET,
                    )));
                }
                self.assign(request, matched, handler)
            }
            Targets::Resolved(targets) => {
                if !targets
                    .iter()
                    .all(|&target| handler.target_available(target))
                {
                    return Ok(DraftTurnOutcome::NeedTarget);
                }
                let mut args = match request {
                    Request::Partial(args) => args,
                    complete @ Request::Complete(_) => {
                        return self.advance(complete, targets, handler);
                    }
                };
                let Some(field) = next_missing::<A>(&args) else {
                    return self.advance(Request::Partial(args), targets, handler);
                };
                let filled = reply_value::<A>(A::action(&args), field, input)
                    .filter(|value| !conflicting_value::<A>(value, budget))
                    .is_some_and(|value| A::set(&mut args, field, value));
                if budget.exhausted() {
                    return Err(DraftError::WorkLimit);
                }
                if filled {
                    return self.advance(Request::Partial(args), targets, handler);
                }
                let field = A::field(A::action(&args), field);
                self.pending = Some(Pending {
                    request: Request::Partial(args),
                    targets: Targets::Resolved(targets),
                });
                Ok(DraftTurnOutcome::Rejected(Rejection::InvalidField(field)))
            }
        }
    }

    /// Runs `action` on `targets` and remembers them only if it succeeds and they fit.
    fn dispatch<Hd>(&mut self, action: A, targets: &[T], handler: &mut Hd) -> Turned<A, Hd>
    where
        Hd: TurnHandler<A, Target = T>,
    {
        if !targets
            .iter()
            .all(|&target| handler.target_available(target))
        {
            return Ok(DraftTurnOutcome::NeedTarget);
        }
        let fits = targets.len() <= self.max_targets;
        // Reserved before the dispatch, so that a command never runs and then fails.
        if fits {
            self.last
                .try_reserve(targets.len().saturating_sub(self.last.len()))
                .map_err(|_| DraftError::OutOfMemory)?;
        }
        Ok(match handler.dispatch(action, targets) {
            Ok(success) => {
                self.last.clear();
                if fits {
                    self.last.extend_from_slice(targets);
                }
                DraftTurnOutcome::Executed(success)
            }
            Err(error) => DraftTurnOutcome::Failed(error),
        })
    }
}

/// Copies a list of targets, reserving its memory fallibly.
fn copy<T: Copy>(targets: &[T]) -> Result<Vec<T>, DraftError> {
    let mut copy = Vec::new();
    copy.try_reserve_exact(targets.len())
        .map_err(|_| DraftError::OutOfMemory)?;
    copy.extend_from_slice(targets);
    Ok(copy)
}

/// Reads an answer as the value of a field, or returns `None` if the patterns prefer two
/// different values equally, as "{name}" and "{name} please" do for "attic please".
fn reply_value<A: DraftCommands>(action: usize, field: usize, reply: &str) -> Option<&str> {
    let (preferred, _) =
        reply_values::<A>(action, field, reply).min_by_key(|&(ending, _)| ending)?;
    let mut values = reply_values::<A>(action, field, reply)
        .filter(|&(ending, _)| ending == preferred)
        .map(|(_, value)| value);
    let value = values.next()?;
    values.all(|other| other == value).then_some(value)
}

/// The valid value that each pattern reads in an answer, without what it writes after it.
///
/// A field whose patterns all need a unit needs one of them.
fn reply_values<A: DraftCommands>(
    action: usize,
    field: usize,
    reply: &str,
) -> impl Iterator<Item = (Ending, &str)> {
    let reply = trim_sentence(reply);
    A::PHRASES
        .iter()
        .filter(move |spec| spec.action == action)
        .filter_map(move |spec| Some((spec, spec.slots.iter().position(|&slot| slot == field)?)))
        .filter_map(move |(spec, capture)| {
            endings(reply, spec, capture)
                .filter(|&(_, value)| A::accepts_action(action, field, value))
                .min_by_key(|&(ending, _)| ending)
        })
}

/// Asks the filter of the turn about an unfinished command of `line`.
fn accepted_by_filter<A: DraftCommands>(
    line: &str,
    candidate: &Candidate<'_>,
    query: &TurnQuery<'_>,
) -> Result<bool, DraftError> {
    if !query.has_filter() {
        return Ok(true);
    }
    let spec = A::PHRASES[candidate.phrase];
    let push = |text: &mut String, word: &str| {
        text.try_reserve(word.len() + 1)
            .map_err(|_| DraftError::OutOfMemory)?;
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(word);
        Ok::<_, DraftError>(())
    };
    let mut phrase = String::new();
    for literal in spec.literals {
        for word in literal.split_whitespace() {
            push(&mut phrase, word)?;
        }
    }
    let mut intent = String::new();
    let values = candidate.fields.iter().chain([&candidate.target]);
    for word in line.split_whitespace() {
        let start = offset(line, word).unwrap_or_default();
        let in_value = values.clone().flatten().any(|value| {
            offset(line, value).is_some_and(|from| (from..from + value.len()).contains(&start))
        });
        if !in_value {
            push(&mut intent, word)?;
        }
    }
    let has_target = spec.slots.contains(&crate::semantic::TARGET_SLOT);
    Ok(query.accepts(&CommandCandidate::new(&intent, &phrase, has_target)))
}
