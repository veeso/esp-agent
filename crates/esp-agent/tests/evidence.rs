//! Extracts attributed evidence from a short manual. The Extracting Evidence guide includes it.

use esp_agent::Agent;
use esp_agent::evidence::{EvidenceError, EvidenceExtractor, EvidenceLimits};
use esp_agent::model::{Model, model};
use esp_agent::ranking::{LexicalConfig, Query, Ranking};

static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");

const MANUAL: [&str; 7] = [
    "The pump controller supports flow rates up to 120 liters per minute.",
    "The motor automatically shuts down when its temperature exceeds 85°C.",
    "Mount the controller on a vertical wall and keep 20 cm of free space around it.",
    "Before performing maintenance, disconnect the power supply. Inspect the motor bearings every 500 operating hours.",
    "Do not update the firmware while the pump is running.",
    "The warranty covers manufacturing defects for 24 months.",
    "Error E42 means that the motor is too hot.",
];

#[test]
fn shutdown_question_returns_the_sentence() -> Result<(), EvidenceError> {
    // ANCHOR: extract
    let agent = Agent::new(USEM);
    let mut corpus = agent.corpus();
    corpus.insert(
        "The motor automatically shuts down when its temperature exceeds 85°C.",
        (),
    );
    let question = "When does the motor shut down?";
    let candidates = corpus
        .search(Query::new(question), 1)
        .expect("a semantic search cannot fail");
    let evidence =
        agent
            .evidence_extractor()
            .extract(question, &candidates, EvidenceLimits::new(2, 256))?;
    // ANCHOR_END: extract
    assert_eq!(
        evidence.spans[0].text,
        "The motor automatically shuts down when its temperature exceeds 85°C."
    );
    Ok(())
}

#[test]
fn maintenance_keeps_its_prerequisite() -> Result<(), EvidenceError> {
    let agent = Agent::new(USEM);
    let mut corpus = agent.corpus();
    corpus.extend(MANUAL.map(|text| (text, ())));
    let question = "How often should I inspect the motor bearings?";
    let candidates = corpus.search(Query::new(question), 3).unwrap();
    let evidence =
        agent
            .evidence_extractor()
            .extract(question, &candidates, EvidenceLimits::new(2, 256))?;
    assert_eq!(
        evidence.spans[0].text,
        "Before performing maintenance, disconnect the power supply. Inspect the motor bearings every 500 operating hours."
    );
    Ok(())
}

#[test]
fn numbered_instruction_keeps_its_prohibition() -> Result<(), EvidenceError> {
    let agent = Agent::new(USEM);
    let instruction = "Press the reset button.";
    for procedure in [
        "Press the reset button.\nDo not press it while the motor is running.",
        "1. Press the reset button.\n2. Do not press it while the motor is running.",
    ] {
        let mut corpus = agent.corpus();
        corpus.insert(procedure, ());
        let hits = corpus.search(Query::new(instruction), 1).unwrap();
        let evidence = agent.evidence_extractor().extract(
            instruction,
            &hits,
            EvidenceLimits::new(1, procedure.len()),
        )?;
        assert_eq!(evidence.spans.len(), 1, "{procedure:?}: {evidence:?}");
        let span = &evidence.spans[0];
        assert_eq!(span.range, 0..procedure.len());
        assert_eq!(span.text, procedure);
    }
    Ok(())
}

#[test]
fn boundary_whitespace_cannot_hide_a_duplicate_steps_prerequisite() -> Result<(), EvidenceError> {
    let procedure = "Before opening the housing, disconnect mains power. Replace the impeller seal every 2000 operating hours.";
    let step = "Replace the impeller seal every 2000 operating hours.";
    let agent = Agent::new(USEM);
    let extractor = agent.evidence_extractor();
    for suffix in [&procedure[51..], &procedure[52..]] {
        let mut corpus = agent.corpus();
        corpus.extend([(procedure, 10), (suffix, 20)]);
        let mut hits = corpus.search(Query::new(step), 2).unwrap();
        for _ in 0..2 {
            let tight = extractor.extract(step, &hits, EvidenceLimits::new(3, 56))?;
            assert!(tight.is_abstention(), "{suffix:?}: {tight:?}");
            assert_eq!(tight.omitted.bytes, 1);

            let roomy = extractor.extract(step, &hits, EvidenceLimits::new(3, procedure.len()))?;
            assert_eq!(roomy.spans.len(), 1);
            let span = &roomy.spans[0];
            assert_eq!(span.text, procedure);
            assert_eq!(span.range, 0..procedure.len());
            assert_eq!(span.index, 0);
            assert_eq!(*span.payload, 10);
            assert_eq!(&hits[span.hit].text[span.range.clone()], procedure);
            hits.reverse();
        }
    }
    Ok(())
}

#[test]
fn an_overlapping_step_cannot_bypass_unreliable_context() -> Result<(), EvidenceError> {
    let incomplete =
        "Then disconnect mains power before opening the housing. Replace the impeller seal.";
    let step = "Replace the impeller seal.";
    let complete = "Stop the pump. Then disconnect mains power before opening the housing. Replace the impeller seal.";
    let agent = Agent::new(USEM);
    let extractor = agent.evidence_extractor();
    for include_complete in [false, true] {
        let mut corpus = agent.corpus();
        corpus.extend([(incomplete, 10), (step, 20)]);
        if include_complete {
            corpus.insert(complete, 30);
        }
        let mut hits = corpus.search(Query::new(step), 3).unwrap();
        for _ in 0..2 {
            let evidence = extractor.extract(step, &hits, EvidenceLimits::new(2, 256))?;
            assert_eq!(evidence.omitted.unreliable, 1);
            if include_complete {
                assert_eq!(evidence.spans.len(), 1, "{evidence:?}");
                let span = &evidence.spans[0];
                assert_eq!(span.text, complete);
                assert_eq!(span.range, 0..complete.len());
                assert_eq!(span.index, 2);
                assert_eq!(*span.payload, 30);
                assert_eq!(&hits[span.hit].text[span.range.clone()], complete);
            } else {
                assert!(evidence.is_abstention(), "{evidence:?}");
            }
            hits.reverse();
        }
    }
    Ok(())
}

#[test]
fn unrelated_question_abstains() -> Result<(), EvidenceError> {
    let agent = Agent::new(USEM);
    let mut corpus = agent.corpus();
    corpus.extend(MANUAL.map(|text| (text, ())));
    let question = "How do I connect the machine to Wi-Fi?";
    let candidates = corpus.search(Query::new(question), 3).unwrap();
    let evidence =
        agent
            .evidence_extractor()
            .extract(question, &candidates, EvidenceLimits::new(2, 256))?;
    // ANCHOR: abstain
    if evidence.is_truncated() {
        // Report omissions, even if no evidence was returned.
    }
    if evidence.is_abstention() {
        // No evidence was returned.
    }
    // ANCHOR_END: abstain
    assert!(evidence.is_abstention());
    Ok(())
}

#[test]
fn hybrid_candidates_and_direct_construction_agree() -> Result<(), EvidenceError> {
    let agent = Agent::new(USEM);
    let mut corpus = agent.corpus().with_lexical_index(LexicalConfig::default());
    corpus.extend(MANUAL.map(|text| (text, ())));
    let question = "What does error E42 mean?";
    let candidates = corpus
        .search(Query::new(question).with_ranking(Ranking::hybrid(0.7)), 3)
        .unwrap();
    let limits = EvidenceLimits::new(2, 256);
    let from_factory = agent
        .evidence_extractor()
        .extract(question, &candidates, limits)?;
    let direct = EvidenceExtractor::new(agent.embedder()).extract(question, &candidates, limits)?;
    assert_eq!(from_factory, direct);
    assert_eq!(
        from_factory.spans[0].text,
        "Error E42 means that the motor is too hot."
    );
    Ok(())
}
