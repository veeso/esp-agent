//! Checks that the facade's items are the layer crates' items, and that search and
//! conversation work side by side with their own payload and action types.

use esp_agent::model::{Embedder, Model, model};
use esp_agent::ranking::{Query, Ranking};
use esp_agent::search::Corpus;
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
    conversation
        .turn(
            Query::new(input).with_ranking(Ranking::word_overlap()),
            1.0,
            &mut handler,
        )
        .unwrap()
}

/// Compiles only when the facade's types are the layer crates' types.
fn takes(
    _: &esp_agent_turns::Conversation<Action>,
    _: &esp_agent_retrieval::Corpus<u32>,
    _: &esp_agent_model::Model,
) {
}

#[test]
fn facade_types_are_layer_types() {
    let corpus = Corpus::<u32>::new(Embedder::new(TINY));
    let conversation = Conversation::<Action>::new(Embedder::new(TINY));
    takes(&conversation, &corpus, &TINY);
}

#[test]
fn corpus_and_conversation_use_different_types() {
    let mut corpus = Corpus::<&'static str>::new(Embedder::new(TINY));
    corpus.insert("hello", "greeting");
    let mut conversation = Conversation::new(Embedder::new(TINY));

    assert_eq!(
        *corpus.search(Query::new("hello"), 1).unwrap()[0].payload,
        "greeting"
    );
    assert_eq!(
        say(&mut conversation, "turn on desk lamp"),
        TurnOutcome::Executed((Action::TurnOn, vec![1]))
    );
    // A stored text is searched, never routed as a command.
    assert_eq!(say(&mut conversation, "hello"), TurnOutcome::Unrecognized);
}
