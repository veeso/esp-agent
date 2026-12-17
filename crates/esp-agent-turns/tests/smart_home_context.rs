//! Checks that a conversation clarifies and remembers command targets across turns.

use core::cell::Cell;

use esp_agent_entity_resolution::TargetMatch;
use esp_agent_model::{Model, model};
use esp_agent_ranking::{Query, Ranking, SearchError};
use esp_agent_turns::{
    Command, Conversation, Embedder, TargetSelector, TurnHandler, TurnOutcome, TurnQuery,
};

type TargetId = u32;

static TINY: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");
const DESK: TargetId = 1;
const FLOOR: TargetId = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Action {
    TurnOn,
    SetBrightness(u8),
}

#[derive(Default)]
struct House {
    calls: Vec<(Action, Vec<TargetId>)>,
    fail: bool,
    floor_removed: bool,
    parses: Cell<usize>,
    cancelled: Vec<Option<Action>>,
}

#[test]
fn handwritten_exact_handler_refuses_word_overlap_before_parsing() {
    let mut conversation = Conversation::builder(Embedder::new(TINY)).build();
    let mut house = House::default();
    let query = Query::new("Turn on the desk lamp").with_ranking(Ranking::word_overlap());
    assert_eq!(
        conversation.turn(query, 1.0, &mut house),
        Err(SearchError::UnsupportedRanking),
    );
    assert_eq!(house.parses.get(), 0);
    assert!(house.calls.is_empty());
}

/// Reads the two commands of the house from a whole line.
fn read(input: &str) -> Option<Command<'_, Action>> {
    if let Some(target) = input.strip_prefix("Turn on the ") {
        return Some(Command {
            action: Action::TurnOn,
            target: TargetSelector::Explicit(target),
        });
    }
    let (target, brightness) = input
        .strip_prefix("Dim ")?
        .strip_suffix(" percent")?
        .rsplit_once(" to ")?;
    let brightness = brightness.parse::<u8>().ok().filter(|n| *n <= 100)?;
    Some(Command {
        action: Action::SetBrightness(brightness),
        target: if target == "it" {
            TargetSelector::Previous
        } else {
            TargetSelector::Explicit(target)
        },
    })
}

impl TurnHandler<Action> for House {
    type Target = TargetId;
    type Success = Action;
    type Error = &'static str;

    fn parse<'a>(
        &self,
        input: &'a str,
        _: &Embedder,
        _: f32,
        _: &TurnQuery<'_>,
    ) -> Result<Option<Command<'a, Action>>, SearchError> {
        self.parses.set(self.parses.get() + 1);
        Ok(read(input))
    }

    fn resolve_targets(&self, selector: &str) -> TargetMatch<TargetId> {
        match selector {
            "lamp" => TargetMatch::Ambiguous(vec![DESK, FLOOR]),
            "desk lamp" => TargetMatch::Resolved(vec![DESK]),
            "floor lamp" => TargetMatch::Resolved(vec![FLOOR]),
            "living room lights" => TargetMatch::Resolved(vec![DESK, FLOOR]),
            "empty room" => TargetMatch::Resolved(vec![]),
            "unavailable lamps" => TargetMatch::Ambiguous(vec![]),
            _ => TargetMatch::Missing,
        }
    }

    fn matches_target(&self, target: TargetId, reply: &str) -> bool {
        if target == FLOOR && self.floor_removed {
            return false;
        }
        matches!(
            (target, reply),
            (DESK, "The desk one" | "desk lamp" | "lamp")
                | (FLOOR, "The floor one" | "floor lamp" | "lamp")
        )
    }

    fn dispatch(
        &mut self,
        action: Action,
        targets: &[TargetId],
    ) -> Result<Self::Success, Self::Error> {
        self.calls.push((action.clone(), targets.to_vec()));
        if self.fail {
            Err("device unavailable")
        } else {
            Ok(action)
        }
    }

    fn cancels(&self, input: &str) -> bool {
        input.eq_ignore_ascii_case("never mind")
    }

    fn on_cancel(&mut self, pending: Option<Action>) {
        self.cancelled.push(pending);
    }
}

fn contextual(max_targets: usize) -> Conversation<Action, TargetId> {
    Conversation::builder(Embedder::new(TINY))
        .context(max_targets)
        .build()
}

#[test]
fn clarifies_then_reuses_target_for_another_function() {
    let mut conversation = contextual(2);
    let mut house = House::default();

    assert_eq!(
        conversation
            .turn(Query::new("Turn on the lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Clarify(vec![DESK, FLOOR])
    );
    assert!(house.calls.is_empty());
    assert_eq!(
        conversation
            .turn(Query::new("The desk one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::TurnOn)
    );
    assert_eq!(
        conversation
            .turn(Query::new("Dim it to 30 percent"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::SetBrightness(30))
    );
    assert_eq!(
        house.calls,
        [
            (Action::TurnOn, vec![DESK]),
            (Action::SetBrightness(30), vec![DESK]),
        ]
    );

    assert_eq!(
        conversation
            .turn(
                Query::new("Turn on the living room lights"),
                1.0,
                &mut house
            )
            .unwrap(),
        TurnOutcome::Executed(Action::TurnOn)
    );
    assert_eq!(house.calls[2], (Action::TurnOn, vec![DESK, FLOOR]));
    assert_eq!(
        conversation
            .turn(Query::new("Dim it to 30 percent"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Clarify(vec![DESK, FLOOR])
    );
    assert_eq!(house.calls.len(), 3);
    assert_eq!(
        conversation
            .turn(Query::new("The floor one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::SetBrightness(30))
    );
    assert_eq!(
        &house.calls[3..],
        [(Action::SetBrightness(30), vec![FLOOR])]
    );
}

#[test]
fn clarification_retains_the_original_brightness_argument() {
    let mut conversation = contextual(2);
    let mut house = House::default();

    assert_eq!(
        conversation
            .turn(Query::new("Dim lamp to 40 percent"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Clarify(vec![DESK, FLOOR])
    );
    assert_eq!(
        conversation
            .turn(Query::new("The floor one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::SetBrightness(40))
    );
    assert_eq!(house.calls, [(Action::SetBrightness(40), vec![FLOOR])]);
}

#[test]
fn custom_handler_that_does_not_report_availability_keeps_pending_choices() {
    let mut conversation = contextual(2);
    let mut house = House::default();
    assert_eq!(
        conversation
            .turn(Query::new("Turn on the lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Clarify(vec![DESK, FLOOR])
    );
    house.floor_removed = true;
    assert_eq!(
        conversation
            .turn(Query::new("The floor one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Clarify(vec![DESK, FLOOR])
    );
    assert!(house.calls.is_empty());
}

#[test]
fn memory_defaults_to_disabled_and_zero_disables_it() {
    for mut conversation in [
        Conversation::new(Embedder::new(TINY)),
        Conversation::builder(Embedder::new(TINY)).build(),
        Conversation::builder(Embedder::new(TINY))
            .context(0)
            .build(),
    ] {
        let mut house = House::default();
        assert_eq!(
            conversation
                .turn(Query::new("Turn on the lamp"), 1.0, &mut house)
                .unwrap(),
            TurnOutcome::NeedTarget
        );
        assert_eq!(
            conversation
                .turn(Query::new("The desk one"), 1.0, &mut house)
                .unwrap(),
            TurnOutcome::Unrecognized
        );
        assert_eq!(
            conversation
                .turn(Query::new("Turn on the desk lamp"), 1.0, &mut house)
                .unwrap(),
            TurnOutcome::Executed(Action::TurnOn)
        );
        assert_eq!(
            conversation
                .turn(Query::new("Dim it to 30 percent"), 1.0, &mut house)
                .unwrap(),
            TurnOutcome::NeedTarget
        );
        assert_eq!(house.calls, [(Action::TurnOn, vec![DESK])]);
    }
}

#[test]
fn refuses_to_keep_partial_choice_or_target_lists() {
    let mut conversation = contextual(1);
    let mut house = House::default();

    assert_eq!(
        conversation
            .turn(Query::new("Turn on the lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::NeedTarget
    );
    assert_eq!(
        conversation
            .turn(Query::new("The desk one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert!(house.calls.is_empty());

    assert_eq!(
        conversation
            .turn(Query::new("Turn on the desk lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::TurnOn)
    );
    assert_eq!(
        conversation
            .turn(
                Query::new("Turn on the living room lights"),
                1.0,
                &mut house
            )
            .unwrap(),
        TurnOutcome::Executed(Action::TurnOn)
    );
    assert_eq!(
        conversation
            .turn(Query::new("Dim it to 30 percent"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::NeedTarget
    );
    assert_eq!(
        house.calls,
        [
            (Action::TurnOn, vec![DESK]),
            (Action::TurnOn, vec![DESK, FLOOR])
        ]
    );
}

#[test]
fn separate_conversations_have_separate_memories() {
    let mut first = contextual(2);
    let mut second = contextual(2);
    let mut house = House::default();

    assert_eq!(
        first
            .turn(Query::new("Turn on the lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Clarify(vec![DESK, FLOOR])
    );
    assert_eq!(
        second
            .turn(Query::new("The desk one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert_eq!(
        first
            .turn(Query::new("The desk one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::TurnOn)
    );
    assert_eq!(
        second
            .turn(Query::new("Dim it to 30 percent"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::NeedTarget
    );
    assert_eq!(house.calls, [(Action::TurnOn, vec![DESK])]);
}

#[test]
fn cloned_conversations_keep_pending_actions_and_successful_targets() {
    let mut first = contextual(2);
    let mut house = House::default();
    assert_eq!(
        first
            .turn(Query::new("Turn on the lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Clarify(vec![DESK, FLOOR])
    );
    let mut second = first.clone();
    first
        .turn(Query::new("The desk one"), 1.0, &mut house)
        .unwrap();
    second
        .turn(Query::new("The floor one"), 1.0, &mut house)
        .unwrap();
    let mut third = second.clone();
    first
        .turn(Query::new("Dim it to 10 percent"), 1.0, &mut house)
        .unwrap();
    third
        .turn(Query::new("Dim it to 20 percent"), 1.0, &mut house)
        .unwrap();
    assert_eq!(
        house.calls,
        [
            (Action::TurnOn, vec![DESK]),
            (Action::TurnOn, vec![FLOOR]),
            (Action::SetBrightness(10), vec![DESK]),
            (Action::SetBrightness(20), vec![FLOOR]),
        ]
    );
}

#[test]
fn unrecognized_lines_are_parsed_once_and_never_dispatched() {
    let mut conversation = contextual(2);
    let mut house = House::default();

    assert_eq!(
        conversation
            .turn(Query::new("hello"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert_eq!(
        conversation
            .turn(Query::new("zzzzz"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert_eq!(house.parses.get(), 2);
    assert!(house.calls.is_empty());
}

#[test]
fn reply_matching_both_choices_keeps_the_question_open() {
    let mut conversation = contextual(2);
    let mut house = House::default();
    for input in ["Turn on the lamp", "lamp"] {
        assert_eq!(
            conversation
                .turn(Query::new(input), 1.0, &mut house)
                .unwrap(),
            TurnOutcome::Clarify(vec![DESK, FLOOR])
        );
    }
    assert!(house.calls.is_empty());
    assert_eq!(
        conversation
            .turn(Query::new("The desk one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::TurnOn)
    );
    assert_eq!(house.calls, [(Action::TurnOn, vec![DESK])]);
}

#[test]
fn unresolved_reply_keeps_the_prompt_and_new_command_replaces_it() {
    let mut conversation = contextual(2);
    let mut house = House::default();

    for input in ["Turn on the lamp", "the ceiling one"] {
        assert_eq!(
            conversation
                .turn(Query::new(input), 1.0, &mut house)
                .unwrap(),
            TurnOutcome::Clarify(vec![DESK, FLOOR])
        );
    }
    assert!(house.calls.is_empty());
    assert_eq!(
        conversation
            .turn(Query::new("Dim floor lamp to 40 percent"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::SetBrightness(40))
    );
    assert_eq!(
        conversation
            .turn(Query::new("The desk one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert_eq!(house.calls, [(Action::SetBrightness(40), vec![FLOOR])]);
}

#[test]
fn failed_dispatch_preserves_the_last_successful_target() {
    let mut conversation = contextual(2);
    let mut house = House::default();
    assert_eq!(
        conversation
            .turn(Query::new("Turn on the desk lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::TurnOn)
    );
    house.fail = true;
    assert_eq!(
        conversation
            .turn(Query::new("Turn on the floor lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Failed("device unavailable")
    );
    house.fail = false;
    assert_eq!(
        conversation
            .turn(Query::new("Dim it to 30 percent"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::SetBrightness(30))
    );
    assert_eq!(
        house.calls,
        [
            (Action::TurnOn, vec![DESK]),
            (Action::TurnOn, vec![FLOOR]),
            (Action::SetBrightness(30), vec![DESK])
        ]
    );
}

#[test]
fn explicit_selector_without_available_devices_never_dispatches() {
    for input in [
        "Turn on the unknown lamp",
        "Turn on the empty room",
        "Turn on the unavailable lamps",
    ] {
        let mut conversation = contextual(2);
        let mut house = House::default();
        assert_eq!(
            conversation
                .turn(Query::new(input), 1.0, &mut house)
                .unwrap(),
            TurnOutcome::NeedTarget,
            "{input}"
        );
        assert!(house.calls.is_empty(), "{input}");
    }
}

#[test]
fn cancel_drops_the_question_and_keeps_the_last_target() {
    let mut conversation = contextual(2);
    let mut house = House::default();

    assert!(!conversation.cancel());
    conversation
        .turn(Query::new("Turn on the desk lamp"), 1.0, &mut house)
        .unwrap();
    assert_eq!(
        conversation
            .turn(Query::new("Turn on the lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Clarify(vec![DESK, FLOOR])
    );
    // ANCHOR: cancel
    // The user did not answer "Which lamp?" in time.
    let was_pending = conversation.cancel();
    // ANCHOR_END: cancel
    assert!(was_pending);
    assert!(!conversation.cancel());
    assert_eq!(
        conversation
            .turn(Query::new("The desk one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert_eq!(
        conversation
            .turn(Query::new("Dim it to 30 percent"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::SetBrightness(30))
    );
    assert_eq!(
        house.calls,
        [
            (Action::TurnOn, vec![DESK]),
            (Action::SetBrightness(30), vec![DESK]),
        ]
    );
}

#[test]
fn cancel_only_affects_one_clone() {
    let mut conversation = contextual(2);
    let mut house = House::default();

    conversation
        .turn(Query::new("Turn on the lamp"), 1.0, &mut house)
        .unwrap();
    let mut clone = conversation.clone();
    assert!(conversation.cancel());
    assert_eq!(
        clone
            .turn(Query::new("The floor one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::TurnOn)
    );
    assert_eq!(house.calls, [(Action::TurnOn, vec![FLOOR])]);
}

#[test]
fn forget_clears_targets_and_keeps_the_limit() {
    let mut conversation = contextual(2);
    let mut house = House::default();

    // ANCHOR: forget
    conversation
        .turn(Query::new("Turn on the desk lamp"), 1.0, &mut house)
        .unwrap();
    conversation
        .turn(Query::new("Turn on the lamp"), 1.0, &mut house)
        .unwrap();
    // A new person starts talking to the device.
    conversation.forget();
    assert_eq!(
        conversation
            .turn(Query::new("Dim it to 30 percent"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::NeedTarget
    );
    // ANCHOR_END: forget
    assert_eq!(
        conversation
            .turn(Query::new("Turn on the lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Clarify(vec![DESK, FLOOR])
    );
    conversation.forget();
    assert_eq!(
        conversation
            .turn(Query::new("The desk one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert_eq!(house.calls, [(Action::TurnOn, vec![DESK])]);
}

#[test]
fn forget_after_a_completed_command_preserves_the_one_target_limit() {
    let mut conversation = contextual(1);
    let mut house = House::default();

    assert_eq!(
        conversation
            .turn(Query::new("Turn on the desk lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::TurnOn)
    );
    conversation.forget();
    assert_eq!(
        conversation
            .turn(Query::new("Dim it to 30 percent"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::NeedTarget
    );
    assert_eq!(
        conversation
            .turn(Query::new("Turn on the lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::NeedTarget
    );
    assert_eq!(house.calls, [(Action::TurnOn, vec![DESK])]);
}

#[test]
fn cancel_and_forget_do_nothing_without_memory() {
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let mut house = House::default();

    assert!(!conversation.cancel());
    conversation.forget();
    assert_eq!(
        conversation
            .turn(Query::new("Turn on the desk lamp"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::TurnOn)
    );
    assert!(!conversation.cancel());
    assert_eq!(
        conversation
            .turn(Query::new("Dim it to 30 percent"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::NeedTarget
    );
    assert_eq!(house.calls, [(Action::TurnOn, vec![DESK])]);
}

#[test]
fn cancel_phrase_drops_the_question_and_keeps_the_last_target() {
    let mut conversation = contextual(2);
    let mut house = House::default();

    conversation
        .turn(Query::new("Turn on the desk lamp"), 1.0, &mut house)
        .unwrap();
    conversation
        .turn(Query::new("Dim lamp to 30 percent"), 1.0, &mut house)
        .unwrap();
    let parses = house.parses.get();
    assert_eq!(
        conversation
            .turn(Query::new("never mind"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Cancelled
    );
    assert_eq!(house.parses.get(), parses);
    assert_eq!(house.cancelled, [Some(Action::SetBrightness(30))]);
    assert_eq!(
        conversation
            .turn(Query::new("The desk one"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Unrecognized
    );
    assert_eq!(
        conversation
            .turn(Query::new("Dim it to 40 percent"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Executed(Action::SetBrightness(40))
    );
    assert_eq!(
        house.calls,
        [
            (Action::TurnOn, vec![DESK]),
            (Action::SetBrightness(40), vec![DESK]),
        ]
    );
}

#[test]
fn cancel_phrase_without_a_question_still_cancels() {
    let mut conversation = Conversation::new(Embedder::new(TINY));
    let mut house = House::default();

    assert_eq!(
        conversation
            .turn(Query::new("never mind"), 1.0, &mut house)
            .unwrap(),
        TurnOutcome::Cancelled
    );
    assert_eq!(house.cancelled, [None]);
    assert!(house.calls.is_empty());
}
