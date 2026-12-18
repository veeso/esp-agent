//! Exercises the firmware's serial walkthrough on the host.

extern crate alloc;

#[path = "../../esp-agent-model/tests/support/allocation_counter.rs"]
mod allocation_counter;
#[path = "../../../examples/common/src/console.rs"]
mod console;
#[path = "../../../examples/home-assistant/src/home.rs"]
mod home;

use esp_agent::model::{Embedder, Model, model};
use esp_agent::ranking::{Query, Ranking};
use esp_agent::turns::{Conversation, TurnQuery};

static TINY: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

#[test]
fn parsing_short_dim_commands_does_not_allocate() {
    use esp_agent::turns::TurnHandler;

    let home = home::Home::new(&Embedder::new(TINY));
    let embedder = Embedder::new(TINY);
    for input in ["dim desk lamp", "dim the lamp", "dim living room lights"] {
        let allocations = allocation_counter::allocations_during(|| {
            let command = home
                .parse(
                    std::hint::black_box(input),
                    &embedder,
                    1.0,
                    &TurnQuery::new(Ranking::word_overlap()),
                )
                .unwrap()
                .unwrap();
            assert_eq!(command.action, home::Action::BeginDim);
        });
        assert_eq!(allocations, 0, "{input}");
    }
}

#[test]
fn short_dim_reuses_the_description_match_from_the_spelling_probe() {
    use esp_agent::entity_resolution::TargetMatch;
    use esp_agent::turns::{TargetSelector, TurnHandler};

    static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");
    let embedder = Embedder::new(USEM);
    let home = home::Home::new(&embedder);
    let input = "dim the lamp next to the couch";
    let query = TurnQuery::new(Ranking::word_overlap());
    home.parse(input, &embedder, 1.0, &query).unwrap().unwrap();

    let allocations = allocation_counter::allocations_during(|| {
        let command = home.parse(input, &embedder, 0.20, &query).unwrap().unwrap();
        assert_eq!(command.action, home::Action::BeginDim);
        let TargetSelector::Explicit(selector) = command.target else {
            panic!("the short command should name a lamp");
        };
        let TargetMatch::Resolved(targets) = home.resolve_targets(selector) else {
            panic!("the description should resolve");
        };
        assert_eq!(targets, [home::Lamp::Floor]);
    });
    assert_eq!(allocations, 0);
}

fn say(
    home: &mut home::Home,
    conversation: &mut Conversation<home::Action, home::Lamp>,
    input: &str,
) -> String {
    home.respond(
        conversation,
        &console::SubmittedLine::Complete(input.into()),
    )
    .unwrap()
}

#[test]
fn brightness_question_allocates_only_the_returned_reply() {
    use esp_agent::turns::{TurnHandler, TurnOutcome};

    let mut home = home::Home::new(&Embedder::new(TINY));
    let done = home
        .dispatch(home::Action::BeginDim, &[home::Lamp::Desk])
        .unwrap();
    let outcome = TurnOutcome::Executed(done);
    let allocations = allocation_counter::allocations_during(|| {
        assert_eq!(home.reply(&outcome), "To what brightness?");
    });
    assert_eq!(allocations, 1);
}

#[test]
fn firmware_home_runs_the_serial_walkthrough() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut home = home::Home::new(&Embedder::new(TINY));
    for (input, reply, desk, floor) in [
        (
            "Dim it to 30 percent",
            "Please give the full command and name a lamp.",
            (false, 100),
            (false, 100),
        ),
        (
            "Dim the lamp to 37%",
            "Which lamp, the desk lamp or the floor lamp?",
            (false, 100),
            (false, 100),
        ),
        (
            "The desk one",
            "The desk lamp is at 37 percent.",
            (false, 37),
            (false, 100),
        ),
        (
            "Turn it on",
            "The desk lamp is on.",
            (true, 37),
            (false, 100),
        ),
        (
            "Turn on the living room lights",
            "The living room lights are on.",
            (true, 37),
            (true, 100),
        ),
        (
            "Dim it to 12%",
            "Which lamp, the desk lamp or the floor lamp?",
            (true, 37),
            (true, 100),
        ),
        (
            "Floor",
            "The floor lamp is at 12 percent.",
            (true, 37),
            (true, 12),
        ),
        (
            "Turn on it",
            "The floor lamp is on.",
            (true, 37),
            (true, 12),
        ),
        (
            "Dim it to 0 percent",
            "The floor lamp is at 0 percent.",
            (true, 37),
            (true, 0),
        ),
        (
            "Dim it to 100 percent",
            "The floor lamp is at 100 percent.",
            (true, 37),
            (true, 100),
        ),
        (
            "Dim it to 101 percent",
            "Sorry, I did not understand. Try \"Turn on the lamp\".",
            (true, 37),
            (true, 100),
        ),
        (
            "Dim it to three percent",
            "Sorry, I did not understand. Try \"Turn on the lamp\".",
            (true, 37),
            (true, 100),
        ),
    ] {
        assert_eq!(say(&mut home, &mut conversation, input), reply, "{input}");
        assert_eq!(home.state(home::Lamp::Desk), Some(desk), "{input}");
        assert_eq!(home.state(home::Lamp::Floor), Some(floor), "{input}");
    }
}

#[test]
fn empty_line_cancels_both_questions() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut home = home::Home::new(&Embedder::new(TINY));
    let empty = console::SubmittedLine::Complete(String::new());

    assert_eq!(home.respond(&mut conversation, &empty), None);
    assert!(say(&mut home, &mut conversation, "Dim the lamp").starts_with("Which lamp"));
    assert_eq!(
        home.respond(&mut conversation, &empty).as_deref(),
        Some("Okay, never mind.")
    );
    assert_eq!(
        say(&mut home, &mut conversation, "The desk one"),
        "Sorry, I did not understand. Try \"Turn on the lamp\"."
    );
    assert_eq!(
        say(&mut home, &mut conversation, "Dim desk lamp"),
        "To what brightness?"
    );
    assert_eq!(
        home.respond(&mut conversation, &empty).as_deref(),
        Some("Okay, never mind.")
    );
    assert_eq!(
        say(&mut home, &mut conversation, "37 percent"),
        "Sorry, I did not understand. Try \"Turn on the lamp\"."
    );
    assert_eq!(home.state(home::Lamp::Desk), Some((false, 100)));
    assert_eq!(
        say(&mut home, &mut conversation, "Turn it on"),
        "The desk lamp is on."
    );
    assert_eq!(home.state(home::Lamp::Desk), Some((true, 100)));
    assert_eq!(home.state(home::Lamp::Floor), Some((false, 100)));
}

#[test]
fn brightness_question_belongs_to_one_session() {
    let make_conversation = || {
        Conversation::builder(Embedder::new(TINY))
            .context(2)
            .build()
    };
    let (mut a, mut b) = (make_conversation(), make_conversation());
    let (mut first, mut second) = (
        home::Home::new(&Embedder::new(TINY)),
        home::Home::new(&Embedder::new(TINY)),
    );
    assert!(say(&mut first, &mut a, "Dim the lamp").starts_with("Which lamp"));
    assert!(say(&mut first, &mut a, "unrelated").starts_with("Which lamp"));
    for input in ["The desk one", "150 percent"] {
        assert_eq!(say(&mut first, &mut a, input), "To what brightness?");
        assert_eq!(first.state(home::Lamp::Desk), Some((false, 100)));
    }
    say(&mut second, &mut b, "37 percent");
    assert_eq!(second.state(home::Lamp::Desk), Some((false, 100)));
    assert_eq!(
        say(&mut first, &mut a, "37 percent"),
        "The desk lamp is at 37 percent."
    );
    assert_eq!(first.state(home::Lamp::Floor), Some((false, 100)));
    say(&mut first, &mut a, "52 percent");
    assert_eq!(first.state(home::Lamp::Desk), Some((false, 37)));
}

#[test]
fn brightness_question_can_only_finish_for_its_selected_device() {
    for line in [
        "turn on the lamp",
        "turn on the attic lamp",
        "turn on the floor lamp",
    ] {
        let mut a = Conversation::builder(Embedder::new(TINY))
            .context(2)
            .build();
        let mut h = home::Home::new(&Embedder::new(TINY));
        assert_eq!(say(&mut h, &mut a, "dim desk lamp"), "To what brightness?");
        say(&mut h, &mut a, line);
        say(&mut h, &mut a, "37 percent");
        assert_eq!(h.state(home::Lamp::Desk), Some((false, 100)));
        assert_eq!(h.state(home::Lamp::Floor).unwrap().1, 100);
    }
    for line in [
        "dim the floor lamp to 150%",
        "dim the attic lamp",
        "turn the lamp up",
    ] {
        let mut a = Conversation::builder(Embedder::new(TINY))
            .context(2)
            .build();
        let mut h = home::Home::new(&Embedder::new(TINY));
        assert_eq!(say(&mut h, &mut a, "dim desk lamp"), "To what brightness?");
        assert_ne!(say(&mut h, &mut a, line), "To what brightness?");
        say(&mut h, &mut a, "50 percent");
        assert_eq!(h.state(home::Lamp::Desk), Some((false, 100)), "{line}");
        assert_eq!(h.state(home::Lamp::Floor), Some((false, 100)), "{line}");
    }
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut home = home::Home::new(&Embedder::new(TINY));
    for (line, reply) in [
        (
            "dim desk lamp to 150%",
            r#"Sorry, I did not understand. Try "Turn on the lamp"."#,
        ),
        ("dim living room lights", "Please name one lamp to dim."),
    ] {
        assert_eq!(say(&mut home, &mut conversation, line), reply);
        say(&mut home, &mut conversation, "37 percent");
        assert_eq!(home.state(home::Lamp::Desk), Some((false, 100)));
        assert_eq!(home.state(home::Lamp::Floor), Some((false, 100)));
    }
    assert_eq!(
        say(
            &mut home,
            &mut conversation,
            "dim living room lights to 29%"
        ),
        "The living room lights are at 29 percent."
    );
    for id in [home::Lamp::Desk, home::Lamp::Floor] {
        assert_eq!(home.state(id), Some((false, 29)));
    }
}

#[test]
fn truncated_serial_input_cancels_brightness_only_for_commands() {
    for (prefix, expected_level) in [
        ("dim the floor lamp", 100),
        ("turn on the floor lamp", 100),
        ("switch on the floor lamp", 100),
        ("trun on the floor lamp", 100),
        ("shut down the floor lamp", 100),
        ("set the floor lamp to 40 percent", 100),
        ("unrelated", 37),
    ] {
        let mut conversation = Conversation::builder(Embedder::new(TINY))
            .context(2)
            .build();
        let mut home = home::Home::new(&Embedder::new(TINY));
        let mut editor = console::LineEditor::new();
        let mut submit = |input: &str| {
            for byte in input.bytes() {
                editor.push(byte);
            }
            assert_eq!(editor.push(b'\n'), console::Event::Submit);
            home.respond(&mut conversation, &editor.take_line())
                .unwrap()
        };
        assert_eq!(submit("dim desk lamp"), "To what brightness?");
        let padding = " ".repeat(console::MAX_LINE_BYTES);
        assert_eq!(
            submit(&format!("{prefix}{padding}")),
            "Please enter a shorter, complete command."
        );
        submit("37 percent");
        assert_eq!(
            home.state(home::Lamp::Desk),
            Some((false, expected_level)),
            "{prefix}"
        );
        assert_eq!(
            home.state(home::Lamp::Floor),
            Some((false, 100)),
            "{prefix}"
        );
    }
}

#[test]
fn paraphrase_supersedes_brightness_question() {
    static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");
    let mut conversation = Conversation::builder(Embedder::new(USEM))
        .context(2)
        .build();
    let mut home = home::Home::new(&Embedder::new(USEM));
    assert_eq!(
        say(&mut home, &mut conversation, "dim desk lamp"),
        "To what brightness?"
    );
    assert_eq!(
        say(&mut home, &mut conversation, "switch on the floor lamp"),
        "The floor lamp is on."
    );
    say(&mut home, &mut conversation, "37 percent");
    assert_eq!(home.state(home::Lamp::Desk), Some((false, 100)));
    assert_eq!(home.state(home::Lamp::Floor), Some((true, 100)));
    assert_eq!(
        say(&mut home, &mut conversation, "dim desk lamp"),
        "To what brightness?"
    );
    for line in ["please switch on the lamp", "37 percent"] {
        assert_eq!(
            say(&mut home, &mut conversation, line),
            "Which lamp, the desk lamp or the floor lamp?",
            "{line}"
        );
    }
    assert_eq!(home.state(home::Lamp::Desk), Some((false, 100)));
}

#[test]
fn a_description_names_the_lamp_by_meaning() {
    static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");
    let mut conversation = Conversation::builder(Embedder::new(USEM))
        .context(2)
        .build();
    let mut home = home::Home::new(&Embedder::new(USEM));
    assert_eq!(
        say(
            &mut home,
            &mut conversation,
            "turn on the lamp by the couch"
        ),
        "The floor lamp is on."
    );
    assert_eq!(home.state(home::Lamp::Floor), Some((true, 100)));
    assert_eq!(home.state(home::Lamp::Desk), Some((false, 100)));
}

#[test]
fn a_clause_or_trailing_rejection_does_not_switch_a_lamp() {
    static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");
    let embedder = Embedder::new(USEM);
    let mut conversation = Conversation::builder(embedder).context(2).build();
    let mut home = home::Home::new(&embedder);
    for line in [
        "turn on the desk lamp? no",
        "turn on the desk lamp not",
        "turn on the desk lamp; turn it off",
        "turn on the lamp next to the couch, no thanks",
        "turn on the lamp next to the couch and the desk lamp",
    ] {
        assert_eq!(
            say(&mut home, &mut conversation, line),
            r#"Sorry, I did not understand. Try "Turn on the lamp"."#,
            "{line}"
        );
        assert_eq!(home.state(home::Lamp::Desk), Some((false, 100)), "{line}");
        assert_eq!(home.state(home::Lamp::Floor), Some((false, 100)), "{line}");
    }
}

#[test]
fn short_dim_accepts_a_whole_alias_or_description() {
    static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");
    let embedder = Embedder::new(USEM);
    for (line, lamp, other, reply) in [
        (
            "dim desk",
            home::Lamp::Desk,
            home::Lamp::Floor,
            "The desk lamp is at 37 percent.",
        ),
        (
            "dmi desk one",
            home::Lamp::Desk,
            home::Lamp::Floor,
            "The desk lamp is at 37 percent.",
        ),
        (
            "dim the lamp by the couch",
            home::Lamp::Floor,
            home::Lamp::Desk,
            "The floor lamp is at 37 percent.",
        ),
        (
            "dim the lamp next to the couch",
            home::Lamp::Floor,
            home::Lamp::Desk,
            "The floor lamp is at 37 percent.",
        ),
    ] {
        let mut conversation = Conversation::builder(embedder).context(2).build();
        let mut home = home::Home::new(&embedder);
        assert_eq!(
            say(&mut home, &mut conversation, line),
            "To what brightness?",
            "{line}"
        );
        assert_eq!(home.state(lamp), Some((false, 100)), "{line}");
        assert_eq!(
            say(&mut home, &mut conversation, "37 percent"),
            reply,
            "{line}"
        );
        assert_eq!(home.state(lamp), Some((false, 37)), "{line}");
        assert_eq!(home.state(other), Some((false, 100)), "{line}");
    }
}

#[test]
fn a_short_dim_does_not_consume_brightness_arguments() {
    static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");
    let embedder = Embedder::new(USEM);
    let mut conversation = Conversation::builder(embedder).context(2).build();
    let mut home = home::Home::new(&embedder);
    for (line, reply, desk, floor) in [
        (
            "dim desk to 24 percent",
            "The desk lamp is at 24 percent.",
            24,
            100,
        ),
        (
            "dim the lamp next to the couch to 52%",
            "The floor lamp is at 52 percent.",
            24,
            52,
        ),
        (
            "dim desk lamp to 53 %",
            "The desk lamp is at 53 percent.",
            53,
            52,
        ),
    ] {
        assert_eq!(say(&mut home, &mut conversation, line), reply, "{line}");
        assert_eq!(home.state(home::Lamp::Desk), Some((false, desk)), "{line}");
        assert_eq!(
            home.state(home::Lamp::Floor),
            Some((false, floor)),
            "{line}"
        );
    }
    let unknown = r#"Sorry, I did not understand. Try "Turn on the lamp"."#;
    for line in [
        "dim desk lamp to 150%",
        "dim desk lamp to three percent",
        "dim desk lamp to three",
        "dim desk lamp to 30",
        "dim desk lamp to",
    ] {
        assert_eq!(say(&mut home, &mut conversation, line), unknown, "{line}");
        assert_eq!(
            say(&mut home, &mut conversation, "37 percent"),
            unknown,
            "{line}"
        );
        assert_eq!(home.state(home::Lamp::Desk), Some((false, 53)), "{line}");
        assert_eq!(home.state(home::Lamp::Floor), Some((false, 52)), "{line}");
    }
}

#[test]
fn home_understands_paraphrases_with_the_pinned_model() {
    static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");
    let mut conversation = Conversation::builder(Embedder::new(USEM))
        .context(2)
        .build();
    let mut home = home::Home::new(&Embedder::new(USEM));
    // ANCHOR: paraphrases
    let outcome = conversation
        .turn(
            Query::new("put the desk lamp on").with_ranking(Ranking::word_overlap()),
            0.20,
            &mut home,
        )
        .unwrap();
    // ANCHOR_END: paraphrases
    assert_eq!(home.reply(&outcome), "The desk lamp is on.");
    for (line, reply) in [
        ("trun on the floor lamp", "The floor lamp is on."),
        ("shut down the desk lamp", "The desk lamp is off."),
        (
            "set the floor lamp to 40 percent",
            "The floor lamp is at 40 percent.",
        ),
        (
            "set the desk lamp to 25%",
            "The desk lamp is at 25 percent.",
        ),
        (
            "what is the weather",
            "Sorry, I did not understand. Try \"Turn on the lamp\".",
        ),
    ] {
        assert_eq!(say(&mut home, &mut conversation, line), reply, "{line}");
    }
    assert_eq!(home.state(home::Lamp::Desk), Some((false, 25)));
    assert_eq!(home.state(home::Lamp::Floor), Some((true, 40)));
}

#[test]
fn home_understands_misspelled_commands_and_lamps() {
    static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");
    let which = "Which lamp, the desk lamp or the floor lamp?";
    let unknown = "Sorry, I did not understand. Try \"Turn on the lamp\".";
    let no_lamp = "Please give the full command and name a lamp.";
    for (line, reply) in [
        ("Tuna no the lamp", which),
        ("Turn on the lamb", which),
        ("Tuna no the lamb", which),
        ("turn no the lamp", which),
        ("tuna on the desk lamp", "The desk lamp is on."),
        ("turn on the desk lamb", "The desk lamp is on."),
        ("turn off the dsek lamp", "The desk lamp is off."),
        ("trun off the flor lamp", "The floor lamp is off."),
        (
            "dim the desk lamb to 30%",
            "The desk lamp is at 30 percent.",
        ),
        ("dim the lamb", which),
        ("put the desk lamp on", "The desk lamp is on."),
        ("put the desk lamp off", "The desk lamp is off."),
        ("switch the desk lamp on", "The desk lamp is on."),
        // As close to "on" as to "off".
        ("turn of the desk lamp", unknown),
        ("what is the weather", unknown),
        ("turn on the attic lamp", no_lamp),
        ("turn on the oven", no_lamp),
    ] {
        let mut conversation = Conversation::builder(Embedder::new(USEM))
            .context(2)
            .build();
        let mut home = home::Home::new(&Embedder::new(USEM));
        assert_eq!(say(&mut home, &mut conversation, line), reply, "{line}");
    }
}

#[test]
fn home_corrects_answers_and_follow_ups() {
    static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");
    let mut conversation = Conversation::builder(Embedder::new(USEM))
        .context(2)
        .build();
    let mut home = home::Home::new(&Embedder::new(USEM));
    let which = "Which lamp, the desk lamp or the floor lamp?";
    for (line, reply) in [
        ("Tuna no the lamp", which),
        ("flour lamp", "The floor lamp is on."),
        ("turn ti off", "The floor lamp is off."),
        ("turn on the lamb", which),
        ("the flor lam;", "The floor lamp is on."),
        ("dim ti", "To what brightness?"),
        ("60 precent", "The floor lamp is at 60 percent."),
    ] {
        assert_eq!(say(&mut home, &mut conversation, line), reply, "{line}");
    }
}

#[test]
fn serial_command_requires_the_entire_line() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut home = home::Home::new(&Embedder::new(TINY));
    let mut editor = console::LineEditor::new();
    let command = "Turn on the desk lamp";
    let padded = format!("{command:>width$}", width = console::MAX_LINE_BYTES);
    for (input, expected, desk_on) in [
        (
            format!("{padded} and the floor lamp"),
            "Please enter a shorter, complete command.",
            false,
        ),
        (padded, "The desk lamp is on.", true),
    ] {
        for byte in input.bytes() {
            editor.push(byte);
        }
        assert_eq!(editor.push(b'\n'), console::Event::Submit);
        let line = editor.take_line();
        assert_eq!(
            home.respond(&mut conversation, &line).as_deref(),
            Some(expected)
        );
        assert_eq!(home.state(home::Lamp::Desk), Some((desk_on, 100)));
        assert_eq!(home.state(home::Lamp::Floor), Some((false, 100)));
    }
}

#[test]
fn never_mind_drops_the_brightness_question() {
    let mut conversation = Conversation::builder(Embedder::new(TINY))
        .context(2)
        .build();
    let mut home = home::Home::new(&Embedder::new(TINY));

    assert!(say(&mut home, &mut conversation, "Dim the lamp").starts_with("Which lamp"));
    assert_eq!(
        say(&mut home, &mut conversation, "Never mind"),
        "Okay, never mind."
    );
    assert_eq!(
        say(&mut home, &mut conversation, "Dim desk lamp"),
        "To what brightness?"
    );
    assert_eq!(
        say(&mut home, &mut conversation, "cancel"),
        "Okay, never mind."
    );
    assert_eq!(
        say(&mut home, &mut conversation, "37 percent"),
        "Sorry, I did not understand. Try \"Turn on the lamp\"."
    );
    assert_eq!(home.state(home::Lamp::Desk), Some((false, 100)));
}
