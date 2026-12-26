//! Checks that a draft conversation reports exhausted memory and keeps no partial state.
//!
//! This binary holds only these tests, because it replaces the global allocator.

use std::cell::RefCell;

use esp_agent_entity_resolution::TargetMatch;
use esp_agent_model::{Model, model};
use esp_agent_ranking::{Query, Ranking, SearchError};
use esp_agent_turns::{
    Command, Conversation, DraftError, DraftLimits, Embedder, TurnCommands, TurnHandler, TurnQuery,
};

#[path = "../../esp-agent-model/tests/support/refusing_allocator.rs"]
mod refusing_allocator;

use refusing_allocator::with_allowance;

static MODEL: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

#[derive(TurnCommands)]
#[commands(drafts)]
enum Pick {
    #[command("pick {target}")]
    Pick,
}

/// A handler that returns a match allocated before the turn, and counts what it runs.
struct Handler {
    matched: RefCell<TargetMatch<u8>>,
    dispatched: usize,
}

impl Handler {
    fn new(matched: TargetMatch<u8>) -> Self {
        Self {
            matched: RefCell::new(matched),
            dispatched: 0,
        }
    }
}

impl TurnHandler<Pick> for Handler {
    type Target = u8;
    type Success = ();
    type Error = ();

    fn parse<'a>(
        &self,
        _: &'a str,
        _: &Embedder,
        _: f32,
        _: &TurnQuery<'_>,
    ) -> Result<Option<Command<'a, Pick>>, SearchError> {
        Ok(None)
    }

    fn resolve_targets(&self, _: &str) -> TargetMatch<u8> {
        self.matched.replace(TargetMatch::Missing)
    }

    fn matches_target(&self, _: u8, _: &str) -> bool {
        false
    }

    fn dispatch(&mut self, _: Pick, _: &[u8]) -> Result<(), ()> {
        self.dispatched += 1;
        Ok(())
    }
}

#[test]
fn draft_clarification_fails_before_retaining_partial_choices() {
    let mut c = Conversation::builder(Embedder::new(MODEL))
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Pick, u8>();
    let mut h = Handler::new(TargetMatch::Ambiguous(vec![1, 2]));
    let q = Query::new("pick lamp").with_ranking(Ranking::semantic());
    let result = with_allowance(0, || c.turn(q, 1.0, &mut h));
    assert!(matches!(result, Err(DraftError::OutOfMemory)));
    assert!(!c.cancel());
    assert_eq!(h.dispatched, 0);
}

#[test]
fn draft_reserves_the_remembered_targets_before_it_dispatches() {
    let mut c = Conversation::builder(Embedder::new(MODEL))
        .context(2)
        .drafts(DraftLimits::default())
        .build::<Pick, u8>();
    let mut h = Handler::new(TargetMatch::Resolved(vec![1]));
    let q = Query::new("pick lamp").with_ranking(Ranking::semantic());
    let result = with_allowance(0, || c.turn(q, 1.0, &mut h));
    assert!(matches!(result, Err(DraftError::OutOfMemory)));
    assert_eq!(h.dispatched, 0);
}
