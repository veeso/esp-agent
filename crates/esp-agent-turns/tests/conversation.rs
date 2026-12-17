//! Checks that a conversation runs turns from an embedder alone, with its own memory.

use core::cell::Cell;
use core::convert::Infallible;

use esp_agent_entity_resolution::TargetCatalog;
use esp_agent_model::{Model, model};
use esp_agent_ranking::{Query, Ranking, SearchError};
use esp_agent_turns::{
    CommandHandler, Conversation, Embedder, TurnCommands, TurnOutcome, Vocabulary, targets,
};

type TargetId = u32;

static TINY: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

const DESK: TargetId = 1;

// ANCHOR: targets
static LAMPS: TargetCatalog<TargetId> = targets! {
    device Desk = 1, "desk lamp" { aliases ["desk", "desk one"]; }
    device Floor = 2, "floor lamp" { aliases ["floor", "floor one"]; }
    choose "lamp" from [Desk, Floor];
    group ["living room", "living room lights"] = [Desk, Floor];
};
// ANCHOR_END: targets

#[derive(Clone, Debug, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it")]
enum Action {
    #[command("turn on {target}", "turn {target} on")]
    TurnOn,
    #[command("turn off {target}", "turn {target} off")]
    TurnOff,
}

/// Runs `input` and returns what ran, or the outcome when nothing did.
fn say(
    conversation: &mut Conversation<Action, TargetId>,
    input: &str,
) -> TurnOutcome<(Action, Vec<TargetId>), core::convert::Infallible, TargetId> {
    let mut handler = Action::handler(&LAMPS, |action, targets: &[TargetId]| {
        Ok((action, targets.to_vec()))
    });
    conversation
        .turn(
            Query::new(input).with_ranking(Ranking::word_overlap()),
            0.2,
            &mut handler,
        )
        .unwrap()
}

#[test]
fn conversation_works_without_knowledge() {
    let mut conversation = Conversation::new(Embedder::new(TINY));
    assert_eq!(
        say(&mut conversation, "turn on desk lamp"),
        TurnOutcome::Executed((Action::TurnOn, vec![DESK]))
    );
}

#[test]
fn context_remembers_previous_target() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    say(&mut conversation, "turn on desk lamp");
    assert_eq!(
        say(&mut conversation, "turn it off"),
        TurnOutcome::Executed((Action::TurnOff, vec![DESK]))
    );
}

#[test]
fn cloned_conversation_has_its_own_memory() {
    let mut original = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    assert_eq!(
        say(&mut original, "turn on desk lamp"),
        TurnOutcome::Executed((Action::TurnOn, vec![DESK]))
    );
    let mut clone = original.clone();
    clone.forget();
    assert_eq!(
        say(&mut original, "turn it off"),
        TurnOutcome::Executed((Action::TurnOff, vec![DESK]))
    );
    assert_eq!(say(&mut clone, "turn it off"), TurnOutcome::NeedTarget);
}

#[derive(Clone, Debug, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it", cancel("cancel", "never mind"))]
enum Chat {
    #[command("turn on {target}")]
    TurnOn,
}

#[test]
fn invalid_rankings_fail_before_cancel_or_memory_changes() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let cancelled = Cell::new(0);
    let mut handler = CommandHandler::new(
        &LAMPS,
        Vocabulary::<Chat>::derived(),
        |action, targets: &[TargetId]| Ok::<_, Infallible>((action, targets.to_vec())),
    )
    .with_cancel(|_| cancelled.set(cancelled.get() + 1));
    assert_eq!(
        conversation.turn(Query::new("turn on lamp"), 0.2, &mut handler),
        Ok(TurnOutcome::Clarify(vec![DESK, 2]))
    );

    // A cancel phrase would drop the question, so the ranking is refused before it is read.
    let weight = Query::new("cancel").with_ranking(Ranking::hybrid(f32::NAN));
    assert_eq!(
        conversation.turn(weight, 0.2, &mut handler),
        Err(SearchError::InvalidWeight)
    );
    let postings = Query::new("").with_ranking(Ranking::lexical());
    assert_eq!(
        conversation.turn(postings, 0.2, &mut handler),
        Err(SearchError::MissingLexicalIndex)
    );
    assert_eq!(cancelled.get(), 0);

    // The question is still pending, so a reply still answers it.
    assert_eq!(
        conversation.turn(Query::new("desk"), 0.2, &mut handler),
        Ok(TurnOutcome::Executed((Chat::TurnOn, vec![DESK])))
    );
}

#[test]
fn dispatch_errors_stay_failed_outcomes() {
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let mut handler = Action::handler(&LAMPS, |_, _: &[TargetId]| Err::<(), _>("offline"));
    assert_eq!(
        conversation.turn(Query::new("turn on desk lamp"), 0.2, &mut handler),
        Ok(TurnOutcome::Failed("offline"))
    );
}

#[test]
fn exact_commands_ignore_the_ranking() {
    for ranking in [Ranking::semantic(), Ranking::word_overlap()] {
        for min_similarity in [0.2, 1.0] {
            let mut conversation = Conversation::new(Embedder::new(TINY));
            let mut handler = Action::handler(&LAMPS, |action, targets: &[TargetId]| {
                Ok::<_, Infallible>((action, targets.to_vec()))
            });
            let query = Query::new("turn on desk lamp").with_ranking(ranking);
            assert_eq!(
                conversation.turn(query, min_similarity, &mut handler),
                Ok(TurnOutcome::Executed((Action::TurnOn, vec![DESK]))),
                "{ranking:?} at {min_similarity}"
            );
        }
    }
}
