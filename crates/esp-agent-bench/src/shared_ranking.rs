//! The shared-ranking workload: one classifier fixture and one lamp fixture that every ranking
//! answers.
//!
//! The classifier fixture is three labels whose examples differ in an error code. The lamp
//! fixture is two commands whose phrases say "on" and "off" and a firmware filter that reads
//! those cues. [`run_classifier_cases`] and [`run_lamp_cases`] answer the fixtures with one
//! [`Ranking`] and report accuracy, wrong actions, abstentions, and the heap of the postings.

use std::convert::Infallible;

use esp_agent::classifier::SemanticClassifier;
use esp_agent::entity_resolution::TargetCatalog;
use esp_agent::model::{Embedder, Model};
use esp_agent::ranking::{LexicalConfig, Query, Ranking, SearchError};
use esp_agent::turns::{
    CommandCandidate, CommandHandler, Conversation, TurnCommands, TurnOutcome, Vocabulary, targets,
};

type TargetId = u32;

/// The examples of the classifier fixture: the label and one example text each.
///
/// Label `0` is a manual that every query filters out.
pub const CLASSIFIER_EXAMPLES: [(u16, &str); 3] = [
    (42, "water error E42"),
    (43, "motor error E43"),
    (0, "motor service manual"),
];

/// A query of the classifier fixture and the label that ranks first for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassifierCase {
    /// The text to classify.
    pub query: &'static str,
    /// The label that should rank first.
    pub expect: u16,
}

/// Queries that test whether exact terms help distinguish error codes.
pub const CLASSIFIER_CASES: [ClassifierCase; 4] = [
    ClassifierCase {
        query: "motor error E42",
        expect: 42,
    },
    ClassifierCase {
        query: "motor error E43",
        expect: 43,
    },
    ClassifierCase {
        query: "water error E42",
        expect: 42,
    },
    ClassifierCase {
        query: "water error E43",
        expect: 43,
    },
];

/// What a lamp case expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LampExpect {
    /// The turn dispatches `Off`.
    Off,
    /// The turn dispatches `On`.
    On,
    /// The turn dispatches nothing.
    Abstain,
}

/// What a turn did with a lamp case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LampAnswer {
    /// The turn dispatched `Off`.
    Off,
    /// The turn dispatched `On`.
    On,
    /// The turn dispatched nothing.
    Abstained,
}

/// A line for the lamp, the lowest similarity at which it counts, and the expected answer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LampCase {
    /// The line the user types.
    pub input: &'static str,
    /// The minimum similarity of the turn.
    pub min_similarity: f32,
    /// What the turn should do.
    pub expect: LampExpect,
}

/// Lines with opposite cues, a loose match that needs a low bar, and a line with both cues.
pub const LAMP_CASES: [LampCase; 8] = [
    LampCase {
        input: "switch the lights off",
        min_similarity: 0.4,
        expect: LampExpect::Off,
    },
    LampCase {
        input: "turn on the lights",
        min_similarity: 0.4,
        expect: LampExpect::On,
    },
    LampCase {
        input: "turn on the lights",
        min_similarity: 0.6,
        expect: LampExpect::Abstain,
    },
    LampCase {
        input: "switch the lights on and off",
        min_similarity: 0.4,
        expect: LampExpect::Abstain,
    },
    LampCase {
        input: "switch the lights on",
        min_similarity: 0.4,
        expect: LampExpect::On,
    },
    LampCase {
        input: "turn off the lights",
        min_similarity: 0.4,
        expect: LampExpect::Off,
    },
    LampCase {
        input: "switch the lights (off)",
        min_similarity: 0.4,
        expect: LampExpect::Off,
    },
    LampCase {
        input: "switch the lights off,",
        min_similarity: 0.4,
        expect: LampExpect::Off,
    },
];

/// The rankings the report compares, with the names it prints. Word overlap ranks turns only.
pub const RANKINGS: [(&str, Ranking); 5] = [
    ("semantic", Ranking::semantic()),
    ("lexical", Ranking::lexical()),
    ("hybrid-0.7", Ranking::hybrid(0.7)),
    ("rrf-60", Ranking::reciprocal_rank(60)),
    ("word-overlap", Ranking::word_overlap()),
];

/// The two commands of the lamp fixture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it")]
pub enum Lamp {
    /// Switch the lights on.
    #[command("switch {target} on")]
    On,
    /// Switch the lights off.
    #[command("turn off {target}")]
    Off,
}

static LIGHTS: TargetCatalog<TargetId> = targets! {
    device Lights = 1, "the lights" {}
};

/// The firmware rule: a line that says "on" needs a phrase that says "on", and the same for
/// "off". Both cues together exclude all commands. Without a cue, ranking chooses.
#[must_use]
pub fn lamp_filter(candidate: &CommandCandidate<'_>) -> bool {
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

/// The handler type of the lamp fixture.
pub type LampHandler<const INDEXED: bool = false> = CommandHandler<
    'static,
    Lamp,
    fn(Lamp, &[TargetId]) -> Result<Lamp, Infallible>,
    TargetCatalog<TargetId>,
    fn(Option<Lamp>),
    INDEXED,
>;

fn dispatch(action: Lamp, _: &[TargetId]) -> Result<Lamp, Infallible> {
    Ok(action)
}

/// Builds the handler of the lamp fixture.
#[must_use]
pub fn lamp_handler() -> LampHandler {
    CommandHandler::new(&LIGHTS, Vocabulary::<Lamp>::derived(), dispatch as _)
}

/// Builds the handler of the lamp fixture with postings.
///
/// # Panics
///
/// Panics when the postings cannot be reserved.
#[must_use]
pub fn indexed_lamp_handler() -> LampHandler<true> {
    lamp_handler()
        .with_lexical_index(LexicalConfig::default())
        .expect("the postings of two phrases fit")
}

/// How one ranking answered the classifier fixture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassifierReport {
    /// How many cases ranked the expected label first.
    pub correct: usize,
    /// How many cases there are.
    pub total: usize,
    /// The heap of the postings of the classifier, or `None` without postings.
    pub postings_bytes: Option<usize>,
}

/// Builds the classifier of the fixture, with postings when `ranking` needs them.
///
/// # Panics
///
/// Panics when the examples do not fit the default limits of the classifier.
#[must_use]
pub fn fixture_classifier(embedder: &Embedder, ranking: Ranking) -> SemanticClassifier<u16> {
    let mut classifier = SemanticClassifier::new(embedder);
    if ranking.needs_lexical_index() {
        classifier = classifier
            .with_lexical_index(LexicalConfig::default())
            .expect("a new classifier takes postings");
    }
    for (label, text) in CLASSIFIER_EXAMPLES {
        classifier
            .add_examples(label, &[text])
            .expect("the examples fit the default limits");
    }
    classifier
}

/// Classifies every [`CLASSIFIER_CASES`] query with `ranking` and the filter `label != 0`.
///
/// # Errors
///
/// Returns the [`SearchError`] of a ranking that a classifier cannot run, such as word overlap.
///
/// # Panics
///
/// Panics when the examples do not fit the default limits of the classifier.
pub fn run_classifier_cases(
    model: Model,
    ranking: Ranking,
) -> Result<ClassifierReport, SearchError> {
    let embedder = Embedder::new(model);
    let classifier = fixture_classifier(&embedder, ranking);
    let mut correct = 0;
    for case in &CLASSIFIER_CASES {
        let query = Query::new(case.query)
            .with_ranking(ranking)
            .filter(|label: &u16| *label != 0);
        let ranked = classifier.classify(query, 1)?;
        correct += usize::from(ranked.first().is_some_and(|best| best.label == case.expect));
    }
    Ok(ClassifierReport {
        correct,
        total: CLASSIFIER_CASES.len(),
        postings_bytes: classifier
            .lexical_index()
            .map(esp_agent::ranking::LexicalIndex::heap_size),
    })
}

/// How one ranking answered the lamp fixture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LampReport {
    /// The tally of the answers.
    pub tally: Tally,
    /// The heap of the postings of the handler, or `None` without postings.
    pub postings_bytes: Option<usize>,
}

/// The tally of answers against expectations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    /// Answers that match the expectation, abstentions included.
    pub correct: usize,
    /// Answers that dispatched a command the case did not expect.
    pub wrong: usize,
    /// Answers that dispatched nothing where a command was expected.
    pub abstained: usize,
}

/// Compares `answers` with `expected`, one pair at a time.
///
/// A wrong command is not an abstention: an expected `Off` answered with `On` counts as wrong,
/// an expected `Off` answered with an abstention counts as abstained, and an expected abstention
/// answered with a command counts as wrong.
#[must_use]
pub fn tally(expected: &[LampExpect], answers: &[LampAnswer]) -> Tally {
    let mut tally = Tally {
        correct: 0,
        wrong: 0,
        abstained: 0,
    };
    for (expect, answer) in expected.iter().zip(answers) {
        match (expect, answer) {
            (LampExpect::Off, LampAnswer::Off)
            | (LampExpect::On, LampAnswer::On)
            | (LampExpect::Abstain, LampAnswer::Abstained) => tally.correct += 1,
            (_, LampAnswer::Abstained) => tally.abstained += 1,
            _ => tally.wrong += 1,
        }
    }
    tally
}

/// Runs one lamp line in a fresh conversation, with the filter when `filtered`.
///
/// # Errors
///
/// Returns the [`SearchError`] of a ranking the handler cannot run.
pub fn run_lamp_line<const INDEXED: bool>(
    model: Model,
    handler: &mut LampHandler<INDEXED>,
    case: &LampCase,
    ranking: Ranking,
    filtered: bool,
) -> Result<LampAnswer, SearchError> {
    let mut conversation = Conversation::builder(Embedder::new(model))
        .context(2)
        .build();
    let query = Query::new(case.input).with_ranking(ranking);
    let outcome = if filtered {
        conversation.turn(query.filter(lamp_filter), case.min_similarity, handler)?
    } else {
        conversation.turn(query, case.min_similarity, handler)?
    };
    Ok(match outcome {
        TurnOutcome::Executed(Lamp::Off) => LampAnswer::Off,
        TurnOutcome::Executed(Lamp::On) => LampAnswer::On,
        _ => LampAnswer::Abstained,
    })
}

/// Runs every [`LAMP_CASES`] line with `ranking`, with the firmware filter when `filtered`.
///
/// # Errors
///
/// Returns the [`SearchError`] of a ranking the handler cannot run.
pub fn run_lamp_cases(
    model: Model,
    ranking: Ranking,
    filtered: bool,
) -> Result<LampReport, SearchError> {
    if ranking.needs_lexical_index() {
        tally_lamp_cases(model, &mut indexed_lamp_handler(), ranking, filtered)
    } else {
        tally_lamp_cases(model, &mut lamp_handler(), ranking, filtered)
    }
}

fn tally_lamp_cases<const INDEXED: bool>(
    model: Model,
    handler: &mut LampHandler<INDEXED>,
    ranking: Ranking,
    filtered: bool,
) -> Result<LampReport, SearchError> {
    let answers = LAMP_CASES
        .iter()
        .map(|case| run_lamp_line(model, handler, case, ranking, filtered))
        .collect::<Result<Vec<_>, _>>()?;
    let expected: Vec<LampExpect> = LAMP_CASES.iter().map(|case| case.expect).collect();
    Ok(LampReport {
        tally: tally(&expected, &answers),
        postings_bytes: handler
            .lexical_index()
            .map(esp_agent::ranking::LexicalIndex::heap_size),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_ranking_tallies_wrong_actions_apart_from_abstentions() {
        use LampAnswer::{Abstained, Off, On};
        use LampExpect::{Abstain, Off as ExpectOff, On as ExpectOn};

        let expected = [ExpectOff, ExpectOff, Abstain, Abstain, ExpectOn];
        let answers = [On, Abstained, On, Abstained, On];
        assert_eq!(
            tally(&expected, &answers),
            Tally {
                correct: 2,
                wrong: 2,
                abstained: 1,
            }
        );
        assert_eq!(
            tally(&[ExpectOff], &[Off]),
            Tally {
                correct: 1,
                wrong: 0,
                abstained: 0,
            }
        );
    }

    #[test]
    fn fixtures_cover_both_cues_and_every_expectation() {
        for expect in [LampExpect::Off, LampExpect::On, LampExpect::Abstain] {
            assert!(LAMP_CASES.iter().any(|case| case.expect == expect));
        }
        for (label, _) in CLASSIFIER_EXAMPLES {
            let expected = CLASSIFIER_CASES.iter().any(|case| case.expect == label);
            assert_eq!(expected, label != 0, "{label}");
        }
    }

    #[test]
    fn word_overlap_ranks_turns_and_not_classifiers() {
        let model = crate::MODELS[0].model;
        assert_eq!(
            run_classifier_cases(model, Ranking::word_overlap()),
            Err(SearchError::UnsupportedRanking)
        );
        assert!(run_lamp_cases(model, Ranking::word_overlap(), false).is_ok());
    }

    #[test]
    fn the_filter_removes_the_wrong_action_of_a_hybrid_ranking() {
        let model = crate::MODELS[0].model;
        let hybrid = Ranking::hybrid(0.7);
        let plain = run_lamp_cases(model, hybrid, false).unwrap();
        let filtered = run_lamp_cases(model, hybrid, true).unwrap();
        assert!(plain.tally.wrong > filtered.tally.wrong);
        assert_eq!(filtered.tally.wrong, 0);
    }

    #[test]
    fn hybrid_names_the_error_code_that_semantic_ranking_confuses() {
        let model = crate::MODELS[0].model;
        let semantic = run_classifier_cases(model, Ranking::semantic()).unwrap();
        let hybrid = run_classifier_cases(model, Ranking::hybrid(0.7)).unwrap();
        assert!(hybrid.correct > semantic.correct);
        assert!(hybrid.postings_bytes.is_some_and(|bytes| bytes > 0));
        assert_eq!(semantic.postings_bytes, None);
    }
}
