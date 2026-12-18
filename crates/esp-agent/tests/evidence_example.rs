//! Answers the prompts that the banner of the `evidence` example lists.

extern crate alloc;

#[path = "../../../examples/evidence/src/manual.rs"]
mod manual;
#[path = "../../../examples/evidence/src/answer.rs"]
mod output;
#[path = "../../../examples/evidence/src/routes.rs"]
mod routes;

use esp_agent::chunker::{ChunkConfig, Chunker};
use esp_agent::evidence::{EvidenceExtractor, EvidenceLimits};
use esp_agent::model::{Model, model};
use esp_agent::ranking::Query;
use esp_agent::{Embedder, EmbedderConfig};

static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");

/// Returns every line the example prints for `question`, checking its source bytes.
fn answer(question: &str, limits: EvidenceLimits) -> Vec<String> {
    let embedder = Embedder::new(USEM);
    let corpus = manual::index(&embedder);
    let candidates = corpus.search(Query::new(question), manual::TOP_K).unwrap();
    let evidence = EvidenceExtractor::new(&embedder)
        .extract(question, &candidates, limits)
        .unwrap();
    for span in &evidence.spans {
        let source = span.source_range(span.payload.range.start);
        assert_eq!(&manual::TEXT[source], span.text);
    }
    let mut lines = Vec::new();
    output::render(&evidence, |line| lines.push(line.to_string()));
    lines
}

#[test]
fn banner_prompts_return_their_evidence_with_valid_source_bytes() {
    let motor_protection = concat!(
        "The controller stops the pump when the motor temperature exceeds 85°C. ",
        "Then error E42 is shown on the display. ",
        "The pump restarts only after the temperature falls below 60°C.",
    );
    let cases = [
        (
            "At what motor temperature does the pump stop?",
            "motor-protection",
            motor_protection,
        ),
        (
            "What does error E42 mean?",
            "motor-protection",
            motor_protection,
        ),
        (
            "How often should the impeller seal be replaced?",
            "maintenance",
            "Before opening the housing, disconnect the mains supply and wait 5 minutes.",
        ),
        (
            "How do I start a firmware update?",
            "firmware-update",
            "Do not update the firmware while the pump is running.",
        ),
    ];
    for (question, section, expected) in cases {
        let lines = answer(question, manual::LIMITS);
        let displayed: Vec<_> = lines
            .iter()
            .filter(|line| !line.starts_with("Omitted evidence:"))
            .collect();
        assert_eq!(displayed.len(), 2, "{question}: {lines:?}");
        let (_, attribution) = displayed[0].split_once(' ').unwrap();
        let (tag, bounds) = attribution.split_once(", bytes ").unwrap();
        assert_eq!(tag, section, "{question}: {lines:?}");
        let (start, end) = bounds.split_once("..").unwrap();
        let range = start.parse::<usize>().unwrap()..end.parse::<usize>().unwrap();
        assert_eq!(
            manual::TEXT.get(range),
            Some(displayed[1].as_str()),
            "{question}: {lines:?}"
        );
        if section == "motor-protection" {
            assert_eq!(displayed[1], expected, "{question}: {lines:?}");
        } else {
            assert!(displayed[1].contains(expected), "{question}: {lines:?}");
        }
        assert!(
            lines
                .iter()
                .all(|line| !line.contains("45°C") && !line.contains("E43")),
            "{question}: {lines:?}"
        );
    }
}

#[test]
fn a_budget_that_splits_a_procedure_does_not_index_its_fragments() {
    let budget = 19;
    let normal = Embedder::new(USEM);
    let procedure = manual::TEXT.split("\n\n").nth(4).unwrap();
    let split = Chunker::new(
        &normal,
        ChunkConfig::Recursive {
            min_tokens: 0,
            max_tokens: budget,
            overlap_tokens: 0,
            separators: &["\n\n", "\n", ". "],
        },
    )
    .unwrap()
    .split(1, procedure)
    .unwrap();
    assert!(split.iter().any(|part| {
        part.text
            .trim_start()
            .starts_with("Replace the impeller seal")
    }));

    let mut config = EmbedderConfig::default();
    config.max_length = budget;
    let constrained = Embedder::with_config(USEM, config);
    let corpus = manual::index(&constrained);
    let hits = corpus
        .search(
            Query::new("How often should the impeller seal be replaced?"),
            manual::SECTIONS.len(),
        )
        .unwrap();
    assert!(
        hits.iter()
            .all(|hit| hit.payload.tag != Some("maintenance"))
    );

    let lines = answer(
        "How often should the impeller seal be replaced?",
        manual::LIMITS,
    );
    assert!(lines.iter().any(|line| {
        line.contains("wait 5 minutes. Replace the impeller seal every 2000 operating hours.")
    }));
}

#[test]
fn banner_prompt_without_an_answer_abstains() {
    assert_eq!(
        answer("What does the controller cost?", manual::LIMITS),
        ["No evidence was returned."]
    );
}

#[test]
fn firmware_update_via_an_unsupported_method_abstains() {
    assert_eq!(
        answer("Can I update the firmware over Bluetooth?", manual::LIMITS),
        ["No evidence was returned."]
    );
}

#[test]
fn truncated_abstention_prints_omissions_and_no_evidence() {
    let lines = answer(
        "How do I start a firmware update?",
        EvidenceLimits::new(1, 40),
    );
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("Omitted evidence:") && lines[0].contains("bytes: 1"));
    assert_eq!(lines[1], "No evidence was returned.");
}

#[test]
fn banner_questions_reach_the_manual_and_actions_do_not() {
    let router = routes::route_classifier(&Embedder::new(USEM)).unwrap();
    assert!(routes::is_device_action(&router, "Turn off the pump"));
    for question in [
        "At what motor temperature does the pump stop?",
        "What does error E42 mean?",
        "How often should the impeller seal be replaced?",
        "How do I start a firmware update?",
        "What does the controller cost?",
    ] {
        assert!(!routes::is_device_action(&router, question), "{question}");
    }
}

#[test]
fn firmware_update_question_reaches_the_manual_but_command_does_not() {
    let router = routes::route_classifier(&Embedder::new(USEM)).unwrap();
    let question = "Can I update the firmware while the pump is running?";
    assert!(!routes::is_device_action(&router, question));
    assert!(!routes::is_device_action(
        &router,
        question.trim_end_matches('?')
    ));
    assert!(routes::is_device_action(&router, "Update the firmware"));
    assert!(
        answer(question, manual::LIMITS)
            .iter()
            .any(|line| { line.contains("Do not update the firmware while the pump is running.") })
    );
}
