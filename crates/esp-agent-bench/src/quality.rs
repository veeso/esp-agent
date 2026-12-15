//! Scores the frozen baseline cases on the host.
//!
//! [`run_search`] and [`run_turns`] run the labeled cases of [`crate::baseline`], and
//! [`markdown`] renders their verdicts.

use std::fmt::Write as _;

use esp_agent::model::{Embedder, Model, Scratch};
use esp_agent::search::{
    Agent, FusionConfig, Knowledge, LexicalConfig, LexicalScratch, SearchQuery, SearchStrategy,
};
use esp_agent::turns::Conversation;

use crate::baseline::{
    CaseKind, SEARCH_CASES, SearchCase, SearchExpect, TURN_CASES, search_passes, turn_passes,
};
use crate::console::SubmittedLine;
use crate::corpus::TOP_K;
use crate::home::Home;
use crate::search_workload::{ENGLISH_SEARCH, SearchWorkload};

/// The verdict of one baseline case.
#[derive(Debug, Clone, PartialEq)]
pub struct CaseResult {
    /// Unique name of the case.
    pub label: &'static str,
    /// What the case covers.
    pub kind: CaseKind,
    /// Whether the outcome met the expectation.
    pub passed: bool,
    /// The ranked hits of a search case, or the last reply of a turn case.
    pub detail: String,
}

/// Runs every search case against the corpus embedded with `model`, in fixture order.
#[must_use]
pub fn run_search(model: Model) -> Vec<CaseResult> {
    run_search_workload(model, &ENGLISH_SEARCH)
}

/// The strategies the report compares, with the names it prints.
pub const STRATEGIES: [(&str, SearchStrategy); 4] = [
    ("semantic", SearchStrategy::Semantic),
    ("lexical", SearchStrategy::Lexical),
    (
        "hybrid-weighted-0.7",
        SearchStrategy::Hybrid(FusionConfig::Weighted {
            semantic_weight: 0.7,
        }),
    ),
    (
        "hybrid-rrf-60",
        SearchStrategy::Hybrid(FusionConfig::ReciprocalRank { k: 60 }),
    ),
];

/// Runs the supplied passages and queries using the baseline search expectations.
#[must_use]
pub fn run_search_workload(model: Model, workload: &SearchWorkload<'_>) -> Vec<CaseResult> {
    run_cases(
        model,
        &workload.corpus,
        &SEARCH_CASES,
        &workload.queries,
        SearchStrategy::Semantic,
    )
}

/// Runs `cases` against `corpus` embedded with `model`, ranked by `strategy`, in case order.
///
/// A lexical or hybrid strategy builds the store with a lexical index. A hit of a
/// [`SearchExpect::NoMatch`] case counts by its cosine similarity, so the minimum score keeps
/// its meaning, and a lexical search passes such a case when it returns no hit.
#[must_use]
pub fn run_search_strategy(
    model: Model,
    corpus: &[&str],
    cases: &[SearchCase],
    strategy: SearchStrategy,
) -> Vec<CaseResult> {
    let queries: Vec<&str> = cases.iter().map(|case| case.query).collect();
    run_cases(model, corpus, cases, &queries, strategy)
}

fn run_cases(
    model: Model,
    corpus: &[&str],
    cases: &[SearchCase],
    queries: &[&str],
    strategy: SearchStrategy,
) -> Vec<CaseResult> {
    let mut knowledge = Knowledge::with_capacity(Embedder::new(model), corpus.len());
    if strategy != SearchStrategy::Semantic {
        knowledge = knowledge.with_lexical_index(LexicalConfig::default());
    }
    knowledge.extend(corpus.iter().map(|&text| (text, ())));
    let agent = Agent::new(model, &knowledge).expect("the corpus is embedded with the model");
    let mut scratch = Scratch::new();
    let mut lexical = LexicalScratch::new();
    let mut hits = Vec::with_capacity(TOP_K);
    cases
        .iter()
        .zip(queries)
        .map(|(case, query)| {
            agent
                .search(
                    SearchQuery::new(query, TOP_K)
                        .with_strategy(strategy)
                        .scratch(&mut scratch)
                        .lexical_scratch(&mut lexical)
                        .context_hits(&mut hits),
                )
                .expect("the store has a lexical index when the strategy needs one");
            let shown: Vec<(usize, f32)> = hits.iter().map(|hit| (hit.index, hit.score)).collect();
            let cosine: Vec<(usize, f32)> = hits
                .iter()
                .map(|hit| {
                    let score = if strategy == SearchStrategy::Semantic {
                        hit.score
                    } else {
                        hit.semantic.map_or(0.0, |component| component.score)
                    };
                    (hit.index, score)
                })
                .collect();
            let passed = match (strategy, case.expect) {
                (SearchStrategy::Lexical, SearchExpect::NoMatch) => hits.is_empty(),
                _ => search_passes(case.expect, &cosine),
            };
            CaseResult {
                label: case.label,
                kind: case.kind,
                passed,
                detail: format_hits(&shown),
            }
        })
        .collect()
}

/// Runs every turn case in a fresh conversation with a fresh home, in fixture order.
#[must_use]
pub fn run_turns(model: Model) -> Vec<CaseResult> {
    TURN_CASES
        .iter()
        .map(|case| {
            let mut conversation = Conversation::builder(Embedder::new(model))
                .context(2)
                .build();
            let mut home = Home::new();
            let mut last = None;
            for line in case.lines {
                last = home.respond(&mut conversation, &SubmittedLine::Complete((*line).into()));
            }
            CaseResult {
                label: case.label,
                kind: case.kind,
                passed: turn_passes(case, last.as_deref()),
                detail: last.unwrap_or_else(|| String::from("(no reply)")),
            }
        })
        .collect()
}

/// Renders the tally of every kind and one row for each case as Markdown tables.
#[must_use]
pub fn markdown(results: &[CaseResult]) -> String {
    let mut out = String::from("### Quality\n\n| Kind | Passed | Total |\n| --- | ---: | ---: |\n");
    let tally = |kind: Option<CaseKind>| {
        let of_kind = results
            .iter()
            .filter(|result| kind.is_none_or(|kind| result.kind == kind));
        (
            of_kind.clone().filter(|result| result.passed).count(),
            of_kind.count(),
        )
    };
    for kind in CaseKind::ALL.map(Some).into_iter().chain([None]) {
        let (passed, total) = tally(kind);
        let name = kind.map_or("all", CaseKind::name);
        let _ = writeln!(out, "| {name} | {passed} | {total} |");
    }
    out.push_str("\n| Case | Kind | Result | Detail |\n| --- | --- | --- | --- |\n");
    for result in results {
        let _ = writeln!(
            out,
            "| {label} | {kind} | {verdict} | {detail} |",
            label = result.label,
            kind = result.kind.name(),
            verdict = if result.passed { "pass" } else { "fail" },
            detail = result.detail,
        );
    }
    out
}

/// Formats ranked hits as `5 (0.763), 6 (0.123)`, or `-` when there are none.
fn format_hits(ranked: &[(usize, f32)]) -> String {
    if ranked.is_empty() {
        return String::from("-");
    }
    let mut out = String::new();
    for (position, (index, score)) in ranked.iter().enumerate() {
        if position > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "{index} ({score:.3})");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baseline::*;
    use crate::corpus::CORPUS;
    use crate::exact_terms::{EXACT_CASES, EXACT_CORPUS};

    #[test]
    fn search_translation_selects_text_and_preserves_case_order() {
        assert_eq!(ENGLISH_SEARCH.corpus, CORPUS);
        assert_eq!(ENGLISH_SEARCH.queries, SEARCH_CASES.map(|case| case.query));

        let translations = std::array::from_fn(|position| format!("translation {position}"));
        let borrowed = translations.each_ref().map(String::as_str);
        let localized = SearchWorkload::translated(&borrowed);
        assert_eq!(localized.corpus, borrowed[..CORPUS.len()]);
        assert_eq!(
            localized.queries,
            borrowed[CORPUS.len()..CORPUS.len() + SEARCH_CASES.len()]
        );

        let results = run_search_workload(crate::MODELS[0].model, &localized);
        assert!(
            results
                .iter()
                .map(|result| result.label)
                .eq(SEARCH_CASES.map(|case| case.label))
        );
        assert_ne!(results, run_search(crate::MODELS[0].model));
    }

    #[test]
    fn top_passes_only_when_the_expected_index_ranks_first() {
        // A low score still passes: ranking cases judge order, not confidence.
        assert!(search_passes(SearchExpect::Top(5), &[(5, 0.10), (6, 0.09)]));
        assert!(!search_passes(
            SearchExpect::Top(5),
            &[(6, 0.80), (5, 0.79)]
        ));
        assert!(!search_passes(SearchExpect::Top(5), &[]));
    }

    #[test]
    fn no_match_passes_only_below_the_minimum_score() {
        assert!(search_passes(SearchExpect::NoMatch, &[]));
        assert!(search_passes(SearchExpect::NoMatch, &[(0, 0.0), (1, 0.0)]));
        assert!(search_passes(SearchExpect::NoMatch, &[(0, 0.199)]));
        assert!(!search_passes(
            SearchExpect::NoMatch,
            &[(0, MIN_SEARCH_SCORE)]
        ));
    }

    #[test]
    fn no_match_uses_cosine_for_hybrid_and_requires_no_lexical_hits() {
        // A perfect cosine match with both BM25 and reciprocal rank below 0.20.
        let corpus = ["pump"; 3];
        let cases = ["pump", ""].map(|query| SearchCase {
            label: query,
            kind: CaseKind::Unsupported,
            query,
            expect: SearchExpect::NoMatch,
        });
        for (name, strategy) in STRATEGIES {
            let results = run_search_strategy(crate::MODELS[0].model, &corpus, &cases, strategy);
            assert!(!results[0].passed, "{name}");
            assert!(results[1].passed, "{name}");
        }
    }

    #[test]
    fn tie_passes_when_both_texts_lead_in_either_order() {
        assert!(search_passes(
            SearchExpect::Tie(0, 1),
            &[(1, 0.5), (0, 0.4), (2, 0.3)]
        ));
        assert!(search_passes(
            SearchExpect::Tie(0, 1),
            &[(0, 0.5), (1, 0.4)]
        ));
        assert!(!search_passes(
            SearchExpect::Tie(0, 1),
            &[(0, 0.5), (2, 0.4), (1, 0.3)]
        ));
        assert!(!search_passes(SearchExpect::Tie(0, 1), &[(0, 0.5)]));
    }

    #[test]
    fn turn_passes_compares_the_last_reply() {
        let case = TURN_CASES[0];
        assert!(turn_passes(&case, Some(case.reply)));
        assert!(!turn_passes(&case, Some("The floor lamp is on.")));
        assert!(!turn_passes(&case, None));
    }

    #[test]
    fn fixtures_cover_every_case_kind_with_unique_labels() {
        let kinds: Vec<_> = SEARCH_CASES
            .iter()
            .map(|case| case.kind)
            .chain(TURN_CASES.iter().map(|case| case.kind))
            .collect();
        for kind in CaseKind::ALL {
            assert!(kinds.contains(&kind), "{name}", name = kind.name());
        }
        let mut labels: Vec<_> = SEARCH_CASES
            .iter()
            .map(|case| case.label)
            .chain(TURN_CASES.iter().map(|case| case.label))
            .chain(EXACT_CASES.iter().map(|case| case.label))
            .collect();
        let total = labels.len();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), total);
    }

    #[test]
    fn strategies_keep_the_semantic_report_and_cover_exact_terms() {
        let model = crate::MODELS[0].model;
        let semantic = run_search_strategy(model, &CORPUS, &SEARCH_CASES, SearchStrategy::Semantic);
        assert_eq!(semantic, run_search(model));
        for (name, strategy) in STRATEGIES {
            let results = run_search_strategy(model, &EXACT_CORPUS, &EXACT_CASES, strategy);
            assert!(
                results
                    .iter()
                    .map(|r| r.label)
                    .eq(EXACT_CASES.map(|c| c.label)),
                "{name}"
            );
        }
        let hybrid = run_search_strategy(model, &EXACT_CORPUS, &EXACT_CASES, STRATEGIES[2].1);
        assert!(
            hybrid
                .iter()
                .find(|r| r.label == "error-e42")
                .unwrap()
                .passed
        );
    }

    fn cells(markdown: &str, first: &str) -> Vec<String> {
        markdown
            .lines()
            .map(|line| {
                line.split('|')
                    .map(str::trim)
                    .filter(|cell| !cell.is_empty())
                    .map(String::from)
                    .collect::<Vec<_>>()
            })
            .find(|row| row.first().is_some_and(|cell| cell == first))
            .unwrap_or_else(|| panic!("no row {first}"))
    }

    #[test]
    fn quality_markdown_tallies_each_kind_and_lists_failures() {
        let result = |label, kind, passed| CaseResult {
            label,
            kind,
            passed,
            detail: String::from("d"),
        };
        let results = [
            result("r1", CaseKind::Ranking, true),
            result("r2", CaseKind::Ranking, false),
            result("r3", CaseKind::Ranking, true),
            result("c1", CaseKind::Command, true),
            result("a1", CaseKind::Ambiguous, false),
            result("u1", CaseKind::Unsupported, true),
            result("u2", CaseKind::Unsupported, false),
        ];
        let table = markdown(&results);
        assert_eq!(cells(&table, "ranking"), ["ranking", "2", "3"]);
        assert_eq!(cells(&table, "command"), ["command", "1", "1"]);
        assert_eq!(cells(&table, "ambiguous"), ["ambiguous", "0", "1"]);
        assert_eq!(cells(&table, "unsupported"), ["unsupported", "1", "2"]);
        assert_eq!(cells(&table, "all"), ["all", "4", "7"]);
        assert_eq!(cells(&table, "r2"), ["r2", "ranking", "fail", "d"]);
        assert_eq!(cells(&table, "u1"), ["u1", "unsupported", "pass", "d"]);
    }

    #[test]
    fn every_fixture_yields_one_result_in_order() {
        for bench in &crate::MODELS {
            let name = bench.spec.name;
            let search: Vec<_> = run_search(bench.model)
                .iter()
                .map(|result| result.label)
                .collect();
            let turns: Vec<_> = run_turns(bench.model)
                .iter()
                .map(|result| result.label)
                .collect();
            assert!(
                search
                    .iter()
                    .copied()
                    .eq(SEARCH_CASES.iter().map(|case| case.label)),
                "{name}"
            );
            assert!(
                turns
                    .iter()
                    .copied()
                    .eq(TURN_CASES.iter().map(|case| case.label)),
                "{name}"
            );
        }
    }

    #[test]
    fn each_model_embeds_from_its_own_folder() {
        // Shapes derived from the published parameter counts, not from the files.
        let shapes: Vec<_> = crate::MODELS
            .iter()
            .map(|m| (m.spec.name, m.model.dim(), m.model.vocab_size()))
            .collect();
        assert_eq!(
            shapes,
            [
                ("usem-500k-en", 64, 8_000),
                ("usem-1m-en", 64, 16_000),
                ("potion-base-2M", 64, 29_528),
                ("pubmedbert-base-embeddings-2M", 64, 30_522),
                ("potion-base-4M", 128, 29_528),
            ]
        );
    }

    #[test]
    fn registry_starts_with_the_pinned_reference_and_matches_the_bench_models() {
        assert_eq!(crate::MODELS[0].spec, USEM_500K_EN);
        assert_eq!(
            USEM_500K_EN.revision,
            "5f7084f9c9dbd1a129d7f086108503982c73e395"
        );
        assert_eq!(MODELS, crate::MODELS.each_ref().map(|bench| bench.spec));
        for spec in MODELS {
            assert_eq!(spec.revision.len(), 40, "{name}", name = spec.name);
            assert_eq!(spec.model_sha256.len(), 64, "{name}", name = spec.name);
            assert_eq!(spec.tokenizer_sha256.len(), 64, "{name}", name = spec.name);
        }
    }
}
