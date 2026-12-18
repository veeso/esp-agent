//! Checks that the facade's items are the layer crates' items, and that search and
//! conversation work side by side with their own payload and action types.

use esp_agent::chunker::{ChunkConfig, ChunkError, Chunker};
use esp_agent::classifier::SemanticClassifier;
use esp_agent::entity_resolution::TargetCatalog;
use esp_agent::model::{Embedder, EmbedderConfig, Model, model};
use esp_agent::ranking::{Query, Ranking};
use esp_agent::search::Corpus;
use esp_agent::turns::{Conversation, TurnCommands, TurnOutcome, targets};

static TINY: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

type TargetId = u32;

static LAMPS: TargetCatalog<TargetId> = targets! {
    device Desk = 1, "desk lamp" { aliases ["desk"]; }
};

#[derive(Clone, Debug, PartialEq, Eq, TurnCommands)]
#[commands(previous = "it")]
enum Action {
    #[command("turn on {target}")]
    TurnOn,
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
            1.0,
            &mut handler,
        )
        .unwrap()
}

/// A recursive configuration that cuts at spaces, with at most `max_tokens` in a passage.
fn recursive(max_tokens: usize) -> ChunkConfig<'static> {
    ChunkConfig::Recursive {
        min_tokens: 0,
        max_tokens,
        overlap_tokens: 0,
        separators: &[" "],
    }
}

/// Compiles only when the facade's types are the layer crates' types.
fn takes(
    _: &esp_agent_turns::Conversation<Action, TargetId>,
    _: &esp_agent_retrieval::Corpus<u32>,
    _: &esp_agent_model::Model,
    _: &esp_agent_classifier::SemanticClassifier<u8>,
    _: &esp_agent_chunker::Chunker<'static>,
) {
}

#[test]
fn facade_types_are_layer_types() {
    let embedder = Embedder::new(TINY);
    takes(
        &Conversation::new(embedder),
        &Corpus::new(embedder),
        embedder.model(),
        &SemanticClassifier::new(&embedder),
        &Chunker::new(&embedder, recursive(8)).unwrap(),
    );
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

#[test]
fn chunker_respects_the_configured_embedder_limit() {
    let mut config = EmbedderConfig::default();
    config.max_length = 8;
    let e = Embedder::with_config(TINY, config);
    assert!(Chunker::new(&e, recursive(8)).is_ok());
    assert_eq!(
        Chunker::new(&e, recursive(9)).unwrap_err(),
        ChunkError::MaxAboveEmbedderLimit
    );
}

#[test]
fn classifiers_own_their_embedder_and_choose_their_label_type() {
    fn greetings() -> SemanticClassifier<&'static str> {
        let embedder = Embedder::new(TINY);
        let mut classifier = SemanticClassifier::new(&embedder);
        classifier.add_examples("greeting", &["hello"]).unwrap();
        classifier
    }
    let mut codes = SemanticClassifier::<u8>::new(&Embedder::new(TINY));
    codes.add_examples(7, &["world"]).unwrap();

    let greeting = greetings().classify(Query::new("hello"), 1).unwrap();
    assert_eq!((greeting[0].label, greeting[0].score), ("greeting", 1.0));
    let code = codes.classify(Query::new("world"), 1).unwrap();
    assert_eq!((code[0].label, code[0].score), (7, 1.0));
}

#[test]
fn classifiers_of_one_embedder_keep_their_own_labels() {
    let embedder = Embedder::new(TINY);
    let mut first = SemanticClassifier::<u8>::new(&embedder);
    let mut second = SemanticClassifier::<u8>::new(&embedder);
    first.add_examples(1, &["hello"]).unwrap();
    second.add_examples(2, &["hello"]).unwrap();

    let first_hits = first.classify(Query::new("hello"), 2).unwrap();
    let second_hits = second.classify(Query::new("hello"), 2).unwrap();
    assert_eq!(first_hits.len(), 1);
    assert_eq!(first_hits[0].label, 1);
    assert_eq!(second_hits.len(), 1);
    assert_eq!(second_hits[0].label, 2);
}

#[test]
fn conversations_of_one_embedder_keep_their_own_memory() {
    let embedder = Embedder::new(TINY);
    let mut first = Conversation::builder(embedder).context(2).build();
    let mut second = Conversation::builder(embedder).context(2).build();
    let executed = TurnOutcome::Executed((Action::TurnOn, vec![1]));

    assert_eq!(say(&mut first, "turn on desk lamp"), executed);
    assert_eq!(say(&mut first, "turn on it"), executed);
    assert_eq!(say(&mut second, "turn on it"), TurnOutcome::NeedTarget);
}

#[test]
fn corpus_hits_stay_borrowed_during_a_turn() {
    let model = TINY;
    // ANCHOR: assistant_setup
    struct Assistant {
        corpus: Corpus<u16>,
        conversation: Conversation<Action, TargetId>,
    }

    let embedder = Embedder::new(model);
    let mut assistant = Assistant {
        corpus: Corpus::new(embedder),
        conversation: Conversation::new(embedder),
    };
    assistant.corpus.insert("hello", 42);
    // ANCHOR_END: assistant_setup
    let hits = assistant.corpus.search(Query::new("hello"), 1).unwrap();
    let outcome = say(&mut assistant.conversation, "turn on desk lamp");
    assert_eq!(outcome, TurnOutcome::Executed((Action::TurnOn, vec![1])));
    assert_eq!((hits[0].text, *hits[0].payload), ("hello", 42));

    // ANCHOR: assistant_restart
    assistant.conversation = Conversation::new(embedder);
    let hits = assistant.corpus.search(Query::new("hello"), 1).unwrap();
    // ANCHOR_END: assistant_restart
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].text, *hits[0].payload), ("hello", 42));
}
