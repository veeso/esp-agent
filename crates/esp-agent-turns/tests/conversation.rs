//! Checks that a conversation runs turns from an embedder alone, with its own memory.

use esp_agent_model::{Model, model};
use esp_agent_turns::{
    Conversation, Embedder, TargetCatalog, TargetId, TurnCommands, TurnOutcome, targets,
};

static TINY: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

const DESK: TargetId = 1;

static LAMPS: TargetCatalog = targets! {
    device Desk = 1, "desk lamp" { replies ["desk"]; }
    device Floor = 2, "floor lamp" { replies ["floor"]; }
};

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
    conversation: &mut Conversation<Action>,
    input: &str,
) -> TurnOutcome<(Action, Vec<TargetId>), core::convert::Infallible> {
    let mut handler = Action::handler(&LAMPS, |action, targets: &[TargetId]| {
        Ok((action, targets.to_vec()))
    });
    conversation.turn(input, 0.2, &mut handler)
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
