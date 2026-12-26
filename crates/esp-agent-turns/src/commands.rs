//! The typed command parser that `#[derive(TurnCommands)]` generates, the vocabularies that
//! replace it at run time, and the handler adapter.

use core::fmt;
use core::marker::PhantomData;

use esp_agent_entity_resolution::_private::trim_target_suffix;
use esp_agent_entity_resolution::{TargetLookup, TargetMatch};
use esp_agent_model::Embedder;
use esp_agent_ranking::{LexicalConfig, LexicalIndex, Ranking, SearchError};

use crate::context::{Command, TargetSelector, TurnHandler, TurnQuery};
use crate::runtime_vocabulary::{RuntimeVocabulary, VocabularyError};
use crate::semantic::{
    Declared, ExactParse, PhraseRef, PhraseSpec, Phrases, build_lexical_index, check_ranking,
    has_literals, parse_turn, visit_words,
};

/// An action enum whose commands are declared next to its variants.
///
/// Derive it with `#[derive(TurnCommands)]`. Each variant that carries one or more
/// `#[command("..")]` patterns can be spelled by the user. A pattern is made of literals
/// and captures in braces, and must match the whole input:
///
/// * `{target}` captures the non-empty text that names the devices. It becomes
///   [`TargetSelector::Explicit`], or [`TargetSelector::Previous`] when it equals the word
///   configured with `#[commands(previous = "it")]` on the enum.
/// * `{field}` captures the text of a named field of the variant, which is converted with
///   the field type's [`FromStr`](core::str::FromStr). A value it rejects means the input is
///   not that command. Each field appears exactly once.
///
/// Literals match ignoring ASCII case. Outer whitespace and trailing sentence punctuation
/// of the input are ignored, and so is whitespace around a capture. Two captures need a
/// literal between them. When a literal occurs inside the text of a capture, every split
/// of the input is tried, and input that more than one pattern or split accepts is
/// declined as ambiguous. Variants without `#[command]` are skipped, so handwritten code
/// can construct them.
///
/// `#[commands(cancel("cancel", "never mind"))]` on the enum declares the phrases that
/// cancel a pending question, which [`CANCEL`](Self::CANCEL) holds.
///
/// `#[commands(drafts)]` also reads unfinished commands. It implements
/// [`DraftCommands`](crate::DraftCommands) and adds `parse_draft` to the enum, with a field
/// enum and a draft alias named after it, such as `ActionField` and `ActionDraft`.
///
/// If the manifest lists both the facade and the turns crate and enables only one, set
/// `#[commands(crate = ::esp_agent::turns)]` or `#[commands(crate = ::esp_agent_turns)]` on the
/// enum to select the enabled dependency. Use its local name for a renamed dependency.
///
/// The derive also implements [`NamedActions`](crate::NamedActions), so that a
/// [`RuntimeVocabulary`] can spell the same variants by name.
///
/// Exact parsing borrows the input and only allocates if a field parser does. Ranking
/// a non-exact turn allocates buffers for embeddings and capture binding. The derive
/// checks patterns on the build host and reports errors at compile time.
///
/// ```rust,ignore
/// #[derive(TurnCommands)]
/// #[commands(previous = "it", cancel("cancel", "never mind"))]
/// enum Action {
///     #[command("turn on {target}", "turn {target} on")]
///     TurnOn,
///     #[command("dim {target} to {level}%", "dim {target} to {level} percent")]
///     SetBrightness { level: Percent },
///     // Built by handwritten code.
///     BeginDim,
/// }
/// ```
pub trait TurnCommands: Sized {
    /// The phrases that cancel, normalized.
    ///
    /// [`handler`](Self::handler) and [`Vocabulary::derived`] match them against the whole
    /// input, ignoring ASCII case, outer whitespace, and trailing sentence punctuation.
    const CANCEL: &'static [&'static str] = &[];

    /// Extracts the command that spells all of `input`, or returns `None`.
    ///
    /// A handwritten [`TurnHandler::parse`] can call this method to recognize exact commands.
    fn parse_command(input: &str) -> Option<Command<'_, Self>>;

    /// The word that refers to the previous target, as `#[commands(previous = "..")]` sets it.
    #[doc(hidden)]
    const PREVIOUS: Option<&'static str> = None;

    /// The phrases of the action, which a turn ranks when the input is no exact command.
    #[doc(hidden)]
    const PHRASES: &'static [PhraseSpec] = &[];

    /// Like [`parse_command`](Self::parse_command), and tells apart input that no phrase
    /// spells from input that more than one does.
    #[doc(hidden)]
    fn parse_exact(input: &str) -> ExactParse<'_, Self> {
        Self::parse_command(input).into()
    }

    /// Builds the action identified by [`PhraseSpec::action`] from the text of its fields.
    #[doc(hidden)]
    fn build_action(_action: usize, _fields: &[&str]) -> Option<Self> {
        None
    }

    /// Tells whether `text` converts to the field of an action.
    #[doc(hidden)]
    fn accepts_action(_action: usize, _field: usize, _text: &str) -> bool {
        false
    }

    /// Builds a [`TurnHandler`] that recognizes exact commands and ranks declared phrases
    /// for non-exact input when the similarity threshold permits. It looks up targets in
    /// `catalog` and forwards each command to `dispatch`.
    ///
    /// The catalog is any [`TargetLookup`], such as a
    /// [`TargetCatalog`](esp_agent_entity_resolution::TargetCatalog) that `targets!` declares,
    /// an [`EntityCatalog`](esp_agent_entity_resolution::EntityCatalog) that firmware fills at
    /// run time, or an [`EntityResolver`](esp_agent_entity_resolution::EntityResolver) that
    /// also resolves aliases and descriptions.
    ///
    /// The callback runs the action on the firmware's targets and its result is
    /// the turn's success or failure. For a dynamic catalog, the callback must reject IDs for
    /// targets that are no longer present: the conversation asks the catalog before it reuses a
    /// remembered ID, but a callback that acts on stale IDs is still a bug.
    fn handler<C, F, S, E>(
        catalog: &C,
        dispatch: F,
    ) -> impl TurnHandler<Self, Target = C::Target, Success = S, Error = E>
    where
        C: TargetLookup + ?Sized,
        F: FnMut(Self, &[C::Target]) -> Result<S, E>,
    {
        Handler {
            catalog,
            parse: Derived::<Self>(PhantomData),
            dispatch,
        }
    }
}

type Parser<T> = for<'a> fn(&'a str) -> Option<Command<'a, T>>;
type Classifier<T> = for<'a> fn(&'a str) -> ExactParse<'a, T>;

/// How a vocabulary reads input that one of its phrases spells whole.
enum Exact<T> {
    /// A parser that returns nothing for input it declines, whatever the reason.
    Plain(Parser<T>),
    /// A parser that tells ambiguous input from input it does not know.
    Classified(Classifier<T>),
}

impl<T> Clone for Exact<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Exact<T> {}

/// The declared phrases of a vocabulary and its cancel phrases, as a turn ranks them.
struct Ranked<T> {
    declared: Declared<T>,
    cancel: &'static [&'static str],
}

impl<T> Phrases<T> for Ranked<T> {
    fn count(&self) -> usize {
        self.declared.count()
    }

    fn phrase(&self, index: usize) -> PhraseRef<'_> {
        self.declared.phrase(index)
    }

    fn previous(&self) -> Option<&str> {
        Phrases::<T>::previous(&self.declared)
    }

    fn build(&self, action: usize, fields: &[&str]) -> Option<T> {
        self.declared.build(action, fields)
    }

    fn accepts(&self, action: usize, field: usize, text: &str) -> bool {
        Phrases::<T>::accepts(&self.declared, action, field, text)
    }

    fn cancel_count(&self) -> usize {
        self.cancel.len()
    }

    fn cancel_phrase(&self, index: usize) -> &str {
        self.cancel[index]
    }
}

/// The phrases of one language that spell the commands of an action enum.
///
/// Declare a vocabulary with [`vocabulary!`](crate::vocabulary) or use the derived patterns
/// from [`Vocabulary::derived`]. A vocabulary is `Copy`, and the macro expands to a
/// constant expression, so firmware can keep one per language in a `static`.
///
/// The generated matcher borrows the input without allocating. Field types'
/// [`FromStr`](core::str::FromStr) implementations and custom parsers passed to
/// [`Vocabulary::new`] can allocate.
pub struct Vocabulary<T> {
    parse: Exact<T>,
    cancel: &'static [&'static str],
    /// The phrases and constructors of a declared vocabulary. A handwritten parser has none.
    declared: Option<Declared<T>>,
    /// Whether these are the derived patterns of the action.
    derived: bool,
}

impl<T> Vocabulary<T> {
    /// Wraps a parser that extracts the command spelled by all of its input.
    #[must_use]
    pub const fn new(parse: fn(&str) -> Option<Command<'_, T>>) -> Self {
        Self {
            parse: Exact::Plain(parse),
            cancel: &[],
            declared: None,
            derived: false,
        }
    }

    /// Wraps a generated parser that tells ambiguous input from unknown input.
    #[doc(hidden)]
    #[must_use]
    pub const fn classified(parse: fn(&str) -> ExactParse<'_, T>) -> Self {
        Self {
            parse: Exact::Classified(parse),
            cancel: &[],
            declared: None,
            derived: false,
        }
    }

    /// Adds the phrases and constructors that a turn ranks.
    #[doc(hidden)]
    #[must_use]
    pub const fn declared(self, declared: Declared<T>) -> Self {
        Self {
            declared: Some(declared),
            ..self
        }
    }

    /// Replaces the phrases that cancel, which are none by default.
    ///
    /// The input is trimmed like it is for other phrases and then compared with each of
    /// `phrases`, ignoring ASCII case. [`vocabulary!`](crate::vocabulary) normalizes and
    /// checks its `cancel` phrases at build time, while this method does not: a phrase
    /// with outer whitespace or trailing sentence punctuation never matches.
    #[must_use]
    pub const fn with_cancel(self, phrases: &'static [&'static str]) -> Self {
        Self {
            cancel: phrases,
            ..self
        }
    }

    /// Extracts the command that spells all of `input`, or returns `None`.
    #[must_use]
    pub fn parse<'a>(&self, input: &'a str) -> Option<Command<'a, T>> {
        self.parse_exact(input).into_option()
    }

    fn parse_exact<'a>(&self, input: &'a str) -> ExactParse<'a, T> {
        match self.parse {
            Exact::Plain(parse) => parse(input).into(),
            Exact::Classified(parse) => parse(input),
        }
    }

    fn has_literals(&self) -> bool {
        self.declared
            .is_some_and(|declared| has_literals(&declared))
    }

    /// Extracts the command of one turn, or returns `None`.
    ///
    /// A handwritten [`TurnHandler::parse`] can delegate to it. A line that a phrase spells
    /// whole, and that no other phrase spells, is that phrase's command with the score
    /// `1.0`, exactly as [`parse`](Self::parse) reads it.
    ///
    /// If multiple phrases match exactly, the turn returns `None` immediately, whatever the
    /// ranking. A line with no exact match is ranked by meaning when the vocabulary was built by
    /// [`vocabulary!`](crate::vocabulary) or [`derived`](Self::derived). The words that `targets`
    /// knows are set aside, and the rest is compared with the literal words of every phrase.
    /// The ranking of `query` decides which phrase wins:
    ///
    /// * [`Ranking::semantic`](esp_agent_ranking::Ranking::semantic) picks the phrase with the
    ///   highest cosine similarity of the embeddings.
    /// * [`Ranking::word_overlap`](esp_agent_ranking::Ranking::word_overlap) picks the phrase
    ///   that shares the most words with the line, then the one with the highest cosine
    ///   similarity.
    /// * [`Ranking::lexical`](esp_agent_ranking::Ranking::lexical),
    ///   [`Ranking::hybrid`](esp_agent_ranking::Ranking::hybrid), and
    ///   [`Ranking::reciprocal_rank`](esp_agent_ranking::Ranking::reciprocal_rank) pick the
    ///   phrase with the best BM25 or fused score. They read the postings of the query, so the
    ///   turn returns [`SearchError::MissingLexicalIndex`](esp_agent_ranking::SearchError::MissingLexicalIndex)
    ///   without them.
    ///
    /// The cosine similarity of the winner must be at least `min_similarity`, whatever the
    /// ranking, and the turn reads its target and values from `input`. Each alias scores independently. Once a phrase wins,
    /// aliases for the same action and target mode can also bind its arguments. Phrases of
    /// different actions that share the best score decline the line, and so does a winner whose
    /// arguments are missing, invalid, or ambiguous: no weaker phrase is tried.
    ///
    /// `min_similarity` must be finite and within `0.0..=1.0`, and any other value returns
    /// `None`. A minimum of `1.0` accepts exact commands only. A vocabulary made by
    /// [`new`](Self::new) holds no phrases to rank, so it recognizes exact commands only.
    /// The generated exact matcher borrows the input. Field conversions and parsers passed
    /// to [`new`](Self::new) can allocate. Semantic ranking allocates temporary buffers.
    ///
    /// # Errors
    ///
    /// Returns the [`SearchError`] of a ranking that cannot run, before the input is read: a
    /// weight that is not a finite number between 0 and 1, word overlap without phrase
    /// literals, or a lexical or hybrid ranking without matching postings in `query`.
    pub fn parse_turn<'a>(
        &self,
        input: &'a str,
        embedder: &Embedder,
        min_similarity: f32,
        query: &TurnQuery<'_>,
        targets: &(impl TargetLookup + ?Sized),
    ) -> Result<Option<Command<'a, T>>, SearchError> {
        parse_turn(
            || self.parse_exact(input),
            &Ranked {
                declared: self.declared.unwrap_or(Declared::none()),
                cancel: self.cancel,
            },
            input,
            embedder,
            min_similarity,
            query,
            targets,
        )
    }

    /// Builds the BM25 postings that the lexical and hybrid rankings read.
    ///
    /// The index holds one row for each command phrase, in phrase order, whose text is the
    /// literal words of the phrase, followed by one row for each cancel phrase. A handwritten
    /// [`TurnHandler`] passes it to its turns with
    /// [`TurnQuery::with_lexical_index`](crate::TurnQuery::with_lexical_index). A
    /// [`CommandHandler`](crate::CommandHandler) builds and keeps its own postings, through
    /// [`with_lexical_index`](crate::CommandHandler::with_lexical_index), which takes a
    /// [`LexicalConfig`].
    ///
    /// # Errors
    ///
    /// Returns [`VocabularyError::OutOfMemory`] when a reservation fails.
    pub fn build_lexical_index(
        &self,
        config: LexicalConfig,
    ) -> Result<LexicalIndex, VocabularyError> {
        build_lexical_index(
            &Ranked {
                declared: self.declared.unwrap_or(Declared::none()),
                cancel: self.cancel,
            },
            config,
        )
        .map_err(|_| VocabularyError::OutOfMemory)
    }

    /// Visits every word of the command and cancel phrases.
    ///
    /// A handwritten [`TurnHandler::visit_words`] can delegate to it.
    pub fn visit_words(&self, visit: &mut dyn FnMut(&str)) {
        let phrases = Ranked {
            declared: self.declared.unwrap_or(Declared::none()),
            cancel: self.cancel,
        };
        visit_words(&phrases, visit);
    }

    /// Returns whether all of `input` is one of the cancel phrases.
    #[must_use]
    pub fn cancels(&self, input: &str) -> bool {
        is_cancel(self.cancel.iter().copied(), input)
    }
}

impl<T: TurnCommands> Vocabulary<T> {
    /// Wraps the action's [`TurnCommands::parse_command`] and [`TurnCommands::CANCEL`] as a
    /// vocabulary.
    ///
    /// Pass it to [`CommandHandler::new`] to start with that parser, or to
    /// [`CommandHandler::set_vocabulary`] to restore it after switching languages.
    #[must_use]
    pub const fn derived() -> Self {
        let mut vocabulary = Self::classified(T::parse_exact);
        vocabulary.derived = true;
        vocabulary.with_cancel(T::CANCEL).declared(Declared {
            previous: T::PREVIOUS,
            phrases: T::PHRASES,
            build: |(action, fields)| T::build_action(action, fields),
            accepts: |(action, field, text)| T::accepts_action(action, field, text),
        })
    }
}

impl<T> Clone for Vocabulary<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Vocabulary<T> {}

impl<T> fmt::Debug for Vocabulary<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Vocabulary").finish_non_exhaustive()
    }
}

/// The vocabulary that a [`CommandHandler`] parses with, compiled or built at run time.
///
/// Both a [`Vocabulary`] and a [`RuntimeVocabulary`] convert into it, so the methods of
/// [`CommandHandler`] accept either.
pub struct ActiveVocabulary<T>(Source<T>);

enum Source<T> {
    Compiled(Vocabulary<T>),
    Runtime(RuntimeVocabulary<T>),
}

impl<T> ActiveVocabulary<T> {
    /// Extracts the command that spells all of `input`, or returns `None`.
    #[must_use]
    pub fn parse<'a>(&self, input: &'a str) -> Option<Command<'a, T>> {
        match &self.0 {
            Source::Compiled(words) => words.parse(input),
            Source::Runtime(words) => words.parse(input),
        }
    }

    /// Extracts the command of one turn, or returns `None`.
    ///
    /// See [`Vocabulary::parse_turn`].
    ///
    /// # Errors
    ///
    /// Returns the [`SearchError`] of a ranking that cannot run, as
    /// [`Vocabulary::parse_turn`] describes.
    pub fn parse_turn<'a>(
        &self,
        input: &'a str,
        embedder: &Embedder,
        min_similarity: f32,
        query: &TurnQuery<'_>,
        targets: &(impl TargetLookup + ?Sized),
    ) -> Result<Option<Command<'a, T>>, SearchError> {
        match &self.0 {
            Source::Compiled(words) => {
                words.parse_turn(input, embedder, min_similarity, query, targets)
            }
            Source::Runtime(words) => {
                words.parse_turn(input, embedder, min_similarity, query, targets)
            }
        }
    }

    /// Builds the BM25 postings that the lexical and hybrid rankings read.
    ///
    /// The index holds one row for each command phrase, in phrase order, whose text is the
    /// literal words of the phrase, followed by one row for each cancel phrase. A handwritten
    /// [`TurnHandler`] passes it to its turns with
    /// [`TurnQuery::with_lexical_index`](crate::TurnQuery::with_lexical_index). A
    /// [`CommandHandler`](crate::CommandHandler) builds and keeps its own postings, through
    /// [`with_lexical_index`](crate::CommandHandler::with_lexical_index), which takes a
    /// [`LexicalConfig`].
    ///
    /// # Errors
    ///
    /// Returns [`VocabularyError::OutOfMemory`] when a reservation fails.
    pub fn build_lexical_index(
        &self,
        config: LexicalConfig,
    ) -> Result<LexicalIndex, VocabularyError> {
        match &self.0 {
            Source::Compiled(words) => words.build_lexical_index(config),
            Source::Runtime(words) => words.build_lexical_index(config),
        }
    }

    /// Returns whether these are the derived patterns of the action.
    fn is_derived(&self) -> bool {
        matches!(&self.0, Source::Compiled(words) if words.derived)
    }

    /// Returns whether there are command phrase literals for word overlap to rank.
    fn has_literals(&self) -> bool {
        match &self.0 {
            Source::Compiled(words) => words.has_literals(),
            Source::Runtime(words) => has_literals(words),
        }
    }

    /// Visits every word of the command and cancel phrases.
    pub fn visit_words(&self, visit: &mut dyn FnMut(&str)) {
        match &self.0 {
            Source::Compiled(words) => words.visit_words(visit),
            Source::Runtime(words) => words.visit_words(visit),
        }
    }

    /// Returns whether all of `input` is one of the cancel phrases.
    #[must_use]
    pub fn cancels(&self, input: &str) -> bool {
        match &self.0 {
            Source::Compiled(words) => words.cancels(input),
            Source::Runtime(words) => words.cancels(input),
        }
    }
}

impl<T> From<Vocabulary<T>> for ActiveVocabulary<T> {
    fn from(vocabulary: Vocabulary<T>) -> Self {
        Self(Source::Compiled(vocabulary))
    }
}

impl<T> From<RuntimeVocabulary<T>> for ActiveVocabulary<T> {
    fn from(vocabulary: RuntimeVocabulary<T>) -> Self {
        Self(Source::Runtime(vocabulary))
    }
}

impl<T> fmt::Debug for ActiveVocabulary<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut tuple = formatter.debug_tuple("ActiveVocabulary");
        match &self.0 {
            Source::Compiled(words) => tuple.field(words),
            Source::Runtime(words) => tuple.field(words),
        };
        tuple.finish()
    }
}

/// A [`TurnHandler`] whose vocabulary can change between turns.
///
/// It parses with its current [`ActiveVocabulary`], so firmware can switch the command language
/// between turns while the [`Conversation`](crate::Conversation) keeps the conversation memory. Its
/// vocabulary also holds the cancel phrases, and [`with_cancel`](Self::with_cancel) adds firmware
/// work to run on each cancel.
///
/// The `INDEXED` parameter is set by [`with_lexical_index`](CommandHandler::with_lexical_index).
/// An indexed handler uses [`try_set_vocabulary`](CommandHandler::try_set_vocabulary) to
/// replace its vocabulary, and an unindexed handler uses [`set_vocabulary`](CommandHandler::set_vocabulary).
pub struct CommandHandler<'c, T, F, C: ?Sized, G = fn(Option<T>), const INDEXED: bool = false> {
    handler: Handler<'c, C, ActiveVocabulary<T>, F>,
    cancel: Option<G>,
    /// The postings of the vocabulary, when the handler serves lexical and hybrid rankings.
    lexical: Option<LexicalIndex>,
}

impl<'c, T, F, C: TargetLookup + ?Sized> CommandHandler<'c, T, F, C> {
    /// Creates a handler that parses with the supplied vocabulary.
    ///
    /// The vocabulary is a [`Vocabulary`] or a [`RuntimeVocabulary`].
    ///
    /// Like [`TurnCommands::handler`], it accepts any [`TargetLookup`] and forwards every
    /// dispatch to `dispatch`. A unique exact command skips embedding. The handler ranks
    /// phrases only when a non-exact turn qualifies for semantic matching. The callback
    /// must reject removed devices, since a previous-target command can reuse a
    /// remembered ID without a new lookup.
    pub fn new<S, E>(
        catalog: &'c C,
        vocabulary: impl Into<ActiveVocabulary<T>>,
        dispatch: F,
    ) -> Self
    where
        F: FnMut(T, &[C::Target]) -> Result<S, E>,
    {
        Self {
            handler: Handler {
                catalog,
                parse: vocabulary.into(),
                dispatch,
            },
            cancel: None,
            lexical: None,
        }
    }
}

impl<'c, T, F, C: TargetLookup + ?Sized, G, const INDEXED: bool>
    CommandHandler<'c, T, F, C, G, INDEXED>
{
    /// Runs `hook` each time the user cancels, replacing any previous hook.
    ///
    /// The hook does what [`TurnHandler::on_cancel`] does. The conversation calls it once for each
    /// cancel phrase, after it has already dropped its own pending question, and passes that
    /// question's action, or `None` when nothing was pending. Only clean up state that the firmware
    /// owns: neither the hook nor the code handling
    /// [`TurnOutcome::Cancelled`](crate::TurnOutcome::Cancelled) should call
    /// [`Conversation::cancel`](crate::Conversation::cancel) or
    /// [`Conversation::forget`](crate::Conversation::forget). The conversation's question is
    /// already gone, and `forget` would also drop the remembered targets that a cancel keeps.
    #[must_use]
    pub fn with_cancel<H>(self, hook: H) -> CommandHandler<'c, T, F, C, H, INDEXED>
    where
        H: FnMut(Option<T>),
    {
        CommandHandler {
            handler: self.handler,
            cancel: Some(hook),
            lexical: self.lexical,
        }
    }

    /// Returns the postings of the vocabulary, when the handler holds them.
    #[must_use]
    pub const fn lexical_index(&self) -> Option<&LexicalIndex> {
        self.lexical.as_ref()
    }
    /// Builds the BM25 postings of the current vocabulary, so that a turn can rank with
    /// [`Ranking::lexical`](esp_agent_ranking::Ranking::lexical) or
    /// [`Ranking::hybrid`](esp_agent_ranking::Ranking::hybrid).
    ///
    /// The handler keeps the postings with its vocabulary. A later
    /// [`try_set_vocabulary`](CommandHandler::try_set_vocabulary) rebuilds them with the same
    /// configuration.
    ///
    /// # Errors
    ///
    /// Returns [`VocabularyError::OutOfMemory`] when a reservation fails.
    pub fn with_lexical_index(
        self,
        config: LexicalConfig,
    ) -> Result<CommandHandler<'c, T, F, C, G, true>, VocabularyError> {
        let lexical = self.handler.parse.build_lexical_index(config)?;
        Ok(CommandHandler {
            handler: self.handler,
            cancel: self.cancel,
            lexical: Some(lexical),
        })
    }
}

impl<T, F, C: TargetLookup + ?Sized, G> CommandHandler<'_, T, F, C, G> {
    /// Replaces the phrases the handler understands from the next turn on.
    ///
    /// Only phrases in the new vocabulary participate in ranking. Wording from the old
    /// vocabulary can still match a new phrase as a paraphrase. The conversation keeps the
    /// remembered targets and any pending question.
    /// A replaced [`RuntimeVocabulary`] is dropped, which frees its heap.
    ///
    /// An indexed handler uses [`try_set_vocabulary`](CommandHandler::try_set_vocabulary).
    ///
    /// ```compile_fail
    /// use esp_agent_entity_resolution::TargetCatalog;
    /// use esp_agent_turns::{CommandHandler, Vocabulary};
    ///
    /// fn replace<T, F>(
    ///     handler: &mut CommandHandler<'_, T, F, TargetCatalog<u32>, fn(Option<T>), true>,
    ///     vocabulary: Vocabulary<T>,
    /// ) {
    ///     handler.set_vocabulary(vocabulary);
    /// }
    /// ```
    pub fn set_vocabulary(&mut self, vocabulary: impl Into<ActiveVocabulary<T>>) {
        self.handler.parse = vocabulary.into();
    }
}

impl<T, F, C: TargetLookup + ?Sized, G> CommandHandler<'_, T, F, C, G, true> {
    /// Replaces the vocabulary and its postings for the next turn.
    ///
    /// The new postings are built with the same configuration. The conversation keeps the
    /// remembered targets and any pending question.
    ///
    /// # Errors
    ///
    /// Returns [`VocabularyError::OutOfMemory`] when a reservation fails, and the handler keeps
    /// its previous vocabulary and postings.
    pub fn try_set_vocabulary(
        &mut self,
        vocabulary: impl Into<ActiveVocabulary<T>>,
    ) -> Result<(), VocabularyError> {
        let vocabulary = vocabulary.into();
        let config = self.postings().config();
        let lexical = vocabulary.build_lexical_index(config)?;
        self.lexical = Some(lexical);
        self.handler.parse = vocabulary;
        Ok(())
    }

    fn postings(&self) -> &LexicalIndex {
        self.lexical
            .as_ref()
            .expect("an indexed handler has postings")
    }
}

impl<T, F, C: fmt::Debug + ?Sized, G, const INDEXED: bool> fmt::Debug
    for CommandHandler<'_, T, F, C, G, INDEXED>
{
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CommandHandler")
            .field("catalog", &self.handler.catalog)
            .field("vocabulary", &self.handler.parse)
            .finish_non_exhaustive()
    }
}

impl<T, F, C, G, S, E, const INDEXED: bool> TurnHandler<T>
    for CommandHandler<'_, T, F, C, G, INDEXED>
where
    C: TargetLookup + ?Sized,
    F: FnMut(T, &[C::Target]) -> Result<S, E>,
    G: FnMut(Option<T>),
{
    type Target = C::Target;
    type Success = S;
    type Error = E;

    fn parse<'a>(
        &self,
        input: &'a str,
        embedder: &Embedder,
        min_similarity: f32,
        query: &TurnQuery<'_>,
    ) -> Result<Option<Command<'a, T>>, SearchError> {
        match &self.lexical {
            Some(postings) => {
                let query = query.with_owned_lexical_index(postings);
                self.handler.parse(input, embedder, min_similarity, &query)
            }
            None => self.handler.parse(input, embedder, min_similarity, query),
        }
    }

    fn check_ranking(&self, ranking: Ranking) -> Result<(), SearchError> {
        check_ranking(ranking, || self.handler.parse.has_literals(), INDEXED)
    }

    fn cancels(&self, input: &str) -> bool {
        self.handler.cancels(input)
    }

    fn reads_derived_patterns(&self) -> bool {
        self.handler.parse.is_derived()
    }

    fn on_cancel(&mut self, pending: Option<T>) {
        if let Some(hook) = &mut self.cancel {
            hook(pending);
        }
    }

    fn resolve_targets(&self, selector: &str) -> TargetMatch<Self::Target> {
        self.handler.resolve_targets(selector)
    }

    fn visit_words(&self, visit: &mut dyn FnMut(&str)) {
        self.handler.visit_words(visit);
    }

    fn names_target(&self, selector: &str) -> bool {
        self.handler.names_target(selector)
    }

    fn recognizes_target(&self, selector: &str) -> bool {
        self.handler.recognizes_target(selector)
    }

    fn target_available(&self, target: Self::Target) -> bool {
        self.handler.target_available(target)
    }

    fn matches_target_name(&self, target: Self::Target, reply: &str) -> bool {
        self.handler.matches_target_name(target, reply)
    }

    fn matches_target(&self, target: Self::Target, reply: &str) -> bool {
        self.handler.matches_target(target, reply)
    }

    fn dispatch(&mut self, action: T, targets: &[Self::Target]) -> Result<S, E> {
        self.handler.dispatch(action, targets)
    }
}

/// Shares catalog and dispatch handling, storing nothing for the derived phrases.
struct Handler<'c, C: ?Sized, P, F> {
    catalog: &'c C,
    parse: P,
    dispatch: F,
}

/// What [`Handler`] parses with: the derived patterns or the vocabulary of a
/// [`CommandHandler`].
trait ParseInput<T> {
    fn parse_input<'a, C: TargetLookup + ?Sized>(
        &self,
        input: &'a str,
        embedder: &Embedder,
        min_similarity: f32,
        query: &TurnQuery<'_>,
        targets: &C,
    ) -> Result<Option<Command<'a, T>>, SearchError>;

    fn cancels_input(&self, input: &str) -> bool;

    fn visit_input_words(&self, visit: &mut dyn FnMut(&str));

    fn has_literals(&self) -> bool;
}

/// The patterns and cancel phrases that `#[derive(TurnCommands)]` declares.
struct Derived<T>(PhantomData<fn() -> T>);

impl<T: TurnCommands> ParseInput<T> for Derived<T> {
    fn parse_input<'a, C: TargetLookup + ?Sized>(
        &self,
        input: &'a str,
        embedder: &Embedder,
        min_similarity: f32,
        query: &TurnQuery<'_>,
        targets: &C,
    ) -> Result<Option<Command<'a, T>>, SearchError> {
        Vocabulary::<T>::derived().parse_turn(input, embedder, min_similarity, query, targets)
    }

    fn cancels_input(&self, input: &str) -> bool {
        is_cancel(T::CANCEL.iter().copied(), input)
    }

    fn visit_input_words(&self, visit: &mut dyn FnMut(&str)) {
        Vocabulary::<T>::derived().visit_words(visit);
    }

    fn has_literals(&self) -> bool {
        Vocabulary::<T>::derived().has_literals()
    }
}

impl<T> ParseInput<T> for ActiveVocabulary<T> {
    fn parse_input<'a, C: TargetLookup + ?Sized>(
        &self,
        input: &'a str,
        embedder: &Embedder,
        min_similarity: f32,
        query: &TurnQuery<'_>,
        targets: &C,
    ) -> Result<Option<Command<'a, T>>, SearchError> {
        self.parse_turn(input, embedder, min_similarity, query, targets)
    }

    fn cancels_input(&self, input: &str) -> bool {
        self.cancels(input)
    }

    fn visit_input_words(&self, visit: &mut dyn FnMut(&str)) {
        self.visit_words(visit);
    }

    fn has_literals(&self) -> bool {
        self.has_literals()
    }
}

impl<C, T, P, F, S, E> TurnHandler<T> for Handler<'_, C, P, F>
where
    C: TargetLookup + ?Sized,
    P: ParseInput<T>,
    F: FnMut(T, &[C::Target]) -> Result<S, E>,
{
    type Target = C::Target;
    type Success = S;
    type Error = E;

    fn parse<'a>(
        &self,
        input: &'a str,
        embedder: &Embedder,
        min_similarity: f32,
        query: &TurnQuery<'_>,
    ) -> Result<Option<Command<'a, T>>, SearchError> {
        self.parse
            .parse_input(input, embedder, min_similarity, query, self.catalog)
    }

    fn check_ranking(&self, ranking: Ranking) -> Result<(), SearchError> {
        check_ranking(ranking, || self.parse.has_literals(), false)
    }

    fn cancels(&self, input: &str) -> bool {
        self.parse.cancels_input(input)
    }

    fn resolve_targets(&self, selector: &str) -> TargetMatch<Self::Target> {
        self.catalog.resolve_targets(selector)
    }

    fn visit_words(&self, visit: &mut dyn FnMut(&str)) {
        self.parse.visit_input_words(visit);
        self.catalog.visit_words(visit);
    }

    fn names_target(&self, selector: &str) -> bool {
        self.catalog.contains_exact_selector(selector)
    }

    fn recognizes_target(&self, selector: &str) -> bool {
        self.catalog.recognizes_selector(selector)
    }

    fn target_available(&self, target: Self::Target) -> bool {
        self.catalog.target_available(target)
    }

    fn matches_target_name(&self, target: Self::Target, reply: &str) -> bool {
        self.catalog.matches_target_name(target, reply)
    }

    fn matches_target(&self, target: Self::Target, reply: &str) -> bool {
        self.catalog.matches_target(target, reply)
    }

    fn dispatch(&mut self, action: T, targets: &[Self::Target]) -> Result<S, E> {
        (self.dispatch)(action, targets)
    }
}

/// Returns whether all of `input` is one of the normalized cancel `phrases`.
pub(crate) fn is_cancel<'a>(phrases: impl IntoIterator<Item = &'a str>, input: &str) -> bool {
    let input = trim_vocabulary(input);
    phrases
        .into_iter()
        .any(|phrase| phrase.eq_ignore_ascii_case(input))
}

/// Removes outer whitespace and trailing sentence punctuation.
#[must_use]
pub fn trim_sentence(text: &str) -> &str {
    text.trim().trim_end_matches(['.', '!', '?']).trim_end()
}

/// Removes leading whitespace and a trailing run of whitespace and sentence punctuation.
#[must_use]
pub fn trim_vocabulary(text: &str) -> &str {
    trim_target_suffix(text.trim_start())
}

/// Maps the text of a `{target}` capture to a selector.
#[must_use]
pub fn selector<'a>(target: &'a str, previous: Option<&str>) -> TargetSelector<'a> {
    if let Some(word) = previous
        && let Some((head, suffix)) = target.split_at_checked(word.len())
        && head.eq_ignore_ascii_case(word)
        && trim_target_suffix(suffix).is_empty()
    {
        TargetSelector::Previous
    } else {
        TargetSelector::Explicit(target)
    }
}

/// The generated parser's decision after validating a capture.
#[derive(Debug)]
pub enum CaptureMatch {
    /// Skip splits that start with this capture.
    Reject,
    /// Examine the next capture or another possible split.
    Accept,
    /// Stop because a second complete match was found.
    Ambiguous,
}

/// Visits captures in pattern order and returns whether the visitor found ambiguity.
///
/// The first and last literals anchor the input. Each interior literal delimits a capture.
/// At most eight captures can be declared, so the search needs bounded stack space.
pub fn split<'a>(
    input: &'a str,
    literals: &[&str],
    mut visit: impl FnMut(usize, &'a str) -> CaptureMatch,
) -> bool {
    let [first, inner @ .., last] = literals else {
        return false;
    };
    let Some(body) = strip_prefix(input, first).and_then(|rest| strip_suffix(rest, last)) else {
        return false;
    };
    // Each active capture remembers where it begins and where to resume looking for
    // its delimiter after visiting the next capture.
    let mut positions = [(0, 0); 8];
    if inner.len() >= positions.len() {
        return false;
    }
    let mut depth = 0;
    loop {
        let (start, cursor) = positions[depth];
        if let Some(delimiter) = inner.get(depth) {
            if let Some((offset, ch)) = body[cursor..]
                .char_indices()
                .find(|(offset, _)| starts_with(&body[cursor + offset..], delimiter))
            {
                let end = cursor + offset;
                positions[depth].1 = end + ch.len_utf8();
                let part = body[start..end].trim();
                if !part.is_empty() && matches!(visit(depth, part), CaptureMatch::Accept) {
                    depth += 1;
                    let next = end + delimiter.len();
                    positions[depth] = (next, next);
                }
                continue;
            }
        } else {
            let part = body[start..].trim();
            if !part.is_empty() && matches!(visit(depth, part), CaptureMatch::Ambiguous) {
                return true;
            }
        }
        let Some(parent) = depth.checked_sub(1) else {
            return false;
        };
        depth = parent;
    }
}

fn starts_with(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn strip_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    starts_with(text, prefix).then(|| &text[prefix.len()..])
}

fn strip_suffix<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let start = text.len().checked_sub(suffix.len())?;
    text.get(start..)?
        .eq_ignore_ascii_case(suffix)
        .then(|| &text[..start])
}
