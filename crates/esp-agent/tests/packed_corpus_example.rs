//! Answers the prompts that the banner of the `packed-corpus` example lists.

extern crate alloc;

#[path = "../../../examples/packed-corpus/src/answer.rs"]
mod answer;
#[path = "../../../examples/packed-corpus/src/compare.rs"]
mod compare;
#[path = "../../../examples/packed-corpus/src/manuals.rs"]
mod manuals;

use esp_agent::evidence::EvidenceExtractor;
use esp_agent::search::{PackedCorpus, PackedPassage, TextHit};
use esp_agent::{Embedder, Model, Query, Ranking, model};

static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");

fn key<'a>(hit: &TextHit<'a, PackedPassage>) -> (usize, &'a str, PackedPassage) {
    (hit.index, hit.text, *hit.payload)
}

fn packed() -> PackedCorpus<'static> {
    manuals::pack_manuals!(
        Embedder::new(USEM),
        "../../examples/common/model",
        [
            "../../examples/packed-corpus/manuals/px-200.md",
            "../../examples/packed-corpus/manuals/vx-50.md"
        ],
    )
    .expect("the manuals were packed with this model")
}

#[test]
fn banner_prompts_return_evidence_from_the_right_manual() {
    let corpus = packed();
    assert!(corpus.len() >= 120, "{len} passages", len = corpus.len());
    let extractor = EvidenceExtractor::new(&Embedder::new(USEM));
    let expected = [
        Some(("px-200.md", "motor temperature is above 85 °C")),
        Some(("px-200.md", "every 2000 operating hours")),
        Some(("vx-50.md", "12 s at 24 V")),
        Some(("vx-50.md", "close the valve fully and then hold the CAL")),
        None,
    ];
    for (question, expected) in manuals::TRY.into_iter().zip(expected) {
        let hits = corpus
            .search(
                Query::new(question).with_ranking(manuals::RANKING),
                manuals::TOP_K,
            )
            .unwrap();
        let evidence = extractor.extract(question, &hits, manuals::LIMITS).unwrap();
        let mut lines = Vec::new();
        answer::render(&corpus, &evidence, |line| lines.push(line.to_string()));
        match expected {
            None => assert_eq!(lines, ["No evidence in the manuals."], "{question}"),
            Some((manual, excerpt)) => {
                let name = format!("../../examples/packed-corpus/manuals/{manual}");
                assert_eq!(lines.len(), 1, "{question}: {lines:?}");
                let (range, text) = lines[0]
                    .strip_prefix(&format!("{name} bytes "))
                    .and_then(|line| line.split_once(": "))
                    .unwrap_or_else(|| panic!("{question}: {lines:?}"));
                let (start, end) = range.split_once("..").unwrap();
                let (start, end) = (
                    start.parse::<usize>().unwrap(),
                    end.parse::<usize>().unwrap(),
                );
                let document = corpus
                    .documents()
                    .iter()
                    .find(|doc| doc.name == name)
                    .unwrap();
                assert!(text.contains(excerpt), "{question}: {text}");
                assert_eq!(document.text.get(start..end), Some(text), "{question}");
            }
        }
    }
}

#[test]
fn packed_and_in_memory_manuals_agree() {
    let corpus = packed();
    let memory = compare::in_memory(&Embedder::new(USEM));
    assert_eq!(memory.len(), corpus.len());
    for question in manuals::TRY {
        for ranking in [Ranking::semantic(), manuals::RANKING] {
            let got = corpus
                .search(Query::new(question).with_ranking(ranking), manuals::TOP_K)
                .unwrap();
            let want = memory
                .search(Query::new(question).with_ranking(ranking), manuals::TOP_K)
                .unwrap();
            assert_eq!(
                got.iter().map(key).collect::<Vec<_>>(),
                want.iter().map(key).collect::<Vec<_>>(),
                "{question}"
            );
            for (g, w) in got.iter().zip(&want) {
                assert!((g.score - w.score).abs() <= PackedCorpus::SCORE_TOLERANCE);
            }
        }
    }
}
