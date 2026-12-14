//! Checks that the facade's items are the layer crates' items, and that search and
//! conversation work side by side with their own payload and action types.

use esp_agent::model::{Embedder, Model, model};
use esp_agent::search::{Agent, Knowledge, SearchQuery};
use esp_agent::turns::{Conversation, TargetCatalog, TargetId, TurnCommands, TurnOutcome, targets};

static TINY: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

static LAMPS: TargetCatalog = targets! {
    device Desk = 1, "desk lamp" { replies ["desk"]; }
};

#[derive(Clone, Debug, PartialEq, Eq, TurnCommands)]
enum Action {
    #[command("turn on {target}")]
    TurnOn,
}

/// Runs `input` and returns what ran, or the outcome when nothing did.
fn say(
    conversation: &mut Conversation<Action>,
    input: &str,
) -> TurnOutcome<(Action, Vec<TargetId>), core::convert::Infallible> {
    let mut handler = Action::handler(&LAMPS, |action, targets: &[TargetId]| {
        Ok((action, targets.to_vec()))
    });
    conversation.turn(input, 1.0, &mut handler)
}

/// Compiles only when the facade's types are the layer crates' types.
fn takes(
    _: &esp_agent_turns::Conversation<Action>,
    _: &esp_agent_retrieval::Agent<'_, u32>,
    _: &esp_agent_model::Model,
) {
}

#[test]
fn facade_types_are_layer_types() {
    let knowledge = Knowledge::<u32>::new(Embedder::new(TINY));
    let agent = Agent::new(TINY, &knowledge).unwrap();
    let conversation = Conversation::<Action>::new(Embedder::new(TINY));
    takes(&conversation, &agent, &TINY);
}

#[test]
fn agent_and_conversation_use_different_types() {
    let mut knowledge = Knowledge::<&'static str>::new(Embedder::new(TINY));
    knowledge.insert("hello", "greeting");
    let agent = Agent::new(TINY, &knowledge).unwrap();
    let mut conversation = Conversation::new(Embedder::new(TINY));

    assert_eq!(
        *agent.search(SearchQuery::new("hello", 1)).unwrap()[0].payload,
        "greeting"
    );
    assert_eq!(
        say(&mut conversation, "turn on desk lamp"),
        TurnOutcome::Executed((Action::TurnOn, vec![1]))
    );
    // A stored text is searched, never routed as a command.
    assert_eq!(say(&mut conversation, "hello"), TurnOutcome::Unrecognized);
}
