//! Checks that the facade's items are the layer crates' items, and that search and
//! conversation work side by side with their own payload and action types.

use core::fmt::Debug;

use esp_agent::Agent;
use esp_agent::chunker::{ChunkConfig, ChunkError, Chunker};
use esp_agent::classifier::SemanticClassifier;
use esp_agent::entity_resolution::{
    Entity, EntityCatalog, EntityResolver, ResolvePolicy, ResolveScope, TargetCatalog,
};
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

/// Asserts that two values have one concrete type and the same state.
fn assert_same<T: Debug>(factory: &T, direct: &T) {
    assert_eq!(format!("{factory:?}"), format!("{direct:?}"));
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
    let agent = Agent::new(TINY);
    takes(
        &agent.conversation(),
        &agent.corpus(),
        agent.model(),
        &agent.classifier(),
        &agent.chunker(recursive(8)).unwrap(),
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
fn factory_and_direct_construction_agree() {
    let mut config = EmbedderConfig::default();
    config.max_length = 8;
    config.normalize = false;
    let embedder = Embedder::with_config(TINY, config);
    let agent = Agent::with_config(TINY, config);

    assert_same(&agent.corpus::<u32>(), &Corpus::new(embedder));
    assert_same(
        &agent.classifier::<u8>(),
        &SemanticClassifier::new(&embedder),
    );
    assert_same(
        &agent.conversation::<Action, TargetId>(),
        &Conversation::new(embedder),
    );
    assert_same(
        &agent
            .conversation_builder()
            .context(4)
            .build::<Action, TargetId>(),
        &Conversation::builder(embedder).context(4).build(),
    );
    assert_same(
        &agent.chunker(recursive(8)).unwrap(),
        &Chunker::new(&embedder, recursive(8)).unwrap(),
    );
    // The limit comes from the settings of the agent, and the factory keeps the validation.
    assert_eq!(
        agent.chunker(recursive(9)).unwrap_err(),
        ChunkError::MaxAboveEmbedderLimit
    );

    let lamps = || {
        let mut catalog = EntityCatalog::<u8, ()>::new();
        catalog
            .insert(Entity::new(1, "desk").with_description("hello"))
            .unwrap();
        catalog
            .insert(Entity::new(2, "floor").with_description("world"))
            .unwrap();
        catalog
    };
    let factory = agent.entity_resolver(lamps()).unwrap();
    let direct = EntityResolver::new(&embedder, lamps(), ResolvePolicy::DEFAULT).unwrap();
    assert_same(&factory, &direct);
    for text in ["hello", "world", "fox", "desk"] {
        assert_eq!(
            factory.resolve(Query::new(text), ResolveScope::Global),
            direct.resolve(Query::new(text), ResolveScope::Global)
        );
    }
}

#[test]
fn classifiers_outlive_their_agent_and_choose_their_label_type() {
    fn greetings() -> SemanticClassifier<&'static str> {
        let agent = Agent::new(TINY);
        let mut classifier = agent.classifier();
        classifier.add_examples("greeting", &["hello"]).unwrap();
        classifier
    }
    let mut codes = Agent::new(TINY).classifier::<u8>();
    codes.add_examples(7, &["world"]).unwrap();

    let greeting = greetings().classify(Query::new("hello"), 1).unwrap();
    assert_eq!((greeting[0].label, greeting[0].score), ("greeting", 1.0));
    let code = codes.classify(Query::new("world"), 1).unwrap();
    assert_eq!((code[0].label, code[0].score), (7, 1.0));
}

#[test]
fn classifiers_of_one_agent_keep_their_own_labels() {
    let agent = Agent::new(TINY);
    let mut first = agent.classifier::<u8>();
    let mut second = agent.classifier::<u8>();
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
fn conversations_of_one_agent_keep_their_own_memory() {
    let agent = Agent::new(TINY);
    let mut first = agent.conversation_builder().context(2).build();
    let mut second = agent.conversation_builder().context(2).build();
    let executed = TurnOutcome::Executed((Action::TurnOn, vec![1]));

    assert_eq!(say(&mut first, "turn on desk lamp"), executed);
    assert_eq!(say(&mut first, "turn on it"), executed);
    assert_eq!(say(&mut second, "turn on it"), TurnOutcome::NeedTarget);
}

#[test]
fn corpus_hits_stay_borrowed_during_a_turn() {
    let agent = Agent::new(TINY);
    let mut corpus = agent.corpus();
    corpus.insert("hello", 42_u16);
    let mut conversation = agent.conversation();

    let hits = corpus.search(Query::new("hello"), 1).unwrap();
    let outcome = say(&mut conversation, "turn on desk lamp");

    assert_eq!(outcome, TurnOutcome::Executed((Action::TurnOn, vec![1])));
    assert_eq!((hits[0].text, *hits[0].payload), ("hello", 42));
}
