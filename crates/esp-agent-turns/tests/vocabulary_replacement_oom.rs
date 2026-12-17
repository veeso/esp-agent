//! Checks how command handlers replace vocabularies when memory runs out.
//!
//! This binary holds only these tests, because it replaces the global allocator.

use esp_agent_entity_resolution::TargetCatalog;
use esp_agent_model::{Model, model};
use esp_agent_ranking::{LexicalConfig, Ranking};
use esp_agent_turns::{
    Command, CommandHandler, Embedder, RuntimeVocabulary, TargetSelector, TurnCommands,
    TurnHandler, TurnQuery, Vocabulary, VocabularyError, targets,
};

type TargetId = u32;

#[path = "../../esp-agent-model/tests/support/refusing_allocator.rs"]
mod refusing_allocator;

use refusing_allocator::with_allowance;

static TINY: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

static LAMPS: TargetCatalog<TargetId> = targets! {
    device Luna = 1, "Luna" {}
    device Sole = 2, "Sole" {}
    choose "lamp" from [Luna, Sole];
};

#[derive(TurnCommands)]
enum Action {
    #[command("dim {target} to {level}")]
    Dim { level: u8 },
}

#[test]
fn ordinary_vocabulary_replacement_needs_no_allocation() {
    let mut handler = CommandHandler::new(&LAMPS, Vocabulary::<Action>::derived(), |_, _: &[_]| {
        Ok::<_, core::convert::Infallible>(())
    });
    let mut replacement = RuntimeVocabulary::<Action>::new();
    replacement
        .insert_explicit("Dim", "imposta {target} al {level}%")
        .unwrap();
    with_allowance(0, || handler.set_vocabulary(replacement));
    let command = handler
        .parse(
            "imposta Luna al 50%",
            &Embedder::new(TINY),
            1.0,
            &TurnQuery::new(Default::default()),
        )
        .unwrap()
        .unwrap();
    assert!(matches!(command.action, Action::Dim { level: 50 }));
}

#[test]
fn try_set_vocabulary_keeps_the_previous_pair_when_memory_runs_out() {
    let mut old = RuntimeVocabulary::<Action>::new();
    old.insert_explicit("Dim", "hello {target} al {level}%")
        .unwrap();
    let mut new = RuntimeVocabulary::<Action>::new();
    new.insert_explicit("Dim", "regola {target} al {level}%")
        .unwrap();
    new.insert_explicit("Dim", "abbassa {target} al {level}%")
        .unwrap();
    new.insert_cancel("lascia stare").unwrap();
    let mut handler =
        CommandHandler::new(&LAMPS, old, |_: Action, _: &[TargetId]| Ok::<(), ()>(()))
            .with_lexical_index(LexicalConfig::default())
            .unwrap();
    let embedder = Embedder::new(TINY);
    let parses = |handler: &CommandHandler<'_, Action, _, TargetCatalog<TargetId>, _, true>,
                  line: &str| {
        handler
            .parse(line, &embedder, 1.0, &TurnQuery::default())
            .unwrap()
            .is_some()
    };
    let postings = handler.lexical_index().unwrap();
    let rows = postings.len();
    let size = postings.heap_size();
    let fingerprint = postings.fingerprint();
    let lexical = TurnQuery::new(Ranking::lexical());
    // Omit "al" to force fallback. "hello" is in TINY and only in the old postings.
    let fallback = "hello Luna 30%";
    assert!(!parses(&handler, fallback));

    // Fail the first allocation of the swap, then the second, until none is left to fail.
    let mut allowed = 0;
    loop {
        let replacement = new.clone();
        let result = with_allowance(allowed, || handler.try_set_vocabulary(replacement));
        let Err(error) = result else {
            break;
        };
        assert_eq!(error, VocabularyError::OutOfMemory, "allocation {allowed}");
        assert!(
            parses(&handler, "hello Luna al 30%"),
            "allocation {allowed}"
        );
        assert!(
            !parses(&handler, "regola Luna al 30%"),
            "allocation {allowed}"
        );
        assert!(
            matches!(
                handler.parse(fallback, &embedder, 0.4, &lexical).unwrap(),
                Some(Command {
                    action: Action::Dim { level: 30 },
                    target: TargetSelector::Explicit("Luna"),
                })
            ),
            "allocation {allowed} changed lexical fallback"
        );
        let postings = handler.lexical_index().unwrap();
        assert_eq!(postings.len(), rows, "allocation {allowed}");
        assert_eq!(postings.heap_size(), size, "allocation {allowed}");
        assert_eq!(postings.fingerprint(), fingerprint, "allocation {allowed}");
        allowed += 1;
        assert!(allowed < 200, "the swap never succeeded");
    }
    assert!(
        allowed > 3,
        "only {allowed} allocations were there to refuse"
    );
    assert!(parses(&handler, "regola Luna al 30%"));
    assert!(!parses(&handler, "hello Luna al 30%"));
    assert!(
        handler
            .parse(fallback, &embedder, 0.4, &lexical)
            .unwrap()
            .is_none()
    );
    assert_eq!(handler.lexical_index().unwrap().len(), 3);
}
