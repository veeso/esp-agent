//! Typed command drafts: bounded recognition of the complete and unfinished commands that the
//! derived patterns spell.

use core::cell::Cell;
use core::fmt;
use core::marker::PhantomData;
use core::str::SplitWhitespace;

use esp_agent_patterns::MAX_CAPTURES;
use esp_agent_ranking::SearchError;

use crate::commands::{CaptureMatch, TurnCommands, selector, split, trim_sentence};
use crate::context::{Command, TargetSelector};
use crate::semantic::{PhraseSpec, TARGET_SLOT};
use crate::spelling::{has_selector, offset};

/// The bounds that reading and keeping a command draft must stay within.
///
/// The default allows 256 input bytes, eight captures, and 4096 matching steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DraftLimits {
    /// The most bytes of one line, counted before it is trimmed.
    pub max_input_bytes: usize,
    /// The most captures, the target included, of a pattern that applies to a line.
    pub max_fields: usize,
    /// The most pattern matching steps spent on one line: each phrase, delimiter search, and
    /// candidate command counts as one, also in the clauses of a target or a text value.
    ///
    /// A turn that looks for typing mistakes tries its corrections with the steps that the
    /// line as written leaves, and reads the corrected line with a budget of its own. Running
    /// out of them returns [`DraftError::WorkLimit`].
    pub max_steps: usize,
}

impl Default for DraftLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 256,
            max_fields: MAX_CAPTURES,
            max_steps: 4096,
        }
    }
}

/// Why a line could not be read or a request could not be kept. Nothing was dispatched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DraftError {
    /// The line is longer than [`DraftLimits::max_input_bytes`].
    InputLimit,
    /// A pattern that applies to the line has more captures than [`DraftLimits::max_fields`].
    FieldLimit,
    /// Matching the line needs more than [`DraftLimits::max_steps`] steps.
    WorkLimit,
    /// An unfinished request needs more targets than the conversation is allowed to keep.
    StateLimit,
    /// A memory reservation failed.
    OutOfMemory,
    /// The ranking of the turn cannot run.
    Search(SearchError),
}

impl fmt::Display for DraftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputLimit => f.write_str("the line is longer than the input limit"),
            Self::FieldLimit => f.write_str("the command has more captures than the field limit"),
            Self::WorkLimit => f.write_str("matching the line exceeds the work limit"),
            Self::StateLimit => {
                f.write_str("the request needs more targets than the context keeps")
            }
            Self::OutOfMemory => f.write_str("out of memory"),
            Self::Search(error) => write!(f, "{error}"),
        }
    }
}

impl core::error::Error for DraftError {}

impl From<SearchError> for DraftError {
    fn from(error: SearchError) -> Self {
        Self::Search(error)
    }
}

/// Why a recognized command or a value was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection<F> {
    /// The line spells more than one command.
    Ambiguous,
    /// The line denies the command, repeats a value, or joins another clause to it.
    Conflicting,
    /// The text is not a value of the field.
    InvalidField(F),
    /// The command of the draft has no such field.
    UnexpectedField(F),
    /// The field already holds a value.
    FilledField(F),
    /// The command cannot be completed without this field.
    MissingField(F),
}

/// What a line holds, as [`TurnCommands`] patterns read it without dispatching anything.
#[derive(Debug)]
pub enum ParseOutcome<'a, A, D, F> {
    /// The line spells one command with all its values.
    Complete(Command<'a, A>),
    /// The line spells the start of one command, whose missing values the draft collects.
    Incomplete(D),
    /// The line is recognizably a command and must not run.
    Rejected(Rejection<F>),
    /// The line is not a command of the patterns.
    Unrecognized,
}

/// An action enum whose unfinished commands can be read and completed.
///
/// Derive it with `#[derive(TurnCommands)]` and `#[commands(drafts)]`, which also emits the
/// field enum, the draft alias, and `parse_draft` on the enum.
pub trait DraftCommands: TurnCommands {
    /// The identifier of each value that a draft can miss, the target included.
    type Field: Copy + Eq + fmt::Debug;

    /// The typed arguments of an unfinished command, without its selector.
    type Pending;

    /// The field that stands for the target.
    #[doc(hidden)]
    const TARGET: Self::Field;

    /// The identifier of a field, given as indexes into the derived phrases, or
    /// [`Self::TARGET`] for an index that no field has.
    #[doc(hidden)]
    fn field(action: usize, field: usize) -> Self::Field;

    /// The action and field indexes of an identifier, or `None` for [`Self::TARGET`].
    #[doc(hidden)]
    fn locate(field: Self::Field) -> Option<(usize, usize)>;

    /// The empty arguments of an action.
    #[doc(hidden)]
    fn start(action: usize) -> Self::Pending;

    /// The action that the arguments belong to.
    #[doc(hidden)]
    fn action(pending: &Self::Pending) -> usize;

    /// Whether a field has no value yet, or `None` past the last field.
    #[doc(hidden)]
    fn missing(pending: &Self::Pending, field: usize) -> Option<bool>;

    /// Converts `text` into an empty field, and returns whether it was accepted.
    #[doc(hidden)]
    fn set(pending: &mut Self::Pending, field: usize, text: &str) -> bool;

    /// Builds the action from arguments that have no missing field.
    #[doc(hidden)]
    fn finish(pending: Self::Pending) -> Option<Self>;
}

/// The first field of `pending` that has no value, in declaration order.
pub(crate) fn next_missing<A: DraftCommands>(pending: &A::Pending) -> Option<usize> {
    (0..)
        .map_while(|field| Some((field, A::missing(pending, field)?)))
        .find_map(|(field, missing)| missing.then_some(field))
}

/// A command that still misses values, with the values read so far.
///
/// It borrows only the selector. Each value is converted as soon as it arrives, with the
/// field type's [`FromStr`](core::str::FromStr).
pub struct CommandDraft<'a, A: DraftCommands> {
    pub(crate) pending: A::Pending,
    pub(crate) target: Option<&'a str>,
}

impl<A: DraftCommands> fmt::Debug for CommandDraft<'_, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandDraft")
            .field("target", &self.target)
            .finish_non_exhaustive()
    }
}

impl<'a, A: DraftCommands> CommandDraft<'a, A> {
    /// Returns the fields without a value: the target first, then in declaration order.
    pub fn missing_fields(&self) -> impl Iterator<Item = A::Field> + '_ {
        let action = A::action(&self.pending);
        self.target
            .is_none()
            .then_some(A::TARGET)
            .into_iter()
            .chain(
                (0..)
                    .map_while(move |field| Some((field, A::missing(&self.pending, field)?)))
                    .filter(|&(_, missing)| missing)
                    .map(move |(field, _)| A::field(action, field)),
            )
    }

    /// Fills one missing field from its raw value, such as `37` for a percentage.
    ///
    /// The value is what the field type's [`FromStr`](core::str::FromStr) reads, without
    /// the unit of a pattern. The target takes the selector as written.
    ///
    /// # Errors
    ///
    /// Returns [`Rejection::UnexpectedField`] for a field of another command,
    /// [`Rejection::FilledField`] for a field that has a value, and
    /// [`Rejection::InvalidField`] for text that the field rejects. The draft is unchanged.
    pub fn fill(&mut self, field: A::Field, text: &'a str) -> Result<(), Rejection<A::Field>> {
        let text = text.trim();
        let Some((action, index)) = A::locate(field) else {
            if self.target.is_some() {
                return Err(Rejection::FilledField(field));
            }
            if text.is_empty() {
                return Err(Rejection::InvalidField(field));
            }
            self.target = Some(text);
            return Ok(());
        };
        if action != A::action(&self.pending) {
            return Err(Rejection::UnexpectedField(field));
        }
        match A::missing(&self.pending, index) {
            None => Err(Rejection::UnexpectedField(field)),
            Some(false) => Err(Rejection::FilledField(field)),
            Some(true) if A::set(&mut self.pending, index, text) => Ok(()),
            Some(true) => Err(Rejection::InvalidField(field)),
        }
    }

    /// Turns a draft that has every value into its command.
    ///
    /// # Errors
    ///
    /// Returns [`Rejection::MissingField`] with the first field without a value.
    pub fn try_complete(self) -> Result<Command<'a, A>, Rejection<A::Field>> {
        if let Some(field) = self.missing_fields().next() {
            return Err(Rejection::MissingField(field));
        }
        let action = A::action(&self.pending);
        let target = selector(self.target.unwrap_or_default(), A::PREVIOUS);
        let action = A::finish(self.pending).ok_or(Rejection::InvalidField(A::field(action, 0)))?;
        Ok(Command { action, target })
    }
}

/// The matching steps left for one line, shared by every retry of a turn.
#[derive(Debug)]
pub(crate) struct Budget {
    steps: Cell<usize>,
    exhausted: Cell<bool>,
}

impl Budget {
    /// Checks the length of `input` and starts the step count of its turn.
    pub(crate) fn new(input: &str, limits: &DraftLimits) -> Result<Self, DraftError> {
        if input.len() > limits.max_input_bytes {
            return Err(DraftError::InputLimit);
        }
        Ok(Self {
            steps: Cell::new(limits.max_steps),
            exhausted: Cell::new(false),
        })
    }

    /// Tells whether some matching ran out of steps, so that its answer is incomplete.
    pub(crate) fn exhausted(&self) -> bool {
        self.exhausted.get()
    }

    fn charge(&self) -> Result<(), DraftError> {
        let Some(steps) = self.steps.get().checked_sub(1) else {
            self.exhausted.set(true);
            return Err(DraftError::WorkLimit);
        };
        self.steps.set(steps);
        Ok(())
    }
}

/// One command that a line spells: its phrase and the text of each value it supplies.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Candidate<'a> {
    pub(crate) action: usize,
    pub(crate) phrase: usize,
    pub(crate) target: Option<&'a str>,
    /// The text of each field, in the order the action declares them.
    pub(crate) fields: [Option<&'a str>; MAX_CAPTURES],
}

/// Tells whether two captures hold the same span of the line.
fn same_span(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => core::ptr::eq(a, b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

impl Candidate<'_> {
    /// Tells whether two candidates supply the same spans to the same action.
    fn same(&self, other: &Self) -> bool {
        self.action == other.action
            && same_span(self.target, other.target)
            && self
                .fields
                .iter()
                .zip(other.fields)
                .all(|(&a, b)| same_span(a, b))
    }

    /// Tells whether `other` only takes a clause that this candidate reads into its target.
    ///
    /// "move the lamp from 9" has the target "the lamp from 9" in a spelling that writes the
    /// destination first, and the target "the lamp" in one that writes the source first.
    fn supersedes(&self, other: &Self) -> bool {
        self.action == other.action
            && self
                .target
                .zip(other.target)
                .is_some_and(|(a, b)| core::ptr::eq(a.as_ptr(), b.as_ptr()) && a.len() < b.len())
            && self
                .fields
                .iter()
                .zip(other.fields)
                .all(|(&a, b)| b.is_none() || same_span(a, b))
    }
}

/// What the patterns read in one line, before any typed value is kept.
#[derive(Debug)]
pub(crate) enum Scan<'a> {
    Complete(Candidate<'a>),
    Incomplete(Candidate<'a>),
    /// The rejection names its field by action and field index, or [`TARGET_SLOT`].
    Rejected(Rejection<(usize, usize)>),
    /// A command that the patterns must not run and only the handler can read: one that it
    /// refused, or the start of one with a value that no separator introduces, as in
    /// "dim it 30%".
    HandlerOnly,
    /// No command of the patterns, but the line holds the verb of one and a denial, as in
    /// "please turn on not the lamp", or two joined commands, as in "please turn on the lamp and
    /// turn off". Only an answer that takes any text can hold them.
    Denied,
    Unrecognized,
}

/// Names the field of a rejection with the identifiers of the action enum.
pub(crate) fn name_fields<A: DraftCommands>(
    rejection: Rejection<(usize, usize)>,
) -> Rejection<A::Field> {
    let field = |(action, field)| A::field(action, field);
    match rejection {
        Rejection::Ambiguous => Rejection::Ambiguous,
        Rejection::Conflicting => Rejection::Conflicting,
        Rejection::InvalidField(id) => Rejection::InvalidField(field(id)),
        Rejection::UnexpectedField(id) => Rejection::UnexpectedField(field(id)),
        Rejection::FilledField(id) => Rejection::FilledField(field(id)),
        Rejection::MissingField(id) => Rejection::MissingField(field(id)),
    }
}

/// Converts the values of a candidate, or returns the first field that rejects its value.
pub(crate) fn arguments<A: DraftCommands>(
    candidate: &Candidate<'_>,
) -> Result<A::Pending, Rejection<A::Field>> {
    let mut pending = A::start(candidate.action);
    for (field, text) in candidate.fields.iter().enumerate() {
        if let Some(text) = text
            && !A::set(&mut pending, field, text)
        {
            return Err(Rejection::InvalidField(A::field(candidate.action, field)));
        }
    }
    Ok(pending)
}

/// Reads `input` with the patterns of `A` without running anything.
///
/// Derived `parse_draft` functions call it.
///
/// # Errors
///
/// Returns the [`DraftError`] of a limit that the line exceeds.
pub fn parse_draft<'a, A: DraftCommands>(
    input: &'a str,
    limits: &DraftLimits,
) -> Result<ParseOutcome<'a, A, CommandDraft<'a, A>, A::Field>, DraftError> {
    let budget = Budget::new(input, limits)?;
    Ok(match scan::<A>(input, limits, &budget, &NoCatalog)? {
        Scan::Complete(candidate) => match arguments::<A>(&candidate).map(A::finish) {
            Ok(Some(action)) => ParseOutcome::Complete(Command {
                action,
                target: selector(candidate.target.unwrap_or_default(), A::PREVIOUS),
            }),
            Ok(None) => ParseOutcome::Unrecognized,
            Err(rejection) => ParseOutcome::Rejected(rejection),
        },
        Scan::Incomplete(candidate) => match arguments::<A>(&candidate) {
            Ok(pending) => ParseOutcome::Incomplete(CommandDraft {
                pending,
                target: candidate.target,
            }),
            Err(rejection) => ParseOutcome::Rejected(rejection),
        },
        Scan::Rejected(rejection) => ParseOutcome::Rejected(name_fields::<A>(rejection)),
        Scan::Denied => ParseOutcome::Rejected(Rejection::Conflicting),
        Scan::HandlerOnly | Scan::Unrecognized => ParseOutcome::Unrecognized,
    })
}

/// Turns the candidate that stands into what its line holds.
type Read<'a> = fn(Candidate<'a>) -> Scan<'a>;

/// The distinct candidates of one kind that a line has, of which only one can stand.
#[derive(Default)]
struct Found<'a> {
    first: Option<Candidate<'a>>,
    distinct: bool,
    /// Whether the selector of a competing candidate holds more than a name.
    conflicting: bool,
}

impl<'a> Found<'a> {
    /// Adds a candidate, unless the catalog or the patterns prefer the one already found.
    fn add(&mut self, candidate: Candidate<'a>, selectors: &dyn Selectors) {
        let Some(first) = &self.first else {
            self.first = Some(candidate);
            return;
        };
        if first.same(&candidate) {
            return;
        }
        let named = (selectors.names(first), selectors.names(&candidate));
        if !named.1 && first.supersedes(&candidate) {
            return;
        }
        if !named.0 && candidate.supersedes(first) {
            self.first = Some(candidate);
            return;
        }
        // A name does not settle a line whose other reading holds a second clause.
        self.conflicting |= selectors.conflicts(first) || selectors.conflicts(&candidate);
        match named {
            (true, false) => {}
            (false, true) => {
                self.first = Some(candidate);
                self.distinct = false;
            }
            _ => self.distinct = true,
        }
    }

    /// Reads the one candidate that stands with `scan`, or rejects the line.
    fn settle(&self, selectors: &dyn Selectors, scan: Read<'a>) -> Option<Scan<'a>> {
        let candidate = self.first?;
        let conflicting = self.conflicting
            || selectors.conflicts(&candidate)
            || selectors.joins_command(&candidate);
        Some(if conflicting {
            Scan::Rejected(Rejection::Conflicting)
        } else if self.distinct {
            Scan::Rejected(Rejection::Ambiguous)
        } else {
            scan(candidate)
        })
    }
}

/// What the patterns and the catalog tell about the selector of a candidate.
trait Selectors {
    /// Returns whether the selector is exactly the name of a target.
    fn names(&self, candidate: &Candidate<'_>) -> bool;

    /// Returns whether the selector holds more than a name that the catalog knows.
    fn conflicts(&self, candidate: &Candidate<'_>) -> bool;

    /// Returns whether the value of a field holds a second clause.
    fn joins_command(&self, candidate: &Candidate<'_>) -> bool;
}

/// The selectors of the patterns of `A`, looked up in a catalog within a budget.
struct PatternSelectors<'c, A>(&'c dyn Catalog, &'c Budget, PhantomData<fn() -> A>);

impl<A: TurnCommands> Selectors for PatternSelectors<'_, A> {
    fn names(&self, candidate: &Candidate<'_>) -> bool {
        candidate.target.is_some_and(|target| self.0.names(target))
    }

    fn conflicts(&self, candidate: &Candidate<'_>) -> bool {
        candidate.target.is_some_and(|target| {
            conflicting_target::<A>(target, Some(candidate.action), self.0, self.1)
        })
    }

    fn joins_command(&self, candidate: &Candidate<'_>) -> bool {
        candidate
            .fields
            .iter()
            .flatten()
            .any(|value| conflicting_value::<A>(value, self.1))
    }
}

/// The state of matching one line against the patterns.
struct Walk<'a, 'w> {
    line: &'a str,
    spec: PhraseSpec,
    max_fields: usize,
    budget: &'w Budget,
    accepts: fn(usize, usize, &str) -> bool,
    selectors: &'w dyn Selectors,
    complete: Found<'a>,
    partial: Found<'a>,
    /// The first value that a field rejected, as action and field index.
    invalid: Option<(usize, usize)>,
    /// The fields of that action that rejected a value, or all if another action did too.
    rejected: [bool; MAX_CAPTURES],
    /// The first action whose pattern left no text for the target, as in "dim  to 30%".
    empty_target: Option<usize>,
    /// A selector that holds a separator of its own phrase, which only a catalog can vouch for.
    whole_selector: Found<'a>,
}

/// What a catalog can tell about a selector that the patterns cannot read.
pub(crate) trait Catalog {
    /// Returns whether `selector` is exactly the name of a target.
    fn names(&self, selector: &str) -> bool;

    /// Returns whether `selector` as a whole can be the target of an unfinished command.
    fn accepts(&self, selector: &str) -> bool;
}

/// The catalog of a line that is read without one, which knows no name.
struct NoCatalog;

impl Catalog for NoCatalog {
    fn names(&self, _: &str) -> bool {
        false
    }

    fn accepts(&self, _: &str) -> bool {
        false
    }
}

/// Finds the command that the patterns of `A` spell in `input`.
///
/// `catalog` is asked about a selector that holds a separator, such as "the lamp next to the
/// couch", when reading the separator as one gives an invalid value or another selector.
pub(crate) fn scan<'a, A: TurnCommands>(
    input: &'a str,
    limits: &DraftLimits,
    budget: &Budget,
    catalog: &dyn Catalog,
) -> Result<Scan<'a>, DraftError> {
    let scanned = read_line::<A>(input, limits, budget, catalog)?;
    // A search for a second clause that ran out of steps says nothing about the line.
    if budget.exhausted() {
        return Err(DraftError::WorkLimit);
    }
    Ok(scanned)
}

/// Reads the line for [`scan`], which discards the result if the budget ran out.
fn read_line<'a, A: TurnCommands>(
    input: &'a str,
    limits: &DraftLimits,
    budget: &Budget,
    catalog: &dyn Catalog,
) -> Result<Scan<'a>, DraftError> {
    let line = trim_sentence(input);
    let selectors = PatternSelectors::<A>(catalog, budget, PhantomData);
    let mut walk = Walk {
        line,
        spec: PhraseSpec {
            action: 0,
            literals: &[],
            slots: &[],
        },
        max_fields: limits.max_fields,
        budget,
        accepts: A::accepts_action,
        selectors: &selectors,
        complete: Found::default(),
        partial: Found::default(),
        invalid: None,
        rejected: [false; MAX_CAPTURES],
        empty_target: None,
        whole_selector: Found::default(),
    };
    for (index, spec) in A::PHRASES.iter().enumerate() {
        walk.phrase(index, *spec)?;
    }
    // The previous word is a whole selector too, unless the catalog declares a longer name.
    let extends_previous = |target| {
        !catalog.names(target)
            && names_before_separators(target, A::PHRASES)
                .any(|name| selector(name, A::PREVIOUS) == TargetSelector::Previous)
    };
    // Another spelling of the action read every value that this one rejected.
    if let Some(partial) = &walk.partial.first
        && walk
            .invalid
            .is_some_and(|(action, _)| action == partial.action)
        && !partial.target.is_some_and(extends_previous)
        && walk
            .rejected
            .iter()
            .zip(partial.fields)
            .all(|(&rejected, field)| !rejected || field.is_some())
    {
        walk.invalid = None;
    }
    if (walk.complete.first.is_some() || walk.invalid.is_none())
        && let Some(scan) = named_reading(&walk, &selectors)
    {
        return Ok(scan);
    }
    // Words after a known target are a value, however malformed.
    let has_known_name = |target| {
        names_before_separators(target, A::PHRASES)
            .any(|name| catalog.names(name) || catalog.accepts(name))
    };
    if let Some(field) = walk.invalid
        && walk.complete.first.is_some_and(|candidate| {
            candidate.action == field.0
                && !selectors.conflicts(&candidate)
                && candidate.target.is_some_and(|target| {
                    extends_previous(target) || (!catalog.names(target) && has_known_name(target))
                })
        })
    {
        return Ok(Scan::Rejected(Rejection::InvalidField(field)));
    }
    if let Some(scan) = walk.complete.settle(&selectors, Scan::Complete) {
        return Ok(scan);
    }
    if let Some(field) = walk.invalid {
        // Only a catalog that knows the whole selector can turn the invalid value into a name.
        let found = if walk.partial.first.is_some() {
            &walk.partial
        } else {
            &walk.whole_selector
        };
        let rescued = found.first.filter(|candidate| {
            !found.distinct
                && !selectors.joins_command(candidate)
                && candidate.target.is_some_and(|target| {
                    (catalog.names(target) || !carries_value(target, A::PHRASES))
                        && !selectors.conflicts(candidate)
                        && catalog.accepts(target)
                        && !has_known_name(target)
                })
        });
        if let Some(found) = rescued {
            return Ok(Scan::Incomplete(found));
        }
        // The separator is part of an exact name, and the value after the name has none.
        let absorbed = found.first.is_some_and(|candidate| {
            candidate.target.is_some_and(|target| {
                ends_with_value::<A>(target, candidate.action, catalog, budget)
            })
        });
        return Ok(if absorbed {
            Scan::HandlerOnly
        } else {
            Scan::Rejected(Rejection::InvalidField(field))
        });
    }
    // A value written after the selector without its separator is not a missing value.
    let absorbed = walk
        .partial
        .first
        .and_then(|candidate| candidate.target)
        .filter(|target| writes_unit(target, A::PHRASES) && !catalog.names(target));
    if let Some(target) = absorbed {
        // The handler matches by meaning, which cannot tell a denial or a second clause.
        return Ok(if conflicts_outside_name::<A>(target, catalog, budget) {
            Scan::Rejected(Rejection::Conflicting)
        } else {
            Scan::HandlerOnly
        });
    }
    if let Some(scan) = walk.partial.settle(&selectors, Scan::Incomplete) {
        return Ok(scan);
    }
    // No other place to end the target made a command of the line.
    if let Some(action) = walk.empty_target {
        return Ok(Scan::Rejected(Rejection::InvalidField((
            action,
            TARGET_SLOT,
        ))));
    }
    Ok(if denies_a_command(line, A::PHRASES) {
        Scan::Rejected(Rejection::Conflicting)
    } else if (holds_opener(line, A::PHRASES) && holds_denial(line, catalog))
        || joins_commands::<A>(line, catalog, budget)
    {
        Scan::Denied
    } else {
        Scan::Unrecognized
    })
}

/// Settles readings that end the selector at different places by the name that the catalog
/// knows, or returns `None` when it knows none of them.
fn named_reading<'a>(walk: &Walk<'a, '_>, selectors: &dyn Selectors) -> Option<Scan<'a>> {
    let readings: [(_, Read<'a>); 3] = [
        (&walk.complete, Scan::Complete),
        (&walk.partial, Scan::Incomplete),
        (&walk.whole_selector, Scan::Incomplete),
    ];
    let mut readings = readings
        .into_iter()
        .filter_map(|(found, scan)| Some((found, found.first?, scan)));
    let (_, first, _) = readings.clone().next()?;
    if readings
        .clone()
        .all(|(_, candidate, _)| same_span(first.target, candidate.target))
    {
        return None;
    }
    let (found, named, scan) = readings.find(|(_, candidate, _)| selectors.names(candidate))?;
    if readings.any(|(_, candidate, _)| {
        !same_span(named.target, candidate.target) && selectors.names(&candidate)
    }) {
        return Some(Scan::Rejected(Rejection::Ambiguous));
    }
    found.settle(selectors, scan)
}

impl<'a> Walk<'a, '_> {
    fn phrase(&mut self, index: usize, spec: PhraseSpec) -> Result<(), DraftError> {
        self.budget.charge()?;
        self.spec = spec;
        let line = self.line;
        let candidate = Candidate {
            action: spec.action,
            phrase: index,
            target: None,
            fields: [None; MAX_CAPTURES],
        };
        let Some(&head) = spec.literals.first() else {
            return Ok(());
        };
        if spec.slots.is_empty() {
            if line.eq_ignore_ascii_case(head) {
                self.complete.add(candidate, self.selectors);
            }
            return Ok(());
        }
        // The line can stop right after the words that open the pattern.
        let opening = !head.trim().is_empty() && line.eq_ignore_ascii_case(head.trim_end());
        if !opening && !starts_with(line, head) {
            return Ok(());
        }
        // A pattern that opens with a capture fits every line, so a line that is only the name
        // of a target answers a question, even if the name holds a word of the pattern. A name
        // that also spells the whole pattern is a command.
        let whole = Candidate {
            target: Some(line),
            ..candidate
        };
        if head.trim().is_empty() && self.selectors.names(&whole) && !self.spells_line()? {
            return Ok(());
        }
        // Only a later word shows that a pattern which opens with a capture applies.
        if !head.trim().is_empty() {
            self.check_fields()?;
        }
        if opening {
            if self.can_miss(0) {
                self.budget.charge()?;
                self.partial.add(candidate, self.selectors);
            }
            return Ok(());
        }
        self.capture(0, head.len(), candidate)
    }

    /// Tells whether the pattern reads the whole line with a valid value for each capture.
    fn spells_line(&self) -> Result<bool, DraftError> {
        spells(self.line, &self.spec, self.budget, |slot, value| {
            (self.accepts)(self.spec.action, slot, value)
        })
    }

    /// Checks the captures of a pattern that applies to the line against the field limit.
    fn check_fields(&self) -> Result<(), DraftError> {
        if self.spec.slots.len() > self.max_fields {
            return Err(DraftError::FieldLimit);
        }
        Ok(())
    }

    /// Tells whether the captures from `capture` on can be supplied later.
    ///
    /// Words after a final target, such as the "on" of "turn {target} on", are part of what the
    /// user asks for, so a line without them is another request.
    fn can_miss(&self, capture: usize) -> bool {
        let slots = self.spec.slots;
        capture < slots.len()
            && (slots.last() != Some(&TARGET_SLOT)
                || self.spec.literals.last().is_none_or(|tail| tail.is_empty()))
    }

    /// Stores `value` as the text of a capture, and returns whether the capture can hold it.
    ///
    /// A value that the field refuses rejects the line only if the line is `recognized` as a
    /// command of the pattern.
    fn bind(
        &mut self,
        capture: usize,
        value: &'a str,
        recognized: bool,
        candidate: &mut Candidate<'a>,
    ) -> bool {
        let slot = self.spec.slots[capture];
        if value.is_empty() {
            // What the pattern writes after the value is there, as in "dim the lamp to %", so
            // the value is empty and not missing.
            if recognized && slot == TARGET_SLOT {
                self.empty_target.get_or_insert(self.spec.action);
            } else if recognized {
                self.reject(slot);
            }
            return false;
        }
        if slot == TARGET_SLOT {
            candidate.target = Some(value);
        } else if (self.accepts)(self.spec.action, slot, value) {
            candidate.fields[slot] = Some(value);
        } else {
            if recognized {
                self.reject(slot);
            }
            return false;
        }
        true
    }

    fn reject(&mut self, field: usize) {
        let &mut (action, _) = self.invalid.get_or_insert((self.spec.action, field));
        if action == self.spec.action {
            self.rejected[field] = true;
        } else {
            self.rejected = [true; MAX_CAPTURES];
        }
    }

    /// Reads the capture that starts at byte `start`, and the rest of the pattern after it.
    fn capture(
        &mut self,
        capture: usize,
        start: usize,
        candidate: Candidate<'a>,
    ) -> Result<(), DraftError> {
        let line = self.line;
        let rest = &line[start..];
        let slot = self.spec.slots[capture];
        let delimiter = self.spec.literals[capture + 1];
        // Without a word of the pattern, any line would be the start of this command.
        let recognized = self.spec.literals[..=capture]
            .iter()
            .any(|literal| !literal.trim().is_empty());
        let closed = recognized || !delimiter.trim().is_empty();
        if rest.trim().is_empty() {
            if recognized && self.can_miss(capture) {
                self.budget.charge()?;
                self.partial.add(candidate, self.selectors);
            }
            return Ok(());
        }
        if capture + 1 == self.spec.slots.len() {
            match strip_suffix(rest, delimiter) {
                Some(value) => {
                    let mut complete = candidate;
                    let bound = self.bind(capture, value.trim(), closed, &mut complete);
                    if bound || closed {
                        self.check_fields()?;
                    }
                    if bound {
                        self.budget.charge()?;
                        self.complete.add(complete, self.selectors);
                    }
                }
                // A value without its unit, or with text after it, is not a missing value.
                None if recognized && slot != TARGET_SLOT => self.reject(slot),
                None => {}
            }
            return Ok(());
        }
        let mut found = false;
        let mut cursor = 0;
        loop {
            self.budget.charge()?;
            let Some(offset) = find(&rest[cursor..], delimiter) else {
                break;
            };
            let end = cursor + offset;
            found = true;
            if closed {
                self.check_fields()?;
            }
            let mut next = candidate;
            if self.bind(capture, rest[..end].trim(), closed, &mut next) {
                self.capture(capture + 1, start + end + delimiter.len(), next)?;
            }
            cursor = end + rest[end..].chars().next().map_or(1, char::len_utf8);
        }
        // The line can stop right after a whole separator, such as "dim the lamp to".
        let separator = delimiter.trim_end();
        if separator.len() < delimiter.len()
            && !separator.trim().is_empty()
            && let Some(value) = strip_suffix(rest, separator)
        {
            found = true;
            self.check_fields()?;
            let mut partial = candidate;
            if self.bind(capture, value.trim(), closed, &mut partial) && self.can_miss(capture + 1)
            {
                self.budget.charge()?;
                self.partial.add(partial, self.selectors);
            }
        }
        if !recognized {
            return Ok(());
        }
        if !found {
            // The separator is absent, so this capture takes the rest of the line.
            let mut value = rest.trim();
            if slot != TARGET_SLOT {
                let (accepts, action) = (self.accepts, self.spec.action);
                let read = endings(value, &self.spec, capture)
                    .filter(|&(_, value)| accepts(action, slot, value))
                    .min_by_key(|&(ending, _)| ending);
                let Some((_, read)) = read else {
                    self.reject(slot);
                    return Ok(());
                };
                value = read;
            }
            let mut partial = candidate;
            if self.bind(capture, value, recognized, &mut partial) && self.can_miss(capture + 1) {
                self.budget.charge()?;
                self.partial.add(partial, self.selectors);
            }
        } else if slot == TARGET_SLOT && self.can_miss(capture + 1) {
            let mut whole = candidate;
            whole.target = Some(rest.trim());
            self.budget.charge()?;
            self.whole_selector.add(whole, self.selectors);
        }
        Ok(())
    }
}

/// Tells whether `spec` reads all of `text` with a value that `accepts` takes for each field.
fn spells(
    text: &str,
    spec: &PhraseSpec,
    budget: &Budget,
    accepts: impl Fn(usize, &str) -> bool,
) -> Result<bool, DraftError> {
    let slots = spec.slots;
    let mut work = Ok(());
    let spelled = split(text, spec.literals, |capture, value| {
        work = budget.charge();
        let slot = slots[capture];
        if work.is_err() {
            CaptureMatch::Ambiguous
        } else if slot != TARGET_SLOT && !accepts(slot, value) {
            CaptureMatch::Reject
        } else if capture + 1 == slots.len() {
            // One reading is enough, so the search stops here.
            CaptureMatch::Ambiguous
        } else {
            CaptureMatch::Accept
        }
    });
    work.map(|()| spelled)
}

/// How a value that nothing follows is written, from the most to the least preferred reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Ending {
    /// With its unit, such as "30%" and "30 percent".
    Unit,
    /// On its own.
    Bare,
    /// With all the words that join it to the next capture, such as "30% over".
    Joined,
}

/// The values that `text` can hold for one capture of a pattern, without what the pattern
/// writes after it.
///
/// The words after the last capture are its unit, and the value needs them. The words between
/// two captures are a unit, joining words, or both, as in "{level}% over {time}", so the text
/// can stop after any of them. Only a unit attached to the value and followed by a space,
/// such as that "%", is certain, and the value needs it.
pub(crate) fn endings<'a>(
    text: &'a str,
    spec: &PhraseSpec,
    capture: usize,
) -> impl Iterator<Item = (Ending, &'a str)> + use<'a> {
    let literal = spec.literals[capture + 1];
    let last = capture + 1 == spec.slots.len();
    let words = literal.trim();
    let spaced = literal.starts_with(char::is_whitespace);
    let whole = if last { Ending::Unit } else { Ending::Joined };
    let units = words
        .rmatch_indices(char::is_whitespace)
        .filter(move |_| !last)
        .map(move |(end, _)| (Ending::Unit, words[..end].trim_end()));
    let bare = !last && (spaced || !literal.contains(char::is_whitespace));
    units
        .chain([(whole, words)])
        .filter_map(move |(ending, suffix)| {
            let value = strip_suffix(text, suffix)?;
            (!spaced || value.ends_with(char::is_whitespace)).then(|| (ending, value.trim_end()))
        })
        .chain(bare.then_some((Ending::Bare, text)))
        .filter(|(_, value)| !value.is_empty())
}

fn starts_with(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

/// Removes `suffix` from the end of `text`, ignoring ASCII case.
pub(crate) fn strip_suffix<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let start = text.len().checked_sub(suffix.len())?;
    text.get(start..)?
        .eq_ignore_ascii_case(suffix)
        .then(|| &text[..start])
}

/// Finds the first occurrence of `needle`, ignoring ASCII case.
fn find(text: &str, needle: &str) -> Option<usize> {
    text.char_indices()
        .map(|(offset, _)| offset)
        .find(|&offset| starts_with(&text[offset..], needle))
}

/// A word without the punctuation around it.
fn bare(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric() && c != '%')
}

/// The words of `text` without the punctuation around them.
fn bare_words(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace().map(bare)
}

/// The rest of `text` from each of its words on.
fn tails(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace()
        .filter_map(move |word| text.get(offset(text, word)?..))
}

/// The words of `text` after those of `phrase`, or `None` if `text` does not start with them.
///
/// Case and the punctuation around a word of `text` are ignored.
fn words_after<'a>(text: &'a str, phrase: &str) -> Option<SplitWhitespace<'a>> {
    let mut words = text.split_whitespace();
    phrase
        .split_whitespace()
        .all(|expected| {
            words.next().is_some_and(|word| {
                word.eq_ignore_ascii_case(expected) || bare(word).eq_ignore_ascii_case(expected)
            })
        })
        .then_some(words)
}

/// Tells whether a word starts with a digit, after a sign or other punctuation.
fn is_number(word: &str) -> bool {
    word.trim_start_matches(|c: char| !c.is_alphanumeric())
        .starts_with(|c: char| c.is_ascii_digit())
}

fn is_negation(word: &str) -> bool {
    ["not", "never", "don't", "don\u{2019}t", "dont"]
        .iter()
        .any(|negation| word.eq_ignore_ascii_case(negation))
}

/// The word that opens a pattern.
fn opener(spec: &PhraseSpec) -> Option<&str> {
    spec.literals.first()?.split_whitespace().next()
}

/// Tells whether `text` holds a number, or writes the unit that ends a pattern.
///
/// Such text supplied a value, however wrong, so only a name that the catalog declares may
/// hold it, and no description.
fn carries_value(text: &str, phrases: &[PhraseSpec]) -> bool {
    bare_words(text).any(|word| word.bytes().any(|byte| byte.is_ascii_digit()))
        || writes_unit(text, phrases)
}

/// Tells whether `text` writes the unit that ends a pattern, such as "%" or "percent".
fn writes_unit(text: &str, phrases: &[PhraseSpec]) -> bool {
    phrases
        .iter()
        .filter(|spec| spec.slots.last().is_some_and(|&slot| slot != TARGET_SLOT))
        .any(|spec| {
            let literal = spec.literals.last().copied().unwrap_or_default();
            let unit = literal.trim();
            if unit.is_empty() {
                false
            } else if literal.starts_with(char::is_whitespace) {
                tails(text).any(|tail| words_after(tail, unit).is_some())
            } else {
                let (attached, others) = unit.split_once(char::is_whitespace).unwrap_or((unit, ""));
                // A letter unit, such as the "s" of "5s", needs a digit before it.
                tails(text).any(|tail| {
                    let (word, rest) = tail.split_once(char::is_whitespace).unwrap_or((tail, ""));
                    strip_suffix(bare(word), attached).is_some_and(|value| {
                        !attached.starts_with(char::is_alphanumeric)
                            || value.bytes().any(|byte| byte.is_ascii_digit())
                    }) && words_after(rest, others).is_some()
                })
            }
        })
}

/// The parts of `selector` that come before the words which introduce a value.
fn names_before_separators<'a>(
    selector: &'a str,
    phrases: &'a [PhraseSpec],
) -> impl Iterator<Item = &'a str> {
    tails(selector)
        .filter(move |tail| {
            phrases.iter().any(|spec| {
                field_captures(spec)
                    .map(|capture| spec.literals[capture])
                    .any(|separator| {
                        !separator.trim().is_empty() && words_after(tail, separator).is_some()
                    })
            })
        })
        .map(move |tail| selector[..selector.len() - tail.len()].trim_end())
}

/// The captures of a pattern that hold a field.
fn field_captures(spec: &PhraseSpec) -> impl Iterator<Item = usize> + '_ {
    spec.slots
        .iter()
        .enumerate()
        .filter_map(|(capture, &slot)| (slot != TARGET_SLOT).then_some(capture))
}

/// Tells whether `text` writes the unit that `literal` puts after a value.
///
/// A unit attached to its value, such as "%", follows a digit. A spaced unit, such as
/// " percent", is a word of its own. Words that join two captures are not units.
fn has_unit(text: &str, literal: &str) -> bool {
    let Some(unit) = literal.split_whitespace().next() else {
        return false;
    };
    let mut words = bare_words(text);
    if literal.starts_with(char::is_whitespace) {
        let mut previous = "";
        words.any(|word| {
            let found = word.eq_ignore_ascii_case(unit)
                && previous.bytes().any(|byte| byte.is_ascii_digit());
            previous = word;
            found
        })
    } else {
        words.any(|word| {
            strip_suffix(word, unit)
                .is_some_and(|value| value.bytes().any(|byte| byte.is_ascii_digit()))
        })
    }
}

/// Tells whether the target of a command of `action` holds more than a name.
///
/// The catalog is asked only about a selector that looks like more than one. The result says
/// nothing if `budget` runs out, which [`Budget::exhausted`] then tells.
pub(crate) fn conflicting_target<A: TurnCommands>(
    target: &str,
    action: Option<usize>,
    catalog: &dyn Catalog,
    budget: &Budget,
) -> bool {
    let clause = conflicts::<A>(target, budget);
    if clause || holds_value_clause(target, A::PHRASES) {
        if catalog.names(target) {
            return false;
        }
        if clause || holds_value_clause(after_name(target, catalog), A::PHRASES) {
            return true;
        }
    }
    action.is_some_and(|action| absorbs_value(target, A::PHRASES, action, catalog))
}

/// Tells whether a line that was refused with `rejection` denies its command or joins another
/// clause to it, so that correcting its spelling could only change what the user said.
///
/// A repeated value alone does not count: in "move it form 9 to 2" it is a misspelled separator.
pub(crate) fn refuses_correction<A: TurnCommands>(
    line: &str,
    rejection: Rejection<(usize, usize)>,
    budget: &Budget,
) -> bool {
    if rejection == Rejection::Conflicting {
        conflicts::<A>(line, budget)
    } else {
        // A final "no" can be the misspelled value "on".
        joins_command::<A>(line, false, budget)
    }
}

/// Tells whether `corrected` has another word where `line` has a negation.
///
/// Spelling correction substitutes words one for one.
pub(crate) fn removes_negation(line: &str, corrected: &str) -> bool {
    bare_words(line)
        .zip(bare_words(corrected))
        .any(|(written, fixed)| is_negation(written) && !written.eq_ignore_ascii_case(fixed))
}

/// Tells whether the text of a field also holds a second clause, which a field that takes any
/// text would accept as part of its value.
///
/// It also returns `true` if `budget` runs out, which [`Budget::exhausted`] then tells.
pub(crate) fn conflicting_value<A: TurnCommands>(value: &str, budget: &Budget) -> bool {
    joins_command::<A>(value, true, budget)
}

/// Like [`joins_clause`] for the patterns of `A`, and also finds a second command that opens
/// with a capture.
///
/// It also returns `true` if `budget` runs out.
fn joins_command<A: TurnCommands>(text: &str, value: bool, budget: &Budget) -> bool {
    joins_clause_or(text, A::PHRASES, A::PREVIOUS, value, |clause| {
        opens_with_command::<A>(clause, budget).unwrap_or(true)
    })
}

/// Tells whether a pattern opens with a whole word, which a word of the input can be compared
/// with.
///
/// The "$" of "${price}" and the "ch" of "ch{number}" are only the start of a word, and the
/// comparison ignores the sign of "#mark".
fn opens_with_word(spec: &PhraseSpec) -> bool {
    let literal = spec.literals.first().map_or("", |text| text.trim_start());
    literal
        .split_once(char::is_whitespace)
        .is_some_and(|(word, _)| parts(word).next() == Some(word))
}

/// Tells whether `text`, up to its end or the end of one of its clauses, is a command of a
/// pattern that no whole word opens, such as "{level}% on {target}" or "ch{number} on {target}".
///
/// A number that the field refuses still makes an invalid command, if the pattern has a word.
fn opens_with_command<A: TurnCommands>(text: &str, budget: &Budget) -> Result<bool, DraftError> {
    for spec in A::PHRASES
        .iter()
        .filter(|spec| !spec.slots.is_empty() && !opens_with_word(spec))
    {
        let worded = spec
            .literals
            .iter()
            .any(|literal| !literal.trim().is_empty());
        for end in clause_ends(text) {
            budget.charge()?;
            if spells(text[..end].trim_end(), spec, budget, |slot, value| {
                A::accepts_action(spec.action, slot, value) || (worded && is_number(value))
            })? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The places where a clause that starts `text` can end: the marks and words that join another
/// one, and the end of `text`.
fn clause_ends(text: &str) -> impl Iterator<Item = usize> {
    let marks = text
        .match_indices(CLAUSE_MARKS)
        .map(|(index, _)| index)
        .filter(|&index| !is_decimal_mark(text, index));
    let words = text
        .split_whitespace()
        .filter(|word| is_joining(word))
        .filter_map(|word| offset(text, word));
    marks.chain(words).chain([text.len()])
}

/// The rest of `text` from the start of each of its clauses on, without the words that join the
/// clause or stand before its verb. A clause can come up more than once.
fn clauses(text: &str) -> impl Iterator<Item = &str> {
    [0].into_iter()
        .chain(clause_ends(text))
        .filter_map(move |end| {
            tails(text[end..].trim_start_matches(CLAUSE_MARKS)).find(|tail| {
                !bare_words(tail)
                    .next()
                    .is_some_and(|word| is_joining(word) || leads_clause(word))
            })
        })
}

/// Tells whether `word` joins another clause.
fn is_joining(word: &str) -> bool {
    ["and", "but", "or", "then"]
        .iter()
        .any(|joining| word.eq_ignore_ascii_case(joining))
}

/// The marks that end a clause.
const CLAUSE_MARKS: [char; 5] = [',', ';', '.', '!', '?'];

/// Tells whether the mark at byte `index` of `text` is inside a number, as in "1.5".
fn is_decimal_mark(text: &str, index: usize) -> bool {
    let digit = |byte: Option<&u8>| byte.is_some_and(u8::is_ascii_digit);
    let bytes = text.as_bytes();
    matches!(bytes.get(index), Some(b'.' | b','))
        && digit(index.checked_sub(1).and_then(|before| bytes.get(before)))
        && digit(bytes.get(index + 1))
}

/// The rest of `selector` after the longest name of the catalog that starts it.
///
/// A number or a separator inside a declared name, such as the "2" of "lamp 2 brightness", is
/// part of the target and no value.
fn after_name<'a>(selector: &'a str, catalog: &dyn Catalog) -> &'a str {
    selector
        .split_whitespace()
        .rev()
        .filter_map(|word| Some(offset(selector, word)? + word.len()))
        .find(|&end| catalog.names(&selector[..end]))
        .map_or(selector, |end| &selector[end..])
}

/// Tells whether `selector` holds a rejection or a second clause that is no part of the name
/// which starts it.
fn conflicts_outside_name<A: TurnCommands>(
    selector: &str,
    catalog: &dyn Catalog,
    budget: &Budget,
) -> bool {
    let rest = after_name(selector, catalog);
    let name = &selector[..selector.len() - rest.len()];
    // With the name, the "and" of "lamp and dim it" still follows a word.
    let text = if conflicts::<A>(name, budget) {
        rest
    } else {
        selector
    };
    conflicts::<A>(text, budget)
}

/// Tells whether `selector` is an exact name followed only by a valid value of `action` with
/// its unit, as in "lamp next to the couch 30%".
fn ends_with_value<A: TurnCommands>(
    selector: &str,
    action: usize,
    catalog: &dyn Catalog,
    budget: &Budget,
) -> bool {
    let value = after_name(selector, catalog);
    // A text field would also take a separator or a denial as a part of its value.
    value.len() < selector.len()
        && names_before_separators(value, A::PHRASES).next().is_none()
        && !conflicts::<A>(value, budget)
        && A::PHRASES
            .iter()
            .filter(|spec| spec.action == action)
            .filter_map(|spec| Some((spec.slots.last()?, spec.literals.last()?)))
            .filter(|(slot, unit)| **slot != TARGET_SLOT && !unit.trim().is_empty())
            .any(|(&slot, unit)| {
                strip_suffix(value, unit)
                    .is_some_and(|value| A::accepts_action(action, slot, value.trim()))
            })
}

/// Tells whether a selector that is no name ends with a value of `action` without its
/// separator: a number with its unit, or any number after a target that the catalog knows.
fn absorbs_value(
    selector: &str,
    phrases: &[PhraseSpec],
    action: usize,
    catalog: &dyn Catalog,
) -> bool {
    let mut fields = phrases
        .iter()
        .filter(|spec| spec.action == action)
        .flat_map(|spec| {
            field_captures(spec).map(|capture| {
                let last = capture + 1 == spec.slots.len();
                (spec.literals[capture + 1], last)
            })
        })
        .peekable();
    if fields.peek().is_none()
        || !selector.split_whitespace().any(is_number)
        || catalog.names(selector)
    {
        return false;
    }
    let rest = after_name(selector, catalog);
    let declared = selector.len() - rest.len();
    let mut known = selector
        .split_whitespace()
        .filter(|word| is_number(word))
        .filter_map(|word| Some(selector.get(..offset(selector, word)?)?.trim_end()))
        .filter(|name| !name.is_empty())
        .enumerate()
        .filter(|(_, name)| name.len() >= declared);
    // The words after a value that is not the last can just join it to the next one, so they
    // are no unit of a number inside a name.
    // A description is matched by meaning, so only the words before the first number are tried.
    fields.any(|(unit, last)| has_unit(if last { selector } else { rest }, unit))
        || known.any(|(index, name)| catalog.names(name) || (index == 0 && catalog.accepts(name)))
}

/// Tells whether a selector holds a rejection or a second clause.
///
/// A catalog that declares the whole selector as a name overrides this. It also returns `true`
/// if `budget` runs out.
fn conflicts<A: TurnCommands>(selector: &str, budget: &Budget) -> bool {
    joins_command::<A>(selector, false, budget)
        || bare_words(selector)
            .filter(|word| !word.is_empty())
            .last()
            .is_some_and(|word| word.eq_ignore_ascii_case("no"))
}

/// Tells whether `text` holds a value after the separator that introduces it, such as the
/// "to 30%" of "it to 30% to 40%".
///
/// Words inside a name, such as the "to" of "the lamp next to the couch", are left alone.
fn holds_value_clause(text: &str, phrases: &[PhraseSpec]) -> bool {
    phrases.iter().any(|spec| {
        field_captures(spec).any(|capture| {
            let separator = spec.literals[capture].trim();
            !separator.is_empty()
                && tails(text)
                    .filter_map(|tail| words_after(tail, separator)?.next())
                    .any(|value| is_number(value) || has_unit(value, spec.literals[capture + 1]))
        })
    })
}

/// Tells whether `text` denies the command or joins another clause to it.
///
/// A negation counts anywhere in a selector. The text of a `value` can hold one, as in "do not
/// disturb", so there it counts only after the words or marks that join a clause. An "or" or a
/// "but" joins only a command, because names such as "now or never" hold one. Words that can
/// stand before the verb, as in "and also dim it", leave the start of the clause open.
fn joins_clause(text: &str, phrases: &[PhraseSpec], previous: Option<&str>, value: bool) -> bool {
    joins_clause_or(text, phrases, previous, value, |_| false)
}

/// Like [`joins_clause`], and also asks `is_command` about the rest of `text` from each word
/// that can start a clause.
fn joins_clause_or(
    text: &str,
    phrases: &[PhraseSpec],
    previous: Option<&str>,
    value: bool,
    is_command: impl Fn(&str) -> bool,
) -> bool {
    let mut joined = false;
    let mut alternative = false;
    let mut denies = !value;
    for (index, word) in text.split_whitespace().enumerate() {
        // Whether the clause that a boundary opened still waits for its first word.
        let mut open = joined;
        // Punctuation inside a word, as in "lamp;no", joins a clause as a space does. A hyphen
        // belongs to its word, as in "TV-set".
        let parts = word
            .split(CLAUSE_MARKS)
            .map(|part| (part, part.trim_matches(|c: char| !c.is_alphanumeric())));
        // The empty part before a leading mark, as in ";no", still ends a clause.
        for (position, (part, bare)) in parts.enumerate().filter(|(_, (_, bare))| !bare.is_empty())
        {
            let opens = joined || position > 0;
            denies |= opens;
            if (denies && is_negation(bare))
                || (opens
                    && (bare.eq_ignore_ascii_case("no")
                        || previous.is_some_and(|word| bare.eq_ignore_ascii_case(word))))
                || ((opens || alternative)
                    && phrases
                        .iter()
                        .filter_map(opener)
                        .any(|opener| bare.eq_ignore_ascii_case(opener)))
                || ((opens || alternative)
                    && offset(text, part)
                        .filter(|&start| {
                            !start
                                .checked_sub(1)
                                .is_some_and(|mark| is_decimal_mark(text, mark))
                        })
                        .is_some_and(|start| is_command(&text[start..])))
            {
                return true;
            }
            let leads = leads_clause(bare);
            open = opens && leads;
            // After them, a denied command such as "don't dim it" is still a second command.
            alternative &= leads || is_negation(bare) || bare.eq_ignore_ascii_case("do");
        }
        joined = open
            || word.ends_with([',', ';', '.', '!', '?'])
            || (index > 0
                && (word.eq_ignore_ascii_case("and") || word.eq_ignore_ascii_case("then")));
        alternative |=
            index > 0 && (word.eq_ignore_ascii_case("or") || word.eq_ignore_ascii_case("but"));
    }
    false
}

/// Tells whether `word` can stand between the start of a clause and its verb.
fn leads_clause(word: &str) -> bool {
    ["also", "and", "just", "kindly", "now", "please", "then"]
        .iter()
        .any(|lead| word.eq_ignore_ascii_case(lead))
}

/// Tells whether `line` holds the word that opens a pattern.
fn holds_opener(line: &str, phrases: &[PhraseSpec]) -> bool {
    openers(line, phrases).next().is_some()
}

/// The words of `line` that open a pattern.
fn openers<'a>(line: &'a str, phrases: &'a [PhraseSpec]) -> impl Iterator<Item = &'a str> {
    parts(line).filter(|word| {
        phrases
            .iter()
            .filter_map(opener)
            .any(|opener| word.eq_ignore_ascii_case(opener))
    })
}

/// Tells whether `line` joins a second command to the first, outside the names of the catalog.
///
/// The words before the first command join nothing, so "please, turn on the lamp" is one
/// command. It also returns `true` if `budget` runs out.
fn joins_commands<A: TurnCommands>(line: &str, catalog: &dyn Catalog, budget: &Budget) -> bool {
    let joins = |text| joins_clause(text, A::PHRASES, None, true);
    let outside_name = |word| !has_selector(line, Some(word), |name| catalog.names(name));
    let verbs = || {
        openers(line, A::PHRASES)
            .filter(|word| !leads_clause(word))
            .filter(|&word| outside_name(word))
            .filter_map(|word| Some((offset(line, word)?, word.len())))
    };
    // The catalog is asked only about a line that looks like more than one command.
    let mut later = verbs();
    if joins(line)
        && later
            .next()
            .is_some_and(|(first, _)| later.any(|(start, len)| joins(&line[first..start + len])))
    {
        return true;
    }
    // Only a line with more than one clause can hold a second command.
    if clause_ends(line).nth(1).is_none() {
        return false;
    }
    let mut captures = clauses(line)
        .filter(|clause| opens_with_command::<A>(clause, budget).unwrap_or(true))
        .filter(|clause| bare_words(clause).next().is_some_and(outside_name))
        .filter_map(|clause| offset(line, clause));
    captures.next().is_some_and(|first| {
        captures.any(|start| start != first)
            || verbs().any(|(start, len)| start < first || joins(&line[first..start + len]))
    })
}

/// Tells whether `line` holds a negation, or ends with "no", outside the names of the catalog.
fn holds_denial(line: &str, catalog: &dyn Catalog) -> bool {
    let outside_name = |word| !has_selector(line, Some(word), |name| catalog.names(name));
    parts(line).any(|word| is_negation(word) && outside_name(word))
        || parts(line)
            .last()
            .is_some_and(|word| word.eq_ignore_ascii_case("no") && outside_name(word))
}

/// The words of `text`, also split at the punctuation inside them, as in "lamp;not".
fn parts(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || [',', ';', '.', '!', '?'].contains(&c))
        .map(|part| part.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|part| !part.is_empty())
}

/// Tells whether a command opens after a word that denies it, as in "do not dim it".
fn denies_a_command(line: &str, phrases: &[PhraseSpec]) -> bool {
    let mut denied = false;
    line.split_whitespace().any(|word| {
        if denied
            && phrases
                .iter()
                .filter_map(opener)
                .any(|opener| word.eq_ignore_ascii_case(opener))
        {
            return true;
        }
        denied |= is_negation(word.trim_matches(|c: char| !c.is_alphanumeric()));
        false
    })
}
