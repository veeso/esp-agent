//! Checks that a turn ranks the command phrases with the query of the caller: its ranking, its
//! filter, and its hint.

use core::convert::Infallible;
use std::cell::Cell;

use esp_agent_entity_resolution::{TargetCatalog, TargetMatch};
use esp_agent_model::{Model, cosine_similarity, model};
use esp_agent_ranking::_private::{Ranked, Ties, rank_rows};
use esp_agent_ranking::{
    LexicalConfig, LexicalIndex, LexicalScratch, Predicate, Query, Ranking, SearchError,
};
use esp_agent_turns::{
    Command, CommandCandidate, CommandHandler, Conversation, Embedder, RuntimeVocabulary,
    TargetSelector, TurnCommands, TurnHandler, TurnOutcome, TurnQuery, Vocabulary, targets,
};

type TargetId = u32;

static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");

static LIGHTS: TargetCatalog<TargetId> = targets! {
    device Lights = 1, "the lights" {}
};

const LIGHTS_ID: TargetId = 1;

// ANCHOR: lamp_filter
/// The cue words decide: a line that says "on" needs a phrase that says "on", and the same for
/// "off". Both cues together exclude all commands. Without a cue, ranking chooses.
fn lamp_filter(candidate: &CommandCandidate<'_>) -> bool {
    match (
        candidate.intent_contains("on"),
        candidate.intent_contains("off"),
    ) {
        (true, true) => false,
        (true, false) => candidate.phrase_contains("on"),
        (false, true) => candidate.phrase_contains("off"),
        (false, false) => true,
    }
}
// ANCHOR_END: lamp_filter

#[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it")]
enum Lamp {
    #[command("switch {target} on")]
    On,
    #[command("turn off {target}")]
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it")]
enum Swapped {
    #[command("turn on {target}")]
    On,
    #[command("switch {target} off")]
    Off,
}

type Done<T> = (T, Vec<TargetId>);
type Handler<T, const INDEXED: bool = false> = CommandHandler<
    'static,
    T,
    fn(T, &[TargetId]) -> Result<Done<T>, Infallible>,
    TargetCatalog<TargetId>,
    fn(Option<T>),
    INDEXED,
>;
type Outcome<T> = TurnOutcome<Done<T>, Infallible, TargetId>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it")]
enum Reversed {
    #[command("turn off {target}")]
    Off,
    #[command("switch {target} on")]
    On,
}

fn dispatch<T>(action: T, targets: &[TargetId]) -> Result<Done<T>, Infallible> {
    Ok((action, targets.to_vec()))
}

/// A handler over the derived phrases, without postings.
fn plain<T: TurnCommands>() -> Handler<T> {
    CommandHandler::new(&LIGHTS, Vocabulary::<T>::derived(), dispatch::<T> as _)
}

/// A handler over the derived phrases, with postings.
fn indexed<T: TurnCommands>() -> Handler<T, true> {
    plain::<T>()
        .with_lexical_index(LexicalConfig::default())
        .unwrap()
}

fn embedder() -> Embedder {
    Embedder::new(USEM)
}

fn conversation<T>() -> Conversation<T, TargetId> {
    Conversation::builder(embedder()).context(2).build()
}

fn turn<T: TurnCommands, F, H, const INDEXED: bool>(
    conversation: &mut Conversation<T, TargetId>,
    handler: &mut Handler<T, INDEXED>,
    query: Query<'_, CommandCandidate<'static>, F, H, CommandCandidate<'static>>,
    min_similarity: f32,
) -> Outcome<T>
where
    F: for<'c> Predicate<CommandCandidate<'c>>,
    H: for<'c> Predicate<CommandCandidate<'c>>,
{
    conversation.turn(query, min_similarity, handler).unwrap()
}

/// Runs one turn on a fresh conversation.
fn once<T: TurnCommands, F, H, const INDEXED: bool>(
    handler: &mut Handler<T, INDEXED>,
    query: Query<'_, CommandCandidate<'static>, F, H, CommandCandidate<'static>>,
    min_similarity: f32,
) -> Outcome<T>
where
    F: for<'c> Predicate<CommandCandidate<'c>>,
    H: for<'c> Predicate<CommandCandidate<'c>>,
{
    turn(&mut conversation(), handler, query, min_similarity)
}

fn hybrid() -> Ranking {
    Ranking::hybrid(0.7)
}

fn lamp(
    query: &str,
) -> Query<
    '_,
    CommandCandidate<'static>,
    esp_agent_ranking::Unset,
    esp_agent_ranking::Unset,
    CommandCandidate<'static>,
> {
    Query::new(query)
}

#[test]
fn spec_hypotheses_reproduce_with_the_firmware_model() {
    let embedder = embedder();
    let cosine = |a: &str, b: &str| cosine_similarity(&embedder.embed(a), &embedder.embed(b));
    let near = |left: f32, right: f32| (left - right).abs() < 5e-4;

    // After "the lights" is removed, meaning favors On over Off, and "turn on" is a loose match.
    assert!(near(cosine("switch off", "switch on"), 0.918));
    assert!(near(cosine("switch off", "turn off"), 0.652));
    assert!(near(cosine("turn on", "switch on"), 0.453));

    // Hybrid ranking alone does not understand opposites: the full phrases tie on BM25 and
    // the fused score still favors On.
    let rows = ["switch the lights on", "turn off the lights"];
    let line = "switch the lights off";
    let mut postings = LexicalIndex::new(LexicalConfig::default());
    for row in rows {
        postings.insert(row);
    }
    let line_vector = embedder.embed(line);
    let scores = |ranking| {
        let mut ranked: Vec<Ranked> = Vec::new();
        rank_rows(
            rows.len(),
            Some((&postings, line)),
            ranking,
            |row| {
                Some(cosine_similarity(&line_vector, &embedder.embed(rows[row])).clamp(-1.0, 1.0))
            },
            |_| true,
            |_| false,
            Ties::Shared,
            &mut LexicalScratch::new(),
            &mut ranked,
        )
        .unwrap();
        ranked.sort_by_key(|ranked| ranked.row);
        ranked.iter().map(|ranked| ranked.score).collect::<Vec<_>>()
    };
    let bm25 = scores(Ranking::lexical());
    assert!(near(bm25[0], 1.058) && bm25[0] == bm25[1]);
    let fused = scores(hybrid());
    assert!(near(fused[0], 0.965) && near(fused[1], 0.855));
}

#[test]
fn lamp_example_turns_off_the_lights() {
    let mut conversation = conversation();
    // ANCHOR: lamp_turn
    let mut handler = CommandHandler::new(
        &LIGHTS,
        Vocabulary::<Lamp>::derived(),
        |action, lights: &[TargetId]| Ok::<_, Infallible>((action, lights.to_vec())),
    )
    .with_lexical_index(LexicalConfig::default())
    .unwrap();
    let query = Query::new("switch the lights off")
        .with_ranking(Ranking::hybrid(0.7))
        .filter(lamp_filter);
    let outcome = conversation.turn(query, 0.4, &mut handler).unwrap();
    // ANCHOR_END: lamp_turn
    assert_eq!(outcome, TurnOutcome::Executed((Lamp::Off, vec![LIGHTS_ID])));
}

#[test]
fn inline_capturing_turn_predicates_accept_borrowed_candidates() {
    let excluded = String::from("on");
    let preferred = String::from("off");
    let hinted = Cell::new(false);
    let query = Query::new("switch the lights off")
        .with_ranking(Ranking::hybrid(0.7))
        .filter(|candidate: &CommandCandidate<'_>| !candidate.phrase_contains(&excluded))
        .hint(|candidate: &CommandCandidate<'_>| {
            let prefers = candidate.phrase_contains(&preferred);
            hinted.set(hinted.get() || prefers);
            prefers
        });
    assert_eq!(
        conversation().turn(query, 0.4, &mut indexed::<Lamp>()),
        Ok(TurnOutcome::Executed((Lamp::Off, vec![LIGHTS_ID])))
    );
    assert!(hinted.get());
}

#[test]
fn lamp_filter_selects_off_in_either_phrase_order() {
    for ranking in [hybrid(), Ranking::semantic()] {
        let query = || lamp("switch the lights off").with_ranking(ranking);
        // The ranking alone picks On, which is the opposite of what was said.
        let mut declared = indexed::<Lamp>();
        assert_eq!(
            once(&mut declared, query(), 0.4),
            TurnOutcome::Executed((Lamp::On, vec![LIGHTS_ID])),
            "{ranking:?}"
        );
        assert_eq!(
            once(&mut declared, query().filter(lamp_filter), 0.4),
            TurnOutcome::Executed((Lamp::Off, vec![LIGHTS_ID])),
            "{ranking:?}"
        );
        // The same phrases declared in the other order.
        let mut reversed = indexed::<Reversed>();
        assert_eq!(
            once(&mut reversed, query().filter(lamp_filter), 0.4),
            TurnOutcome::Executed((Reversed::Off, vec![LIGHTS_ID])),
            "{ranking:?}"
        );
        // The swapped wording spells the line exactly.
        let mut swapped = indexed::<Swapped>();
        let filter_called = Cell::new(false);
        let hint_called = Cell::new(false);
        let exact = query()
            .filter(|_| {
                filter_called.set(true);
                false
            })
            .hint(|_| {
                hint_called.set(true);
                true
            });
        assert_eq!(
            once(&mut swapped, exact, 0.4),
            TurnOutcome::Executed((Swapped::Off, vec![LIGHTS_ID])),
            "{ranking:?}"
        );
        assert!(!filter_called.get(), "{ranking:?}");
        assert!(!hint_called.get(), "{ranking:?}");
    }
}

#[test]
fn lamp_filter_recognizes_cues_next_to_punctuation_in_both_phrase_orders() {
    let mut declared = indexed::<Lamp>();
    let mut reversed = indexed::<Reversed>();
    for input in ["switch the lights (off)", "switch the lights off,"] {
        let query = || lamp(input).with_ranking(hybrid()).filter(lamp_filter);
        assert_eq!(
            once(&mut declared, query(), 0.4),
            TurnOutcome::Executed((Lamp::Off, vec![LIGHTS_ID])),
            "{input}"
        );
        assert_eq!(
            once(&mut reversed, query(), 0.4),
            TurnOutcome::Executed((Reversed::Off, vec![LIGHTS_ID])),
            "{input}"
        );
    }
}

#[test]
fn lamp_filter_recognizes_accented_cue_case_in_the_intent_and_phrase() {
    fn filter(candidate: &CommandCandidate<'_>) -> bool {
        !candidate.intent_contains("éteint") || candidate.phrase_contains("éteint")
    }

    let mut words = RuntimeVocabulary::<Lamp>::new();
    words.insert_explicit("On", "switch {target} on").unwrap();
    words
        .insert_explicit("Off", "turn off {target} ÉTEINT")
        .unwrap();
    let mut handler = runtime(words);
    for cue in ["éteint", "ÉTEINT", "Éteint"] {
        let line = format!("please switch the lights ({cue})");
        let query = lamp(&line).filter(filter);
        assert_eq!(
            once(&mut handler, query, 0.0),
            TurnOutcome::Executed((Lamp::Off, vec![LIGHTS_ID])),
            "{line}",
        );
    }
}

#[test]
fn lexical_rankings_reject_reordered_postings_from_another_vocabulary() {
    let words = Vocabulary::<Lamp>::derived();
    let config = LexicalConfig::default();
    let old = Vocabulary::<Reversed>::derived()
        .build_lexical_index(config)
        .unwrap();
    let current = words.build_lexical_index(config).unwrap();
    assert_eq!(old.len(), current.len());
    let line = "please switch the lights on";
    let embedder = embedder();
    for ranking in [Ranking::lexical(), hybrid()] {
        let query = TurnQuery::new(ranking);
        for (input, minimum) in [(line, 0.0), ("switch the lights on", 1.0)] {
            assert_eq!(
                words.parse_turn(
                    input,
                    &embedder,
                    minimum,
                    &query.with_lexical_index(&old),
                    &LIGHTS
                ),
                Err(SearchError::MismatchedLexicalIndex),
            );
        }
        assert_eq!(
            words
                .parse_turn(
                    line,
                    &embedder,
                    0.0,
                    &query.with_lexical_index(&current),
                    &LIGHTS
                )
                .unwrap()
                .unwrap()
                .action,
            Lamp::On,
        );
    }
}

#[test]
fn handwritten_delegate_can_opt_into_word_overlap_with_declared_phrases() {
    struct Delegate;

    impl TurnHandler<Lamp> for Delegate {
        type Target = TargetId;
        type Success = Done<Lamp>;
        type Error = Infallible;

        fn parse<'a>(
            &self,
            input: &'a str,
            embedder: &Embedder,
            min_similarity: f32,
            query: &TurnQuery<'_>,
        ) -> Result<Option<Command<'a, Lamp>>, SearchError> {
            Vocabulary::<Lamp>::derived().parse_turn(
                input,
                embedder,
                min_similarity,
                query,
                &LIGHTS,
            )
        }

        fn check_ranking(&self, ranking: Ranking) -> Result<(), SearchError> {
            ranking.validate()?;
            if ranking.needs_lexical_index() {
                return Err(SearchError::MissingLexicalIndex);
            }
            Ok(())
        }

        fn resolve_targets(&self, selector: &str) -> TargetMatch<TargetId> {
            LIGHTS.resolve_targets(selector)
        }

        fn matches_target(&self, target: TargetId, reply: &str) -> bool {
            LIGHTS.matches_target(target, reply)
        }

        fn dispatch(
            &mut self,
            action: Lamp,
            targets: &[TargetId],
        ) -> Result<Self::Success, Self::Error> {
            dispatch(action, targets)
        }
    }

    let query = lamp("please switch the lights on").with_ranking(Ranking::word_overlap());
    assert_eq!(
        conversation().turn(query, 0.0, &mut Delegate).unwrap(),
        TurnOutcome::Executed((Lamp::On, vec![LIGHTS_ID])),
    );
}

#[test]
fn handwritten_fallback_can_construct_and_test_a_candidate() {
    struct Handwritten;

    impl TurnHandler<Lamp> for Handwritten {
        type Target = TargetId;
        type Success = Done<Lamp>;
        type Error = Infallible;

        fn parse<'a>(
            &self,
            input: &'a str,
            _embedder: &Embedder,
            _min_similarity: f32,
            query: &TurnQuery<'_>,
        ) -> Result<Option<Command<'a, Lamp>>, SearchError> {
            let Some(intent) = input.strip_suffix(" the lights") else {
                return Ok(None);
            };
            let candidate = CommandCandidate::new(intent, "turn off", true);
            let accepted = query.accepts(&candidate);
            let preferred = query.prefers(&candidate);
            assert!(preferred);
            Ok(accepted.then_some(Command {
                action: Lamp::Off,
                target: TargetSelector::Explicit("the lights"),
            }))
        }

        fn resolve_targets(&self, selector: &str) -> TargetMatch<TargetId> {
            LIGHTS.resolve_targets(selector)
        }

        fn matches_target(&self, target: TargetId, reply: &str) -> bool {
            LIGHTS.matches_target(target, reply)
        }

        fn dispatch(
            &mut self,
            action: Lamp,
            targets: &[TargetId],
        ) -> Result<Self::Success, Self::Error> {
            dispatch(action, targets)
        }
    }

    for (cue, outcome) in [
        ("off", TurnOutcome::Executed((Lamp::Off, vec![LIGHTS_ID]))),
        ("on", TurnOutcome::Unrecognized),
    ] {
        let line = format!("please switch {cue} the lights");
        let query = Query::new(&line)
            .filter(lamp_filter)
            .hint(|candidate: &CommandCandidate<'_>| candidate.phrase_contains("off"));
        assert_eq!(
            conversation().turn(query, 0.4, &mut Handwritten),
            Ok(outcome)
        );
    }
}

#[test]
fn exact_only_vocabulary_rejects_bad_rankings_before_the_parser_runs() {
    thread_local! {
        static EXACT_CALLS: Cell<usize> = const { Cell::new(0) };
    }
    let words = Vocabulary::new(|input| {
        EXACT_CALLS.set(EXACT_CALLS.get() + 1);
        Lamp::parse_command(input)
    });
    let input = "switch the lights on";
    let embedder = embedder();
    for (ranking, expected) in [
        (Ranking::hybrid(f32::NAN), SearchError::InvalidWeight),
        (Ranking::word_overlap(), SearchError::UnsupportedRanking),
    ] {
        let result = words.parse_turn(input, &embedder, 1.0, &TurnQuery::new(ranking), &LIGHTS);
        assert_eq!(result.unwrap_err(), expected);
    }
    assert_eq!(EXACT_CALLS.get(), 0);
    assert!(
        words
            .parse_turn(
                input,
                &embedder,
                1.0,
                &TurnQuery::new(Ranking::semantic()),
                &LIGHTS
            )
            .unwrap()
            .is_some()
    );
    assert_eq!(EXACT_CALLS.get(), 1);

    let mut handler = CommandHandler::new(&LIGHTS, words, dispatch::<Lamp>);
    let result = conversation().turn(
        Query::new(input).with_ranking(Ranking::word_overlap()),
        1.0,
        &mut handler,
    );
    assert_eq!(result.unwrap_err(), SearchError::UnsupportedRanking);
    assert_eq!(EXACT_CALLS.get(), 1);
}

#[test]
fn word_overlap_requires_command_literals() {
    let mut words = RuntimeVocabulary::<Lamp>::new();
    words.insert_explicit("On", "{target}").unwrap();
    let mut handler: Handler<Lamp> = CommandHandler::new(&LIGHTS, words, dispatch::<Lamp> as _);
    let mut conversation = conversation();
    assert_eq!(
        conversation
            .turn(
                lamp("the lights").with_ranking(Ranking::word_overlap()),
                1.0,
                &mut handler
            )
            .unwrap_err(),
        SearchError::UnsupportedRanking,
    );
    assert_eq!(
        turn(&mut conversation, &mut handler, lamp("the lights"), 1.0),
        TurnOutcome::Executed((Lamp::On, vec![LIGHTS_ID])),
    );
}

#[test]
fn turn_on_needs_enough_meaning() {
    for ranking in [hybrid(), Ranking::semantic()] {
        let query = || {
            lamp("turn on the lights")
                .with_ranking(ranking)
                .filter(lamp_filter)
        };
        let mut handler = indexed::<Lamp>();
        assert_eq!(
            once(&mut handler, query(), 0.4),
            TurnOutcome::Executed((Lamp::On, vec![LIGHTS_ID]))
        );
        assert_eq!(once(&mut handler, query(), 0.6), TurnOutcome::Unrecognized);
    }
}

#[test]
fn conflicting_cues_abstain() {
    for ranking in [hybrid(), Ranking::semantic()] {
        let query = lamp("switch the lights on and off")
            .with_ranking(ranking)
            .filter(lamp_filter);
        assert_eq!(
            once(&mut indexed::<Lamp>(), query, 0.4),
            TurnOutcome::Unrecognized,
            "{ranking:?}"
        );
    }
}

#[test]
fn previous_target_follow_up_keeps_the_filter() {
    let mut handler = indexed::<Lamp>();
    let mut conversation = conversation();
    let query = |text| lamp(text).with_ranking(hybrid()).filter(lamp_filter);
    assert_eq!(
        turn(
            &mut conversation,
            &mut handler,
            query("switch the lights off"),
            0.4
        ),
        TurnOutcome::Executed((Lamp::Off, vec![LIGHTS_ID]))
    );
    assert_eq!(
        turn(&mut conversation, &mut handler, query("switch it off"), 0.4),
        TurnOutcome::Executed((Lamp::Off, vec![LIGHTS_ID]))
    );
}

#[test]
fn paraphrase_without_cues_ranks_by_meaning() {
    for ranking in [hybrid(), Ranking::semantic()] {
        let mut handler = indexed::<Lamp>();
        let plain = once(
            &mut handler,
            lamp("kill the lights").with_ranking(ranking),
            0.4,
        );
        let filtered = once(
            &mut handler,
            lamp("kill the lights")
                .with_ranking(ranking)
                .filter(lamp_filter),
            0.4,
        );
        // The line has neither cue, so the filter has nothing to say.
        assert_eq!(filtered, plain, "{ranking:?}");
    }
}

/// Two phrases with the same words in another order: no ranking can tell them apart.
fn twins() -> RuntimeVocabulary<Lamp> {
    let mut words = RuntimeVocabulary::new();
    words.insert_explicit("On", "light up {target}").unwrap();
    words.insert_explicit("Off", "up light {target}").unwrap();
    words
}

fn runtime<T: TurnCommands>(words: RuntimeVocabulary<T>) -> Handler<T, true> {
    CommandHandler::new(&LIGHTS, words, dispatch::<T> as _)
        .with_lexical_index(LexicalConfig::default())
        .unwrap()
}

#[test]
fn hint_cannot_select_an_action() {
    for ranking in [Ranking::lexical(), hybrid(), Ranking::reciprocal_rank(60)] {
        let mut handler = runtime(twins());
        let line = lamp("please light up the lights").with_ranking(ranking);
        assert_eq!(
            once(
                &mut handler,
                lamp("please light up the lights").with_ranking(ranking),
                0.2
            ),
            TurnOutcome::Unrecognized,
            "{ranking:?}"
        );
        assert_eq!(
            once(&mut handler, line.hint(prefers_up), 0.2),
            TurnOutcome::Unrecognized,
            "{ranking:?}"
        );
    }
}

#[test]
fn hints_only_visit_eligible_aliases_of_the_winning_action() {
    let mut words = RuntimeVocabulary::<Lamp>::new();
    words.insert_explicit("On", "turn {target} on").unwrap();
    words.insert_explicit("Off", "mark-{target}").unwrap();
    let mut handler = runtime(words);
    for ranking in [
        Ranking::semantic(),
        Ranking::lexical(),
        hybrid(),
        Ranking::reciprocal_rank(60),
    ] {
        let calls = Cell::new(0);
        let query = lamp("please turn the lights on")
            .with_ranking(ranking)
            .hint(|candidate: &CommandCandidate<'_>| {
                assert!(candidate.intent_contains("on"));
                assert!(!candidate.intent_contains("lights"));
                assert!(candidate.phrase_contains("on"));
                calls.set(calls.get() + 1);
                true
            });
        assert_eq!(
            once(&mut handler, query, 0.4),
            TurnOutcome::Executed((Lamp::On, vec![LIGHTS_ID])),
            "{ranking:?}"
        );
        assert_eq!(calls.get(), 1, "{ranking:?}");
    }
}

fn prefers_up(candidate: &CommandCandidate<'_>) -> bool {
    candidate.phrase.starts_with("up")
}

fn without_off(candidate: &CommandCandidate<'_>) -> bool {
    !candidate.phrase_contains("off")
}

fn reject_all(_: &CommandCandidate<'_>) -> bool {
    false
}

#[test]
fn filter_never_removes_cancel_rows() {
    let mut words = RuntimeVocabulary::<Lamp>::new();
    words.insert_explicit("On", "turn on {target}").unwrap();
    words.insert_cancel("turn off").unwrap();
    let mut handler = runtime(words);
    for ranking in [Ranking::semantic(), hybrid(), Ranking::lexical()] {
        let spelled = lamp("turn off the lights").with_ranking(ranking);
        // The cancel phrase reads like the line, so it wins and the weaker command never runs,
        // although the filter rejects every phrase that says "off".
        assert_eq!(
            once(&mut handler, spelled.filter(without_off), 0.2),
            TurnOutcome::Unrecognized,
            "{ranking:?}"
        );
        // A filter that rejects everything leaves the cancel phrase and nothing else.
        let stop = lamp("stop that").with_ranking(ranking).filter(reject_all);
        assert_eq!(
            once(&mut handler, stop, 0.2),
            TurnOutcome::Unrecognized,
            "{ranking:?}"
        );
    }
}

#[test]
fn tied_cancel_prevents_fallback_dispatch() {
    let mut words = RuntimeVocabulary::<Lamp>::new();
    words.insert_explicit("Off", "turn off {target}").unwrap();
    let line = "please turn off the lights";
    assert!(words.parse(line).is_none());
    let mut without_cancel = runtime(words.clone());
    words.insert_cancel("turn off").unwrap();
    assert!(!words.cancels(line));
    let mut with_cancel = runtime(words);

    // The target slot leaves both rows with the same literal intent, "turn off".
    for ranking in [
        Ranking::semantic(),
        Ranking::word_overlap(),
        Ranking::lexical(),
        hybrid(),
        Ranking::reciprocal_rank(60),
    ] {
        let query = || lamp(line).with_ranking(ranking);
        assert_eq!(
            once(&mut without_cancel, query(), 0.2),
            TurnOutcome::Executed((Lamp::Off, vec![LIGHTS_ID])),
            "{ranking:?}"
        );
        assert_eq!(
            once(&mut with_cancel, query(), 0.2),
            TurnOutcome::Unrecognized,
            "{ranking:?}"
        );
    }
}

#[test]
fn equal_branch_scores_share_reciprocal_ranks() {
    // The twins tie on both branches. With shared ranks they tie after fusion too, so the
    // conflict is seen. Ordinal ranks would let the first phrase win and dispatch On.
    for ranking in [Ranking::reciprocal_rank(60), hybrid()] {
        let mut handler = runtime(twins());
        assert_eq!(
            once(
                &mut handler,
                lamp("please light up the lights").with_ranking(ranking),
                0.2
            ),
            TurnOutcome::Unrecognized,
            "{ranking:?}"
        );
    }
    // Two aliases of one action that tie are both winners, and the action is dispatched.
    let mut words = RuntimeVocabulary::<Lamp>::new();
    words.insert_explicit("On", "light up {target}").unwrap();
    words.insert_explicit("On", "up light {target}").unwrap();
    let mut handler = runtime(words);
    assert_eq!(
        once(
            &mut handler,
            lamp("please light up the lights").with_ranking(Ranking::reciprocal_rank(60)),
            0.2
        ),
        TurnOutcome::Executed((Lamp::On, vec![LIGHTS_ID]))
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Level(u8);

impl core::str::FromStr for Level {
    type Err = ();
    fn from_str(text: &str) -> Result<Self, ()> {
        text.parse().map(Self).map_err(|_| ())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
enum Dimmer {
    #[command("dim {target} to {level}")]
    Dim { level: Level },
}

/// Two aliases of one action that tie on the words of the line and read it differently.
fn dim_aliases(first: &str, second: &str) -> Handler<Dimmer, true> {
    let mut words = RuntimeVocabulary::<Dimmer>::new();
    words.insert_explicit("Dim", first).unwrap();
    words.insert_explicit("Dim", second).unwrap();
    runtime(words)
}

#[test]
fn tied_aliases_are_checked_after_binding_in_either_order() {
    const FIRST: &str = "dim {target} to {level}";
    const SECOND: &str = "set {target} brightness {level}";
    let embedder = embedder();
    // The line says one word of each alias, so BM25 ties. An alias must read the line close
    // enough both with the value in it and after the value is removed, and the two aliases
    // differ in how close they come.
    let line = "dim the lights brightness 30";
    let score = |row: &str| {
        let with_value =
            cosine_similarity(&embedder.embed("dim brightness 30"), &embedder.embed(row));
        let without = cosine_similarity(&embedder.embed("dim brightness"), &embedder.embed(row));
        with_value.min(without)
    };
    let (near_first, near_second) = (score("dim to"), score("set brightness"));
    assert!(
        (near_first - near_second).abs() > 0.02,
        "{near_first} {near_second}"
    );
    let (low, high) = (near_first.min(near_second), near_first.max(near_second));
    let between = (low + high) / 2.0;

    for ranking in [Ranking::lexical(), hybrid()] {
        for (first, second) in [(FIRST, SECOND), (SECOND, FIRST)] {
            let mut handler = dim_aliases(first, second);
            let query = |min| (lamp(line).with_ranking(ranking), min);
            // One alias reads the line closely enough, whichever order they are declared in.
            let (spoken, min) = query(between);
            assert_eq!(
                once(&mut handler, spoken, min),
                TurnOutcome::Executed((Dimmer::Dim { level: Level(30) }, vec![LIGHTS_ID])),
                "{ranking:?} {first}"
            );
            // Neither does when the bar is above both.
            let (spoken, min) = query(high + 0.01);
            assert_eq!(
                once(&mut handler, spoken, min),
                TurnOutcome::Unrecognized,
                "{ranking:?} {first}"
            );
        }
    }
}

fn needs_the_value(candidate: &CommandCandidate<'_>) -> bool {
    candidate.intent_contains("30")
}

#[test]
fn the_filter_is_repeated_on_the_line_without_its_values() {
    let line = "please dim the lights to 30";
    for ranking in [Ranking::semantic(), hybrid()] {
        let mut handler = indexed::<Dimmer>();
        let spoken = || lamp(line).with_ranking(ranking);
        assert_eq!(
            once(&mut handler, spoken(), 0.0),
            TurnOutcome::Executed((Dimmer::Dim { level: Level(30) }, vec![LIGHTS_ID])),
            "{ranking:?}"
        );
        // The value is part of the line when the phrases are filtered, and gone once it is
        // read as the level, so the same filter no longer accepts the alias.
        assert_eq!(
            once(&mut handler, spoken().filter(needs_the_value), 0.0),
            TurnOutcome::Unrecognized,
            "{ranking:?}"
        );
    }
}

#[test]
fn ambiguous_bindings_abstain() {
    let line = "please dim the lights to 30 or 40";
    for ranking in [
        Ranking::word_overlap(),
        Ranking::semantic(),
        Ranking::lexical(),
        hybrid(),
    ] {
        let mut handler = indexed::<Dimmer>();
        assert_eq!(
            once(&mut handler, lamp(line).with_ranking(ranking), 0.0),
            TurnOutcome::Unrecognized,
            "{ranking:?}"
        );
    }
}

#[test]
fn excluded_aliases_cannot_veto_binding_with_their_units() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
    enum Thermostat {
        #[command("set {target} to {level}")]
        Set { level: u8 },
    }

    let line = "please set the lights to 3 degrees";
    let query = || {
        lamp(line).filter(|candidate: &CommandCandidate<'_>| !candidate.phrase_contains("degrees"))
    };
    let expected = TurnOutcome::Executed((Thermostat::Set { level: 3 }, vec![LIGHTS_ID]));
    assert_eq!(once(&mut plain::<Thermostat>(), query(), 0.4), expected);

    let mut words = RuntimeVocabulary::<Thermostat>::new();
    words
        .insert_explicit("Set", "set {target} to {level}")
        .unwrap();
    words
        .insert_explicit("Set", "set {target} to {level} degrees")
        .unwrap();
    assert_eq!(once(&mut runtime(words), query(), 0.4), expected);
}

#[test]
fn excluded_aliases_cannot_veto_binding_with_their_joined_fields() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
    enum Window {
        #[command("set {target} to {low}-{high}")]
        Set { low: u8, high: u8 },
    }

    let line = "please set 5:6 the lights to 3-4";
    let query = || {
        lamp(line).filter(|candidate: &CommandCandidate<'_>| !candidate.phrase_contains("range"))
    };
    let expected = TurnOutcome::Executed((Window::Set { low: 3, high: 4 }, vec![LIGHTS_ID]));
    assert_eq!(once(&mut plain::<Window>(), query(), 0.0), expected);

    let mut words = RuntimeVocabulary::<Window>::new();
    words
        .insert_explicit("Set", "set {target} to {low}-{high}")
        .unwrap();
    words
        .insert_explicit("Set", "set range {target} to {low}:{high}")
        .unwrap();
    assert_eq!(once(&mut runtime(words), query(), 0.0), expected);
}

#[test]
fn only_eligible_phrases_can_introduce_an_attached_target() {
    static CATALOG: TargetCatalog<TargetId> = targets! {
        device Lights = 1, "the lights" {}
        device Desk = 2, "desk" {}
    };

    #[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
    enum Action {
        #[command("turn {target} on")]
        On,
        #[command("mark-{target}")]
        Mark,
    }

    for (attached, spoken, single) in [
        ("mark-{target}", "mark-desk", "please mark-desk"),
        ("{target}-mark", "desk-mark please", "desk-mark please"),
    ] {
        let line = format!("please turn the lights on {spoken}");
        let mut words = RuntimeVocabulary::<Action>::new();
        words.insert_explicit("On", "turn {target} on").unwrap();
        let mut handler: Handler<Action> =
            CommandHandler::new(&CATALOG, words, dispatch::<Action> as _);
        let excludes_mark = |candidate: &CommandCandidate<'_>| !candidate.phrase_contains("mark");
        let expected = TurnOutcome::Executed((Action::On, vec![LIGHTS_ID]));
        assert_eq!(
            once(&mut handler, lamp(&line).filter(excludes_mark), 0.4),
            expected
        );

        let mut words = RuntimeVocabulary::<Action>::new();
        words.insert_explicit("On", "turn {target} on").unwrap();
        words.insert_explicit("Mark", attached).unwrap();
        let mut handler: Handler<Action> =
            CommandHandler::new(&CATALOG, words, dispatch::<Action> as _);
        assert_eq!(
            once(&mut handler, lamp(&line).filter(excludes_mark), 0.4),
            expected
        );

        let mark_needs_both_names = |candidate: &CommandCandidate<'_>| {
            !candidate.phrase_contains("mark")
                || (candidate.intent_contains("desk") && candidate.intent_contains("lights"))
        };
        assert_eq!(
            once(&mut handler, lamp(&line).filter(mark_needs_both_names), 0.4),
            expected
        );

        let mark_without_desk = |candidate: &CommandCandidate<'_>| {
            !candidate.phrase_contains("mark") || !candidate.intent_contains("desk")
        };
        assert_eq!(
            once(&mut handler, lamp(&line).filter(mark_without_desk), 0.4),
            TurnOutcome::Unrecognized
        );
        assert_eq!(
            once(&mut handler, lamp(single).filter(mark_without_desk), 0.4),
            TurnOutcome::Executed((Action::Mark, vec![2]))
        );
    }
}

#[test]
fn rejected_separators_cannot_exhaust_the_target_edge_budget() {
    let expected = TurnOutcome::Executed((Lamp::On, vec![LIGHTS_ID]));
    for attached in [None, Some("mark {target}-"), Some("mark -{target}")] {
        let mut words = RuntimeVocabulary::<Lamp>::new();
        words.insert_explicit("On", "turn {target} on").unwrap();
        if let Some(attached) = attached {
            words.insert_explicit("Off", attached).unwrap();
        }
        let mut handler = runtime(words);
        let exclude_mark = |candidate: &CommandCandidate<'_>| !candidate.phrase_contains("mark");
        for count in [1, 63] {
            let line = format!("please turn the lights on foo{}bar", "-".repeat(count));
            assert_eq!(
                once(&mut handler, lamp(&line).filter(exclude_mark), 0.4),
                expected,
                "{attached:?}, {count} separators"
            );
            let unfiltered = if attached.is_some() && count == 63 {
                TurnOutcome::Unrecognized
            } else {
                expected.clone()
            };
            assert_eq!(once(&mut handler, lamp(&line), 0.4), unfiltered);
        }
    }
}

#[test]
fn overflow_recovery_checks_each_attached_target_against_its_cleaned_intent() {
    static CATALOG: TargetCatalog<TargetId> = targets! {
        device Lights = 1, "the lights" {}
        device Desk = 2, "desk" {}
    };

    let dashes = "-".repeat(63);
    for (attached, spoken) in [
        ("mark {target}-", format!("desk{dashes}bar")),
        ("mark -{target}", format!("foo{dashes}desk")),
    ] {
        let line = format!("please turn the lights on {spoken}");
        let mut words = RuntimeVocabulary::<Lamp>::new();
        words.insert_explicit("On", "turn {target} on").unwrap();
        words.insert_explicit("Off", attached).unwrap();
        let mut handler: Handler<Lamp> =
            CommandHandler::new(&CATALOG, words, dispatch::<Lamp> as _);
        let needs_desk = |candidate: &CommandCandidate<'_>| {
            !candidate.phrase_contains("mark") || candidate.intent_contains("desk")
        };
        assert_eq!(
            once(&mut handler, lamp(&line).filter(needs_desk), 0.4),
            TurnOutcome::Executed((Lamp::On, vec![LIGHTS_ID])),
            "{attached}"
        );

        let accepts_without_desk = |candidate: &CommandCandidate<'_>| {
            !candidate.phrase_contains("mark") || !candidate.intent_contains("desk")
        };
        assert_eq!(
            once(&mut handler, lamp(&line).filter(accepts_without_desk), 0.4),
            TurnOutcome::Unrecognized,
            "{attached}"
        );
    }
}

#[test]
fn switching_ranking_between_turns_does_not_rebuild_postings() {
    let mut handler = indexed::<Lamp>();
    let mut conversation = conversation();
    let postings = handler.lexical_index().unwrap() as *const LexicalIndex;
    let size = handler.lexical_index().unwrap().heap_size();
    for ranking in [hybrid(), Ranking::lexical(), Ranking::semantic()] {
        turn(
            &mut conversation,
            &mut handler,
            lamp("please switch the lights on").with_ranking(ranking),
            0.2,
        );
        assert!(core::ptr::eq(handler.lexical_index().unwrap(), postings));
        assert_eq!(handler.lexical_index().unwrap().heap_size(), size);
    }
}

#[test]
fn try_set_vocabulary_swaps_vocabulary_and_postings_together() {
    let mut first = RuntimeVocabulary::<Lamp>::new();
    first.insert_explicit("On", "illuminate {target}").unwrap();
    first.insert_previous("Off", "darken it").unwrap();
    let mut second = RuntimeVocabulary::<Lamp>::new();
    second.insert_explicit("On", "brighten {target}").unwrap();
    second.insert_previous("Off", "extinguish it").unwrap();

    let mut handler = runtime(first);
    let mut conversation = conversation();
    let lexical = |text| lamp(text).with_ranking(Ranking::lexical());
    assert_eq!(
        turn(
            &mut conversation,
            &mut handler,
            lexical("illuminate the lights"),
            0.2
        ),
        TurnOutcome::Executed((Lamp::On, vec![LIGHTS_ID]))
    );
    assert_eq!(
        turn(
            &mut conversation,
            &mut handler,
            lexical("please illuminate the lights now"),
            0.2
        ),
        TurnOutcome::Executed((Lamp::On, vec![LIGHTS_ID]))
    );
    let rows = handler.lexical_index().unwrap().len();

    handler.try_set_vocabulary(second).unwrap();
    assert_eq!(handler.lexical_index().unwrap().len(), rows);
    // The postings follow the new phrases: no row of the old vocabulary is left to match.
    assert_eq!(
        turn(
            &mut conversation,
            &mut handler,
            lexical("please illuminate the lights now"),
            0.2
        ),
        TurnOutcome::Unrecognized
    );
    assert_eq!(
        turn(
            &mut conversation,
            &mut handler,
            lexical("please brighten the lights now"),
            0.2
        ),
        TurnOutcome::Executed((Lamp::On, vec![LIGHTS_ID]))
    );
    // Both an exact line and a spelling probe use the new vocabulary and the remembered target.
    for ranking in [Ranking::lexical(), hybrid(), Ranking::reciprocal_rank(60)] {
        for (input, minimum) in [("extinguish it", 1.0), ("extingusih it", 0.2)] {
            assert_eq!(
                turn(
                    &mut conversation,
                    &mut handler,
                    lamp(input)
                        .with_ranking(ranking)
                        .filter(|_: &CommandCandidate<'_>| false),
                    minimum,
                ),
                TurnOutcome::Executed((Lamp::Off, vec![LIGHTS_ID])),
                "{input}, {ranking:?}",
            );
        }
    }
    // A plain replacement rebuilds the postings the same way.
    let mut third = RuntimeVocabulary::<Lamp>::new();
    third.insert_explicit("On", "kindle {target}").unwrap();
    handler.try_set_vocabulary(third).unwrap();
    assert_eq!(handler.lexical_index().unwrap().len(), 1);
}

#[test]
fn lexical_rankings_need_an_indexed_handler() {
    let mut handler = plain::<Lamp>();
    let mut conversation = conversation();
    for ranking in [Ranking::lexical(), hybrid(), Ranking::reciprocal_rank(60)] {
        assert_eq!(
            conversation.turn(
                lamp("switch the lights on").with_ranking(ranking),
                0.4,
                &mut handler
            ),
            Err(SearchError::MissingLexicalIndex),
            "{ranking:?}"
        );
    }
    assert!(
        conversation
            .turn(
                lamp("switch the lights on").with_ranking(Ranking::semantic()),
                0.4,
                &mut handler
            )
            .is_ok()
    );
}
