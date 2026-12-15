//! Pins the lexical and hybrid search results of every corpus, strategy, limit, and predicate
//! combination to the exact `f32` bit patterns, so that moving the ranking engine cannot change
//! an arithmetic result.
//!
//! Regenerate the table with
//! `cargo test --package esp-agent-retrieval --test pinned -- --ignored --nocapture print_pinned`
//! only when a result is meant to change.

use esp_agent_model::{Embedder, Model, model};
use esp_agent_ranking::{Query, Ranking};
use esp_agent_retrieval::{Component, Corpus, FusionConfig, LexicalConfig, SearchStrategy};

#[path = "../../../examples/common/src/corpus.rs"]
#[expect(
    dead_code,
    reason = "the example prints TOP_K; the pinned test only needs the sentences"
)]
mod corpus;

#[path = "../../esp-agent-bench/src/exact_terms_data.rs"]
mod exact_terms;

static USEM: Model = model!("../../examples/common/model", encoding = "int8-row");
static TINY_2D: Model = model!("../esp-agent-model/tests/fixtures/tiny-2d");

/// Passages of the `tiny-2d` store, E43 first so that a semantic tie favors the wrong code.
const CODES: [&str; 4] = ["hello E43", "hello E42", "hello E41", "fox"];

const STRATEGIES: [SearchStrategy; 4] = [
    SearchStrategy::Semantic,
    SearchStrategy::Lexical,
    SearchStrategy::Hybrid(FusionConfig::Weighted {
        semantic_weight: 0.7,
    }),
    SearchStrategy::Hybrid(FusionConfig::ReciprocalRank { k: 60 }),
];

/// Payload the filter rejects and payload the hint prefers.
const REJECTED: usize = 1;
const PREFERRED: usize = 2;

/// A component as `(rank, score bits)`.
type Part = Option<(usize, u32)>;
/// A hit as `(index, score bits, semantic, lexical)`.
type Row = (usize, u32, Part, Part);
/// A case as its label and the hits it returned.
type Case = (&'static str, &'static [Row]);

fn part(component: Option<Component>) -> Part {
    component.map(|c| (c.rank, c.score.to_bits()))
}

fn store(model: Model, texts: &[&str]) -> Corpus<usize> {
    let mut corpus = Corpus::new(Embedder::new(model)).with_lexical_index(LexicalConfig::default());
    for (position, text) in texts.iter().enumerate() {
        corpus.insert(text, position);
    }
    corpus
}

/// Runs every combination and returns `(label, rows)` for each, in a fixed order.
fn run() -> Vec<(String, Vec<Row>)> {
    let corpus: Vec<&str> = corpus::CORPUS.to_vec();
    let stores: [(&str, Model, &[&str], &[&str]); 3] = [
        (
            "device",
            USEM,
            &corpus,
            &[
                "pump bearing temperature",
                "GPIO 21 display",
                "what happens after a crash",
            ],
        ),
        (
            "exact",
            USEM,
            &exact_terms::EXACT_CORPUS,
            &exact_terms::EXACT_QUERIES,
        ),
        ("codes", TINY_2D, &CODES, &["hello E42", "E42", "world"]),
    ];
    let mut cases = Vec::new();
    for (name, model, texts, queries) in stores {
        let corpus = store(model, texts);
        for (q, query) in queries.iter().enumerate() {
            for (s, strategy) in STRATEGIES.iter().enumerate() {
                for top_k in [1, 3, texts.len()] {
                    for mode in ["plain", "filter", "filter-hint"] {
                        let base = Query::new(query).with_ranking(Ranking::from(*strategy));
                        let hits = match mode {
                            "plain" => corpus.search(base, top_k),
                            "filter" => {
                                corpus.search(base.filter(|p: &usize| *p != REJECTED), top_k)
                            }
                            _ => corpus.search(
                                base.filter(|p: &usize| *p != REJECTED)
                                    .hint(|p: &usize| *p == PREFERRED),
                                top_k,
                            ),
                        }
                        .unwrap();
                        let rows = hits
                            .iter()
                            .map(|hit| {
                                (
                                    hit.index,
                                    hit.score.to_bits(),
                                    part(hit.semantic),
                                    part(hit.lexical),
                                )
                            })
                            .collect();
                        cases.push((format!("{name}/q{q}/s{s}/k{top_k}/{mode}"), rows));
                    }
                }
            }
        }
    }
    cases
}

#[test]
#[ignore = "prints the table that PINNED holds"]
fn print_pinned() {
    println!("const PINNED: &[Case] = &[");
    for (label, rows) in run() {
        println!("    (\"{label}\", &[");
        for (index, score, semantic, lexical) in rows {
            println!("        ({index}, {score:#010x}, {semantic:?}, {lexical:?}),");
        }
        println!("    ]),");
    }
    println!("];");
}

#[test]
fn corpus_results_match_the_pinned_66_results() {
    let cases = run();
    assert_eq!(cases.len(), PINNED.len());
    for ((label, rows), (pinned_label, pinned_rows)) in cases.iter().zip(PINNED) {
        assert_eq!(label, pinned_label);
        assert_eq!(rows.as_slice(), *pinned_rows, "{label}");
    }
}

const PINNED: &[Case] = &[
    ("device/q0/s0/k1/plain", &[(0, 0x3f332c06, None, None)]),
    ("device/q0/s0/k1/filter", &[(0, 0x3f332c06, None, None)]),
    (
        "device/q0/s0/k1/filter-hint",
        &[(2, 0x3e991b0d, None, None)],
    ),
    (
        "device/q0/s0/k3/plain",
        &[
            (0, 0x3f332c06, None, None),
            (1, 0x3f3160da, None, None),
            (3, 0x3e9d1281, None, None),
        ],
    ),
    (
        "device/q0/s0/k3/filter",
        &[
            (0, 0x3f332c06, None, None),
            (3, 0x3e9d1281, None, None),
            (7, 0x3e994251, None, None),
        ],
    ),
    (
        "device/q0/s0/k3/filter-hint",
        &[
            (2, 0x3e991b0d, None, None),
            (0, 0x3f332c06, None, None),
            (3, 0x3e9d1281, None, None),
        ],
    ),
    (
        "device/q0/s0/k8/plain",
        &[
            (0, 0x3f332c06, None, None),
            (1, 0x3f3160da, None, None),
            (3, 0x3e9d1281, None, None),
            (7, 0x3e994251, None, None),
            (2, 0x3e991b0d, None, None),
            (5, 0x3e818932, None, None),
            (6, 0x3e4aaff8, None, None),
            (4, 0x3bf035f5, None, None),
        ],
    ),
    (
        "device/q0/s0/k8/filter",
        &[
            (0, 0x3f332c06, None, None),
            (3, 0x3e9d1281, None, None),
            (7, 0x3e994251, None, None),
            (2, 0x3e991b0d, None, None),
            (5, 0x3e818932, None, None),
            (6, 0x3e4aaff8, None, None),
            (4, 0x3bf035f5, None, None),
        ],
    ),
    (
        "device/q0/s0/k8/filter-hint",
        &[
            (2, 0x3e991b0d, None, None),
            (0, 0x3f332c06, None, None),
            (3, 0x3e9d1281, None, None),
            (7, 0x3e994251, None, None),
            (5, 0x3e818932, None, None),
            (6, 0x3e4aaff8, None, None),
            (4, 0x3bf035f5, None, None),
        ],
    ),
    (
        "device/q0/s1/k1/plain",
        &[(0, 0x408da23b, None, Some((1, 1083023931)))],
    ),
    (
        "device/q0/s1/k1/filter",
        &[(0, 0x408da23b, None, Some((1, 1083023931)))],
    ),
    (
        "device/q0/s1/k1/filter-hint",
        &[(0, 0x408da23b, None, Some((1, 1083023931)))],
    ),
    (
        "device/q0/s1/k3/plain",
        &[
            (0, 0x408da23b, None, Some((1, 1083023931))),
            (1, 0x4026afe8, None, Some((2, 1076277224))),
        ],
    ),
    (
        "device/q0/s1/k3/filter",
        &[(0, 0x408da23b, None, Some((1, 1083023931)))],
    ),
    (
        "device/q0/s1/k3/filter-hint",
        &[(0, 0x408da23b, None, Some((1, 1083023931)))],
    ),
    (
        "device/q0/s1/k8/plain",
        &[
            (0, 0x408da23b, None, Some((1, 1083023931))),
            (1, 0x4026afe8, None, Some((2, 1076277224))),
        ],
    ),
    (
        "device/q0/s1/k8/filter",
        &[(0, 0x408da23b, None, Some((1, 1083023931)))],
    ),
    (
        "device/q0/s1/k8/filter-hint",
        &[(0, 0x408da23b, None, Some((1, 1083023931)))],
    ),
    (
        "device/q0/s2/k1/plain",
        &[(0, 0x3f4a386a, Some((1, 1060318214)), Some((1, 1083023931)))],
    ),
    (
        "device/q0/s2/k1/filter",
        &[(0, 0x3f4a386a, Some((1, 1060318214)), Some((1, 1083023931)))],
    ),
    (
        "device/q0/s2/k1/filter-hint",
        &[(2, 0x3e565912, Some((4, 1050221325)), None)],
    ),
    (
        "device/q0/s2/k3/plain",
        &[
            (0, 0x3f4a386a, Some((1, 1060318214)), Some((1, 1083023931))),
            (1, 0x3f295b7c, Some((2, 1060200666)), Some((2, 1076277224))),
            (3, 0x3e5be6b4, Some((3, 1050481281)), None),
        ],
    ),
    (
        "device/q0/s2/k3/filter",
        &[
            (0, 0x3f4a386a, Some((1, 1060318214)), Some((1, 1083023931))),
            (3, 0x3e5be6b4, Some((2, 1050481281)), None),
            (7, 0x3e56900b, Some((3, 1050231377)), None),
        ],
    ),
    (
        "device/q0/s2/k3/filter-hint",
        &[
            (2, 0x3e565912, Some((4, 1050221325)), None),
            (0, 0x3f4a386a, Some((1, 1060318214)), Some((1, 1083023931))),
            (3, 0x3e5be6b4, Some((2, 1050481281)), None),
        ],
    ),
    (
        "device/q0/s2/k8/plain",
        &[
            (0, 0x3f4a386a, Some((1, 1060318214)), Some((1, 1083023931))),
            (1, 0x3f295b7c, Some((2, 1060200666)), Some((2, 1076277224))),
            (3, 0x3e5be6b4, Some((3, 1050481281)), None),
            (7, 0x3e56900b, Some((4, 1050231377)), None),
            (2, 0x3e565912, Some((5, 1050221325)), None),
            (5, 0x3e3559ac, Some((6, 1048676658)), None),
            (6, 0x3e0de194, Some((7, 1045082104)), None),
            (4, 0x3ba825c5, Some((8, 1005598197)), None),
        ],
    ),
    (
        "device/q0/s2/k8/filter",
        &[
            (0, 0x3f4a386a, Some((1, 1060318214)), Some((1, 1083023931))),
            (3, 0x3e5be6b4, Some((2, 1050481281)), None),
            (7, 0x3e56900b, Some((3, 1050231377)), None),
            (2, 0x3e565912, Some((4, 1050221325)), None),
            (5, 0x3e3559ac, Some((5, 1048676658)), None),
            (6, 0x3e0de194, Some((6, 1045082104)), None),
            (4, 0x3ba825c5, Some((7, 1005598197)), None),
        ],
    ),
    (
        "device/q0/s2/k8/filter-hint",
        &[
            (2, 0x3e565912, Some((4, 1050221325)), None),
            (0, 0x3f4a386a, Some((1, 1060318214)), Some((1, 1083023931))),
            (3, 0x3e5be6b4, Some((2, 1050481281)), None),
            (7, 0x3e56900b, Some((3, 1050231377)), None),
            (5, 0x3e3559ac, Some((5, 1048676658)), None),
            (6, 0x3e0de194, Some((6, 1045082104)), None),
            (4, 0x3ba825c5, Some((7, 1005598197)), None),
        ],
    ),
    (
        "device/q0/s3/k1/plain",
        &[(0, 0x3d064b8a, Some((1, 1060318214)), Some((1, 1083023931)))],
    ),
    (
        "device/q0/s3/k1/filter",
        &[(0, 0x3d064b8a, Some((1, 1060318214)), Some((1, 1083023931)))],
    ),
    (
        "device/q0/s3/k1/filter-hint",
        &[(2, 0x3c800000, Some((4, 1050221325)), None)],
    ),
    (
        "device/q0/s3/k3/plain",
        &[
            (0, 0x3d064b8a, Some((1, 1060318214)), Some((1, 1083023931))),
            (1, 0x3d042108, Some((2, 1060200666)), Some((2, 1076277224))),
            (3, 0x3c820821, Some((3, 1050481281)), None),
        ],
    ),
    (
        "device/q0/s3/k3/filter",
        &[
            (0, 0x3d064b8a, Some((1, 1060318214)), Some((1, 1083023931))),
            (3, 0x3c842108, Some((2, 1050481281)), None),
            (7, 0x3c820821, Some((3, 1050231377)), None),
        ],
    ),
    (
        "device/q0/s3/k3/filter-hint",
        &[
            (2, 0x3c800000, Some((4, 1050221325)), None),
            (0, 0x3d064b8a, Some((1, 1060318214)), Some((1, 1083023931))),
            (3, 0x3c842108, Some((2, 1050481281)), None),
        ],
    ),
    (
        "device/q0/s3/k8/plain",
        &[
            (0, 0x3d064b8a, Some((1, 1060318214)), Some((1, 1083023931))),
            (1, 0x3d042108, Some((2, 1060200666)), Some((2, 1076277224))),
            (3, 0x3c820821, Some((3, 1050481281)), None),
            (7, 0x3c800000, Some((4, 1050231377)), None),
            (2, 0x3c7c0fc1, Some((5, 1050221325)), None),
            (5, 0x3c783e10, Some((6, 1048676658)), None),
            (6, 0x3c74898d, Some((7, 1045082104)), None),
            (4, 0x3c70f0f1, Some((8, 1005598197)), None),
        ],
    ),
    (
        "device/q0/s3/k8/filter",
        &[
            (0, 0x3d064b8a, Some((1, 1060318214)), Some((1, 1083023931))),
            (3, 0x3c842108, Some((2, 1050481281)), None),
            (7, 0x3c820821, Some((3, 1050231377)), None),
            (2, 0x3c800000, Some((4, 1050221325)), None),
            (5, 0x3c7c0fc1, Some((5, 1048676658)), None),
            (6, 0x3c783e10, Some((6, 1045082104)), None),
            (4, 0x3c74898d, Some((7, 1005598197)), None),
        ],
    ),
    (
        "device/q0/s3/k8/filter-hint",
        &[
            (2, 0x3c800000, Some((4, 1050221325)), None),
            (0, 0x3d064b8a, Some((1, 1060318214)), Some((1, 1083023931))),
            (3, 0x3c842108, Some((2, 1050481281)), None),
            (7, 0x3c820821, Some((3, 1050231377)), None),
            (5, 0x3c7c0fc1, Some((5, 1048676658)), None),
            (6, 0x3c783e10, Some((6, 1045082104)), None),
            (4, 0x3c74898d, Some((7, 1005598197)), None),
        ],
    ),
    ("device/q1/s0/k1/plain", &[(3, 0x3f3d7292, None, None)]),
    ("device/q1/s0/k1/filter", &[(3, 0x3f3d7292, None, None)]),
    (
        "device/q1/s0/k1/filter-hint",
        &[(2, 0x3e5867fc, None, None)],
    ),
    (
        "device/q1/s0/k3/plain",
        &[
            (3, 0x3f3d7292, None, None),
            (0, 0x3e9679c5, None, None),
            (2, 0x3e5867fc, None, None),
        ],
    ),
    (
        "device/q1/s0/k3/filter",
        &[
            (3, 0x3f3d7292, None, None),
            (0, 0x3e9679c5, None, None),
            (2, 0x3e5867fc, None, None),
        ],
    ),
    (
        "device/q1/s0/k3/filter-hint",
        &[
            (2, 0x3e5867fc, None, None),
            (3, 0x3f3d7292, None, None),
            (0, 0x3e9679c5, None, None),
        ],
    ),
    (
        "device/q1/s0/k8/plain",
        &[
            (3, 0x3f3d7292, None, None),
            (0, 0x3e9679c5, None, None),
            (2, 0x3e5867fc, None, None),
            (1, 0x3e3cc3ba, None, None),
            (6, 0x3e19aa5e, None, None),
            (4, 0x3e0fc3f5, None, None),
            (7, 0x3da4ebb5, None, None),
            (5, 0x3d9730f4, None, None),
        ],
    ),
    (
        "device/q1/s0/k8/filter",
        &[
            (3, 0x3f3d7292, None, None),
            (0, 0x3e9679c5, None, None),
            (2, 0x3e5867fc, None, None),
            (6, 0x3e19aa5e, None, None),
            (4, 0x3e0fc3f5, None, None),
            (7, 0x3da4ebb5, None, None),
            (5, 0x3d9730f4, None, None),
        ],
    ),
    (
        "device/q1/s0/k8/filter-hint",
        &[
            (2, 0x3e5867fc, None, None),
            (3, 0x3f3d7292, None, None),
            (0, 0x3e9679c5, None, None),
            (6, 0x3e19aa5e, None, None),
            (4, 0x3e0fc3f5, None, None),
            (7, 0x3da4ebb5, None, None),
            (5, 0x3d9730f4, None, None),
        ],
    ),
    (
        "device/q1/s1/k1/plain",
        &[(3, 0x40b4a38c, None, Some((1, 1085580172)))],
    ),
    (
        "device/q1/s1/k1/filter",
        &[(3, 0x40b4a38c, None, Some((1, 1085580172)))],
    ),
    (
        "device/q1/s1/k1/filter-hint",
        &[(3, 0x40b4a38c, None, Some((1, 1085580172)))],
    ),
    (
        "device/q1/s1/k3/plain",
        &[(3, 0x40b4a38c, None, Some((1, 1085580172)))],
    ),
    (
        "device/q1/s1/k3/filter",
        &[(3, 0x40b4a38c, None, Some((1, 1085580172)))],
    ),
    (
        "device/q1/s1/k3/filter-hint",
        &[(3, 0x40b4a38c, None, Some((1, 1085580172)))],
    ),
    (
        "device/q1/s1/k8/plain",
        &[(3, 0x40b4a38c, None, Some((1, 1085580172)))],
    ),
    (
        "device/q1/s1/k8/filter",
        &[(3, 0x40b4a38c, None, Some((1, 1085580172)))],
    ),
    (
        "device/q1/s1/k8/filter-hint",
        &[(3, 0x40b4a38c, None, Some((1, 1085580172)))],
    ),
    (
        "device/q1/s2/k1/plain",
        &[(3, 0x3f5169cd, Some((1, 1060991634)), Some((1, 1085580172)))],
    ),
    (
        "device/q1/s2/k1/filter",
        &[(3, 0x3f5169cd, Some((1, 1060991634)), Some((1, 1085580172)))],
    ),
    (
        "device/q1/s2/k1/filter-hint",
        &[(2, 0x3e177bfd, Some((3, 1045981180)), None)],
    ),
    (
        "device/q1/s2/k3/plain",
        &[
            (3, 0x3f5169cd, Some((1, 1060991634)), Some((1, 1085580172))),
            (0, 0x3e52aa7a, Some((2, 1050048965)), None),
            (2, 0x3e177bfd, Some((3, 1045981180)), None),
        ],
    ),
    (
        "device/q1/s2/k3/filter",
        &[
            (3, 0x3f5169cd, Some((1, 1060991634)), Some((1, 1085580172))),
            (0, 0x3e52aa7a, Some((2, 1050048965)), None),
            (2, 0x3e177bfd, Some((3, 1045981180)), None),
        ],
    ),
    (
        "device/q1/s2/k3/filter-hint",
        &[
            (2, 0x3e177bfd, Some((3, 1045981180)), None),
            (3, 0x3f5169cd, Some((1, 1060991634)), Some((1, 1085580172))),
            (0, 0x3e52aa7a, Some((2, 1050048965)), None),
        ],
    ),
    (
        "device/q1/s2/k8/plain",
        &[
            (3, 0x3f5169cd, Some((1, 1060991634)), Some((1, 1085580172))),
            (0, 0x3e52aa7a, Some((2, 1050048965)), None),
            (2, 0x3e177bfd, Some((3, 1045981180)), None),
            (1, 0x3e04229c, Some((4, 1044169658)), None),
            (6, 0x3dd721b7, Some((5, 1041869406)), None),
            (4, 0x3dc9458a, Some((6, 1041220597)), None),
            (7, 0x3d66e397, Some((7, 1034218421)), None),
            (5, 0x3d53aaef, Some((8, 1033318644)), None),
        ],
    ),
    (
        "device/q1/s2/k8/filter",
        &[
            (3, 0x3f5169cd, Some((1, 1060991634)), Some((1, 1085580172))),
            (0, 0x3e52aa7a, Some((2, 1050048965)), None),
            (2, 0x3e177bfd, Some((3, 1045981180)), None),
            (6, 0x3dd721b7, Some((4, 1041869406)), None),
            (4, 0x3dc9458a, Some((5, 1041220597)), None),
            (7, 0x3d66e397, Some((6, 1034218421)), None),
            (5, 0x3d53aaef, Some((7, 1033318644)), None),
        ],
    ),
    (
        "device/q1/s2/k8/filter-hint",
        &[
            (2, 0x3e177bfd, Some((3, 1045981180)), None),
            (3, 0x3f5169cd, Some((1, 1060991634)), Some((1, 1085580172))),
            (0, 0x3e52aa7a, Some((2, 1050048965)), None),
            (6, 0x3dd721b7, Some((4, 1041869406)), None),
            (4, 0x3dc9458a, Some((5, 1041220597)), None),
            (7, 0x3d66e397, Some((6, 1034218421)), None),
            (5, 0x3d53aaef, Some((7, 1033318644)), None),
        ],
    ),
    (
        "device/q1/s3/k1/plain",
        &[(3, 0x3d064b8a, Some((1, 1060991634)), Some((1, 1085580172)))],
    ),
    (
        "device/q1/s3/k1/filter",
        &[(3, 0x3d064b8a, Some((1, 1060991634)), Some((1, 1085580172)))],
    ),
    (
        "device/q1/s3/k1/filter-hint",
        &[(2, 0x3c820821, Some((3, 1045981180)), None)],
    ),
    (
        "device/q1/s3/k3/plain",
        &[
            (3, 0x3d064b8a, Some((1, 1060991634)), Some((1, 1085580172))),
            (0, 0x3c842108, Some((2, 1050048965)), None),
            (2, 0x3c820821, Some((3, 1045981180)), None),
        ],
    ),
    (
        "device/q1/s3/k3/filter",
        &[
            (3, 0x3d064b8a, Some((1, 1060991634)), Some((1, 1085580172))),
            (0, 0x3c842108, Some((2, 1050048965)), None),
            (2, 0x3c820821, Some((3, 1045981180)), None),
        ],
    ),
    (
        "device/q1/s3/k3/filter-hint",
        &[
            (2, 0x3c820821, Some((3, 1045981180)), None),
            (3, 0x3d064b8a, Some((1, 1060991634)), Some((1, 1085580172))),
            (0, 0x3c842108, Some((2, 1050048965)), None),
        ],
    ),
    (
        "device/q1/s3/k8/plain",
        &[
            (3, 0x3d064b8a, Some((1, 1060991634)), Some((1, 1085580172))),
            (0, 0x3c842108, Some((2, 1050048965)), None),
            (2, 0x3c820821, Some((3, 1045981180)), None),
            (1, 0x3c800000, Some((4, 1044169658)), None),
            (6, 0x3c7c0fc1, Some((5, 1041869406)), None),
            (4, 0x3c783e10, Some((6, 1041220597)), None),
            (7, 0x3c74898d, Some((7, 1034218421)), None),
            (5, 0x3c70f0f1, Some((8, 1033318644)), None),
        ],
    ),
    (
        "device/q1/s3/k8/filter",
        &[
            (3, 0x3d064b8a, Some((1, 1060991634)), Some((1, 1085580172))),
            (0, 0x3c842108, Some((2, 1050048965)), None),
            (2, 0x3c820821, Some((3, 1045981180)), None),
            (6, 0x3c800000, Some((4, 1041869406)), None),
            (4, 0x3c7c0fc1, Some((5, 1041220597)), None),
            (7, 0x3c783e10, Some((6, 1034218421)), None),
            (5, 0x3c74898d, Some((7, 1033318644)), None),
        ],
    ),
    (
        "device/q1/s3/k8/filter-hint",
        &[
            (2, 0x3c820821, Some((3, 1045981180)), None),
            (3, 0x3d064b8a, Some((1, 1060991634)), Some((1, 1085580172))),
            (0, 0x3c842108, Some((2, 1050048965)), None),
            (6, 0x3c800000, Some((4, 1041869406)), None),
            (4, 0x3c7c0fc1, Some((5, 1041220597)), None),
            (7, 0x3c783e10, Some((6, 1034218421)), None),
            (5, 0x3c74898d, Some((7, 1033318644)), None),
        ],
    ),
    ("device/q2/s0/k1/plain", &[(7, 0x3f0584dc, None, None)]),
    ("device/q2/s0/k1/filter", &[(7, 0x3f0584dc, None, None)]),
    (
        "device/q2/s0/k1/filter-hint",
        &[(2, 0xbd5ca4e2, None, None)],
    ),
    (
        "device/q2/s0/k3/plain",
        &[
            (7, 0x3f0584dc, None, None),
            (6, 0x3f037c77, None, None),
            (5, 0x3e906ce1, None, None),
        ],
    ),
    (
        "device/q2/s0/k3/filter",
        &[
            (7, 0x3f0584dc, None, None),
            (6, 0x3f037c77, None, None),
            (5, 0x3e906ce1, None, None),
        ],
    ),
    (
        "device/q2/s0/k3/filter-hint",
        &[
            (2, 0xbd5ca4e2, None, None),
            (7, 0x3f0584dc, None, None),
            (6, 0x3f037c77, None, None),
        ],
    ),
    (
        "device/q2/s0/k8/plain",
        &[
            (7, 0x3f0584dc, None, None),
            (6, 0x3f037c77, None, None),
            (5, 0x3e906ce1, None, None),
            (1, 0x3df21790, None, None),
            (0, 0x3de42b95, None, None),
            (3, 0x3da47c70, None, None),
            (2, 0xbd5ca4e2, None, None),
            (4, 0xbe640491, None, None),
        ],
    ),
    (
        "device/q2/s0/k8/filter",
        &[
            (7, 0x3f0584dc, None, None),
            (6, 0x3f037c77, None, None),
            (5, 0x3e906ce1, None, None),
            (0, 0x3de42b95, None, None),
            (3, 0x3da47c70, None, None),
            (2, 0xbd5ca4e2, None, None),
            (4, 0xbe640491, None, None),
        ],
    ),
    (
        "device/q2/s0/k8/filter-hint",
        &[
            (2, 0xbd5ca4e2, None, None),
            (7, 0x3f0584dc, None, None),
            (6, 0x3f037c77, None, None),
            (5, 0x3e906ce1, None, None),
            (0, 0x3de42b95, None, None),
            (3, 0x3da47c70, None, None),
            (4, 0xbe640491, None, None),
        ],
    ),
    (
        "device/q2/s1/k1/plain",
        &[(7, 0x40943f03, None, Some((1, 1083457283)))],
    ),
    (
        "device/q2/s1/k1/filter",
        &[(7, 0x40943f03, None, Some((1, 1083457283)))],
    ),
    (
        "device/q2/s1/k1/filter-hint",
        &[(7, 0x40943f03, None, Some((1, 1083457283)))],
    ),
    (
        "device/q2/s1/k3/plain",
        &[
            (7, 0x40943f03, None, Some((1, 1083457283))),
            (6, 0x3fa6afe8, None, Some((2, 1067888616))),
            (5, 0x3fa151db, None, Some((3, 1067536859))),
        ],
    ),
    (
        "device/q2/s1/k3/filter",
        &[
            (7, 0x40943f03, None, Some((1, 1083457283))),
            (6, 0x3fa6afe8, None, Some((2, 1067888616))),
            (5, 0x3fa151db, None, Some((3, 1067536859))),
        ],
    ),
    (
        "device/q2/s1/k3/filter-hint",
        &[
            (7, 0x40943f03, None, Some((1, 1083457283))),
            (6, 0x3fa6afe8, None, Some((2, 1067888616))),
            (5, 0x3fa151db, None, Some((3, 1067536859))),
        ],
    ),
    (
        "device/q2/s1/k8/plain",
        &[
            (7, 0x40943f03, None, Some((1, 1083457283))),
            (6, 0x3fa6afe8, None, Some((2, 1067888616))),
            (5, 0x3fa151db, None, Some((3, 1067536859))),
        ],
    ),
    (
        "device/q2/s1/k8/filter",
        &[
            (7, 0x40943f03, None, Some((1, 1083457283))),
            (6, 0x3fa6afe8, None, Some((2, 1067888616))),
            (5, 0x3fa151db, None, Some((3, 1067536859))),
        ],
    ),
    (
        "device/q2/s1/k8/filter-hint",
        &[
            (7, 0x40943f03, None, Some((1, 1083457283))),
            (6, 0x3fa6afe8, None, Some((2, 1067888616))),
            (5, 0x3fa151db, None, Some((3, 1067536859))),
        ],
    ),
    (
        "device/q2/s2/k1/plain",
        &[(7, 0x3f2a4367, Some((1, 1057326300)), Some((1, 1083457283)))],
    ),
    (
        "device/q2/s2/k1/filter",
        &[(7, 0x3f2a4367, Some((1, 1057326300)), Some((1, 1083457283)))],
    ),
    (
        "device/q2/s2/k1/filter-hint",
        &[(7, 0x3f2a4367, Some((1, 1057326300)), Some((1, 1083457283)))],
    ),
    (
        "device/q2/s2/k3/plain",
        &[
            (7, 0x3f2a4367, Some((1, 1057326300)), Some((1, 1083457283))),
            (6, 0x3ee341e5, Some((2, 1057193079)), Some((2, 1067888616))),
            (5, 0x3e8ee258, Some((3, 1049652449)), Some((3, 1067536859))),
        ],
    ),
    (
        "device/q2/s2/k3/filter",
        &[
            (7, 0x3f2a4367, Some((1, 1057326300)), Some((1, 1083457283))),
            (6, 0x3ee341e5, Some((2, 1057193079)), Some((2, 1067888616))),
            (5, 0x3e8ee258, Some((3, 1049652449)), Some((3, 1067536859))),
        ],
    ),
    (
        "device/q2/s2/k3/filter-hint",
        &[
            (7, 0x3f2a4367, Some((1, 1057326300)), Some((1, 1083457283))),
            (6, 0x3ee341e5, Some((2, 1057193079)), Some((2, 1067888616))),
            (5, 0x3e8ee258, Some((3, 1049652449)), Some((3, 1067536859))),
        ],
    ),
    (
        "device/q2/s2/k8/plain",
        &[
            (7, 0x3f2a4367, Some((1, 1057326300)), Some((1, 1083457283))),
            (6, 0x3ee341e5, Some((2, 1057193079)), Some((2, 1067888616))),
            (5, 0x3e8ee258, Some((3, 1049652449)), Some((3, 1067536859))),
            (1, 0x3da976e5, Some((4, 1039275920)), None),
            (0, 0x3d9fb81b, Some((5, 1038363541)), None),
            (3, 0x3d6647d0, Some((6, 1034189936)), None),
        ],
    ),
    (
        "device/q2/s2/k8/filter",
        &[
            (7, 0x3f2a4367, Some((1, 1057326300)), Some((1, 1083457283))),
            (6, 0x3ee341e5, Some((2, 1057193079)), Some((2, 1067888616))),
            (5, 0x3e8ee258, Some((3, 1049652449)), Some((3, 1067536859))),
            (0, 0x3d9fb81b, Some((4, 1038363541)), None),
            (3, 0x3d6647d0, Some((5, 1034189936)), None),
        ],
    ),
    (
        "device/q2/s2/k8/filter-hint",
        &[
            (7, 0x3f2a4367, Some((1, 1057326300)), Some((1, 1083457283))),
            (6, 0x3ee341e5, Some((2, 1057193079)), Some((2, 1067888616))),
            (5, 0x3e8ee258, Some((3, 1049652449)), Some((3, 1067536859))),
            (0, 0x3d9fb81b, Some((4, 1038363541)), None),
            (3, 0x3d6647d0, Some((5, 1034189936)), None),
        ],
    ),
    (
        "device/q2/s3/k1/plain",
        &[(7, 0x3d064b8a, Some((1, 1057326300)), Some((1, 1083457283)))],
    ),
    (
        "device/q2/s3/k1/filter",
        &[(7, 0x3d064b8a, Some((1, 1057326300)), Some((1, 1083457283)))],
    ),
    (
        "device/q2/s3/k1/filter-hint",
        &[(7, 0x3d064b8a, Some((1, 1057326300)), Some((1, 1083457283)))],
    ),
    (
        "device/q2/s3/k3/plain",
        &[
            (7, 0x3d064b8a, Some((1, 1057326300)), Some((1, 1083457283))),
            (6, 0x3d042108, Some((2, 1057193079)), Some((2, 1067888616))),
            (5, 0x3d020821, Some((3, 1049652449)), Some((3, 1067536859))),
        ],
    ),
    (
        "device/q2/s3/k3/filter",
        &[
            (7, 0x3d064b8a, Some((1, 1057326300)), Some((1, 1083457283))),
            (6, 0x3d042108, Some((2, 1057193079)), Some((2, 1067888616))),
            (5, 0x3d020821, Some((3, 1049652449)), Some((3, 1067536859))),
        ],
    ),
    (
        "device/q2/s3/k3/filter-hint",
        &[
            (7, 0x3d064b8a, Some((1, 1057326300)), Some((1, 1083457283))),
            (6, 0x3d042108, Some((2, 1057193079)), Some((2, 1067888616))),
            (5, 0x3d020821, Some((3, 1049652449)), Some((3, 1067536859))),
        ],
    ),
    (
        "device/q2/s3/k8/plain",
        &[
            (7, 0x3d064b8a, Some((1, 1057326300)), Some((1, 1083457283))),
            (6, 0x3d042108, Some((2, 1057193079)), Some((2, 1067888616))),
            (5, 0x3d020821, Some((3, 1049652449)), Some((3, 1067536859))),
            (1, 0x3c800000, Some((4, 1039275920)), None),
            (0, 0x3c7c0fc1, Some((5, 1038363541)), None),
            (3, 0x3c783e10, Some((6, 1034189936)), None),
        ],
    ),
    (
        "device/q2/s3/k8/filter",
        &[
            (7, 0x3d064b8a, Some((1, 1057326300)), Some((1, 1083457283))),
            (6, 0x3d042108, Some((2, 1057193079)), Some((2, 1067888616))),
            (5, 0x3d020821, Some((3, 1049652449)), Some((3, 1067536859))),
            (0, 0x3c800000, Some((4, 1038363541)), None),
            (3, 0x3c7c0fc1, Some((5, 1034189936)), None),
        ],
    ),
    (
        "device/q2/s3/k8/filter-hint",
        &[
            (7, 0x3d064b8a, Some((1, 1057326300)), Some((1, 1083457283))),
            (6, 0x3d042108, Some((2, 1057193079)), Some((2, 1067888616))),
            (5, 0x3d020821, Some((3, 1049652449)), Some((3, 1067536859))),
            (0, 0x3c800000, Some((4, 1038363541)), None),
            (3, 0x3c7c0fc1, Some((5, 1034189936)), None),
        ],
    ),
    ("exact/q0/s0/k1/plain", &[(1, 0x3f067781, None, None)]),
    ("exact/q0/s0/k1/filter", &[(0, 0x3eeaeffa, None, None)]),
    ("exact/q0/s0/k1/filter-hint", &[(2, 0x3ed33b42, None, None)]),
    (
        "exact/q0/s0/k3/plain",
        &[
            (1, 0x3f067781, None, None),
            (0, 0x3eeaeffa, None, None),
            (2, 0x3ed33b42, None, None),
        ],
    ),
    (
        "exact/q0/s0/k3/filter",
        &[
            (0, 0x3eeaeffa, None, None),
            (2, 0x3ed33b42, None, None),
            (3, 0x3eab7987, None, None),
        ],
    ),
    (
        "exact/q0/s0/k3/filter-hint",
        &[
            (2, 0x3ed33b42, None, None),
            (0, 0x3eeaeffa, None, None),
            (3, 0x3eab7987, None, None),
        ],
    ),
    (
        "exact/q0/s0/k6/plain",
        &[
            (1, 0x3f067781, None, None),
            (0, 0x3eeaeffa, None, None),
            (2, 0x3ed33b42, None, None),
            (3, 0x3eab7987, None, None),
            (4, 0x3e940fd9, None, None),
            (5, 0xbc80ff7b, None, None),
        ],
    ),
    (
        "exact/q0/s0/k6/filter",
        &[
            (0, 0x3eeaeffa, None, None),
            (2, 0x3ed33b42, None, None),
            (3, 0x3eab7987, None, None),
            (4, 0x3e940fd9, None, None),
            (5, 0xbc80ff7b, None, None),
        ],
    ),
    (
        "exact/q0/s0/k6/filter-hint",
        &[
            (2, 0x3ed33b42, None, None),
            (0, 0x3eeaeffa, None, None),
            (3, 0x3eab7987, None, None),
            (4, 0x3e940fd9, None, None),
            (5, 0xbc80ff7b, None, None),
        ],
    ),
    (
        "exact/q0/s1/k1/plain",
        &[(1, 0x3ffc9e94, None, Some((1, 1073520276)))],
    ),
    (
        "exact/q0/s1/k1/filter",
        &[(0, 0x3f30394a, None, Some((1, 1060125002)))],
    ),
    (
        "exact/q0/s1/k1/filter-hint",
        &[(2, 0x3f30394a, None, Some((2, 1060125002)))],
    ),
    (
        "exact/q0/s1/k3/plain",
        &[
            (1, 0x3ffc9e94, None, Some((1, 1073520276))),
            (0, 0x3f30394a, None, Some((2, 1060125002))),
            (2, 0x3f30394a, None, Some((3, 1060125002))),
        ],
    ),
    (
        "exact/q0/s1/k3/filter",
        &[
            (0, 0x3f30394a, None, Some((1, 1060125002))),
            (2, 0x3f30394a, None, Some((2, 1060125002))),
        ],
    ),
    (
        "exact/q0/s1/k3/filter-hint",
        &[
            (2, 0x3f30394a, None, Some((2, 1060125002))),
            (0, 0x3f30394a, None, Some((1, 1060125002))),
        ],
    ),
    (
        "exact/q0/s1/k6/plain",
        &[
            (1, 0x3ffc9e94, None, Some((1, 1073520276))),
            (0, 0x3f30394a, None, Some((2, 1060125002))),
            (2, 0x3f30394a, None, Some((3, 1060125002))),
        ],
    ),
    (
        "exact/q0/s1/k6/filter",
        &[
            (0, 0x3f30394a, None, Some((1, 1060125002))),
            (2, 0x3f30394a, None, Some((2, 1060125002))),
        ],
    ),
    (
        "exact/q0/s1/k6/filter-hint",
        &[
            (2, 0x3f30394a, None, Some((2, 1060125002))),
            (0, 0x3f30394a, None, Some((1, 1060125002))),
        ],
    ),
    (
        "exact/q0/s2/k1/plain",
        &[(1, 0x3f2aed41, Some((1, 1057388417)), Some((1, 1073520276)))],
    ),
    (
        "exact/q0/s2/k1/filter",
        &[(0, 0x3f1f0731, Some((1, 1055584250)), Some((1, 1060125002)))],
    ),
    (
        "exact/q0/s2/k1/filter-hint",
        &[(2, 0x3f16bb24, Some((2, 1054030658)), Some((2, 1060125002)))],
    ),
    (
        "exact/q0/s2/k3/plain",
        &[
            (1, 0x3f2aed41, Some((1, 1057388417)), Some((1, 1073520276))),
            (0, 0x3eda07e2, Some((2, 1055584250)), Some((2, 1060125002))),
            (2, 0x3ec96fc8, Some((3, 1054030658)), Some((3, 1060125002))),
        ],
    ),
    (
        "exact/q0/s2/k3/filter",
        &[
            (0, 0x3f1f0731, Some((1, 1055584250)), Some((1, 1060125002))),
            (2, 0x3f16bb24, Some((2, 1054030658)), Some((2, 1060125002))),
            (3, 0x3e70108a, Some((3, 1051425159)), None),
        ],
    ),
    (
        "exact/q0/s2/k3/filter-hint",
        &[
            (2, 0x3f16bb24, Some((2, 1054030658)), Some((2, 1060125002))),
            (0, 0x3f1f0731, Some((1, 1055584250)), Some((1, 1060125002))),
            (3, 0x3e70108a, Some((3, 1051425159)), None),
        ],
    ),
    (
        "exact/q0/s2/k6/plain",
        &[
            (1, 0x3f2aed41, Some((1, 1057388417)), Some((1, 1073520276))),
            (0, 0x3eda07e2, Some((2, 1055584250)), Some((2, 1060125002))),
            (2, 0x3ec96fc8, Some((3, 1054030658)), Some((3, 1060125002))),
            (3, 0x3e70108a, Some((4, 1051425159)), None),
            (4, 0x3e4f4963, Some((5, 1049890777)), None),
        ],
    ),
    (
        "exact/q0/s2/k6/filter",
        &[
            (0, 0x3f1f0731, Some((1, 1055584250)), Some((1, 1060125002))),
            (2, 0x3f16bb24, Some((2, 1054030658)), Some((2, 1060125002))),
            (3, 0x3e70108a, Some((3, 1051425159)), None),
            (4, 0x3e4f4963, Some((4, 1049890777)), None),
        ],
    ),
    (
        "exact/q0/s2/k6/filter-hint",
        &[
            (2, 0x3f16bb24, Some((2, 1054030658)), Some((2, 1060125002))),
            (0, 0x3f1f0731, Some((1, 1055584250)), Some((1, 1060125002))),
            (3, 0x3e70108a, Some((3, 1051425159)), None),
            (4, 0x3e4f4963, Some((4, 1049890777)), None),
        ],
    ),
    (
        "exact/q0/s3/k1/plain",
        &[(1, 0x3d064b8a, Some((1, 1057388417)), Some((1, 1073520276)))],
    ),
    (
        "exact/q0/s3/k1/filter",
        &[(0, 0x3d064b8a, Some((1, 1055584250)), Some((1, 1060125002)))],
    ),
    (
        "exact/q0/s3/k1/filter-hint",
        &[(2, 0x3d042108, Some((2, 1054030658)), Some((2, 1060125002)))],
    ),
    (
        "exact/q0/s3/k3/plain",
        &[
            (1, 0x3d064b8a, Some((1, 1057388417)), Some((1, 1073520276))),
            (0, 0x3d042108, Some((2, 1055584250)), Some((2, 1060125002))),
            (2, 0x3d020821, Some((3, 1054030658)), Some((3, 1060125002))),
        ],
    ),
    (
        "exact/q0/s3/k3/filter",
        &[
            (0, 0x3d064b8a, Some((1, 1055584250)), Some((1, 1060125002))),
            (2, 0x3d042108, Some((2, 1054030658)), Some((2, 1060125002))),
            (3, 0x3c820821, Some((3, 1051425159)), None),
        ],
    ),
    (
        "exact/q0/s3/k3/filter-hint",
        &[
            (2, 0x3d042108, Some((2, 1054030658)), Some((2, 1060125002))),
            (0, 0x3d064b8a, Some((1, 1055584250)), Some((1, 1060125002))),
            (3, 0x3c820821, Some((3, 1051425159)), None),
        ],
    ),
    (
        "exact/q0/s3/k6/plain",
        &[
            (1, 0x3d064b8a, Some((1, 1057388417)), Some((1, 1073520276))),
            (0, 0x3d042108, Some((2, 1055584250)), Some((2, 1060125002))),
            (2, 0x3d020821, Some((3, 1054030658)), Some((3, 1060125002))),
            (3, 0x3c800000, Some((4, 1051425159)), None),
            (4, 0x3c7c0fc1, Some((5, 1049890777)), None),
        ],
    ),
    (
        "exact/q0/s3/k6/filter",
        &[
            (0, 0x3d064b8a, Some((1, 1055584250)), Some((1, 1060125002))),
            (2, 0x3d042108, Some((2, 1054030658)), Some((2, 1060125002))),
            (3, 0x3c820821, Some((3, 1051425159)), None),
            (4, 0x3c800000, Some((4, 1049890777)), None),
        ],
    ),
    (
        "exact/q0/s3/k6/filter-hint",
        &[
            (2, 0x3d042108, Some((2, 1054030658)), Some((2, 1060125002))),
            (0, 0x3d064b8a, Some((1, 1055584250)), Some((1, 1060125002))),
            (3, 0x3c820821, Some((3, 1051425159)), None),
            (4, 0x3c800000, Some((4, 1049890777)), None),
        ],
    ),
    ("exact/q1/s0/k1/plain", &[(1, 0x3ecf6a41, None, None)]),
    ("exact/q1/s0/k1/filter", &[(0, 0x3ec871fd, None, None)]),
    ("exact/q1/s0/k1/filter-hint", &[(2, 0x3ec4fe9e, None, None)]),
    (
        "exact/q1/s0/k3/plain",
        &[
            (1, 0x3ecf6a41, None, None),
            (0, 0x3ec871fd, None, None),
            (2, 0x3ec4fe9e, None, None),
        ],
    ),
    (
        "exact/q1/s0/k3/filter",
        &[
            (0, 0x3ec871fd, None, None),
            (2, 0x3ec4fe9e, None, None),
            (5, 0x3ea53027, None, None),
        ],
    ),
    (
        "exact/q1/s0/k3/filter-hint",
        &[
            (2, 0x3ec4fe9e, None, None),
            (0, 0x3ec871fd, None, None),
            (5, 0x3ea53027, None, None),
        ],
    ),
    (
        "exact/q1/s0/k6/plain",
        &[
            (1, 0x3ecf6a41, None, None),
            (0, 0x3ec871fd, None, None),
            (2, 0x3ec4fe9e, None, None),
            (5, 0x3ea53027, None, None),
            (4, 0x3e9c053a, None, None),
            (3, 0x3e02d9c4, None, None),
        ],
    ),
    (
        "exact/q1/s0/k6/filter",
        &[
            (0, 0x3ec871fd, None, None),
            (2, 0x3ec4fe9e, None, None),
            (5, 0x3ea53027, None, None),
            (4, 0x3e9c053a, None, None),
            (3, 0x3e02d9c4, None, None),
        ],
    ),
    (
        "exact/q1/s0/k6/filter-hint",
        &[
            (2, 0x3ec4fe9e, None, None),
            (0, 0x3ec871fd, None, None),
            (5, 0x3ea53027, None, None),
            (4, 0x3e9c053a, None, None),
            (3, 0x3e02d9c4, None, None),
        ],
    ),
    (
        "exact/q1/s1/k1/plain",
        &[(0, 0x3fc3d1b7, None, Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s1/k1/filter",
        &[(0, 0x3fc3d1b7, None, Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s1/k1/filter-hint",
        &[(0, 0x3fc3d1b7, None, Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s1/k3/plain",
        &[(0, 0x3fc3d1b7, None, Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s1/k3/filter",
        &[(0, 0x3fc3d1b7, None, Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s1/k3/filter-hint",
        &[(0, 0x3fc3d1b7, None, Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s1/k6/plain",
        &[(0, 0x3fc3d1b7, None, Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s1/k6/filter",
        &[(0, 0x3fc3d1b7, None, Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s1/k6/filter-hint",
        &[(0, 0x3fc3d1b7, None, Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s2/k1/plain",
        &[(0, 0x3f12f4b2, Some((2, 1053323773)), Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s2/k1/filter",
        &[(0, 0x3f12f4b2, Some((1, 1053323773)), Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s2/k1/filter-hint",
        &[(2, 0x3e89e56e, Some((2, 1053097630)), None)],
    ),
    (
        "exact/q1/s2/k3/plain",
        &[
            (0, 0x3f12f4b2, Some((2, 1053323773)), Some((1, 1069797815))),
            (1, 0x3e9130c7, Some((1, 1053780545)), None),
            (2, 0x3e89e56e, Some((3, 1053097630)), None),
        ],
    ),
    (
        "exact/q1/s2/k3/filter",
        &[
            (0, 0x3f12f4b2, Some((1, 1053323773)), Some((1, 1069797815))),
            (2, 0x3e89e56e, Some((2, 1053097630)), None),
            (5, 0x3e67436a, Some((3, 1051013159)), None),
        ],
    ),
    (
        "exact/q1/s2/k3/filter-hint",
        &[
            (2, 0x3e89e56e, Some((2, 1053097630)), None),
            (0, 0x3f12f4b2, Some((1, 1053323773)), Some((1, 1069797815))),
            (5, 0x3e67436a, Some((3, 1051013159)), None),
        ],
    ),
    (
        "exact/q1/s2/k6/plain",
        &[
            (0, 0x3f12f4b2, Some((2, 1053323773)), Some((1, 1069797815))),
            (1, 0x3e9130c7, Some((1, 1053780545)), None),
            (2, 0x3e89e56e, Some((3, 1053097630)), None),
            (5, 0x3e67436a, Some((4, 1051013159)), None),
            (4, 0x3e5a6db7, Some((5, 1050412346)), None),
            (3, 0x3db730df, Some((6, 1040374212)), None),
        ],
    ),
    (
        "exact/q1/s2/k6/filter",
        &[
            (0, 0x3f12f4b2, Some((1, 1053323773)), Some((1, 1069797815))),
            (2, 0x3e89e56e, Some((2, 1053097630)), None),
            (5, 0x3e67436a, Some((3, 1051013159)), None),
            (4, 0x3e5a6db7, Some((4, 1050412346)), None),
            (3, 0x3db730df, Some((5, 1040374212)), None),
        ],
    ),
    (
        "exact/q1/s2/k6/filter-hint",
        &[
            (2, 0x3e89e56e, Some((2, 1053097630)), None),
            (0, 0x3f12f4b2, Some((1, 1053323773)), Some((1, 1069797815))),
            (5, 0x3e67436a, Some((3, 1051013159)), None),
            (4, 0x3e5a6db7, Some((4, 1050412346)), None),
            (3, 0x3db730df, Some((5, 1040374212)), None),
        ],
    ),
    (
        "exact/q1/s3/k1/plain",
        &[(0, 0x3d053649, Some((2, 1053323773)), Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s3/k1/filter",
        &[(0, 0x3d064b8a, Some((1, 1053323773)), Some((1, 1069797815)))],
    ),
    (
        "exact/q1/s3/k1/filter-hint",
        &[(2, 0x3c842108, Some((2, 1053097630)), None)],
    ),
    (
        "exact/q1/s3/k3/plain",
        &[
            (0, 0x3d053649, Some((2, 1053323773)), Some((1, 1069797815))),
            (1, 0x3c864b8a, Some((1, 1053780545)), None),
            (2, 0x3c820821, Some((3, 1053097630)), None),
        ],
    ),
    (
        "exact/q1/s3/k3/filter",
        &[
            (0, 0x3d064b8a, Some((1, 1053323773)), Some((1, 1069797815))),
            (2, 0x3c842108, Some((2, 1053097630)), None),
            (5, 0x3c820821, Some((3, 1051013159)), None),
        ],
    ),
    (
        "exact/q1/s3/k3/filter-hint",
        &[
            (2, 0x3c842108, Some((2, 1053097630)), None),
            (0, 0x3d064b8a, Some((1, 1053323773)), Some((1, 1069797815))),
            (5, 0x3c820821, Some((3, 1051013159)), None),
        ],
    ),
    (
        "exact/q1/s3/k6/plain",
        &[
            (0, 0x3d053649, Some((2, 1053323773)), Some((1, 1069797815))),
            (1, 0x3c864b8a, Some((1, 1053780545)), None),
            (2, 0x3c820821, Some((3, 1053097630)), None),
            (5, 0x3c800000, Some((4, 1051013159)), None),
            (4, 0x3c7c0fc1, Some((5, 1050412346)), None),
            (3, 0x3c783e10, Some((6, 1040374212)), None),
        ],
    ),
    (
        "exact/q1/s3/k6/filter",
        &[
            (0, 0x3d064b8a, Some((1, 1053323773)), Some((1, 1069797815))),
            (2, 0x3c842108, Some((2, 1053097630)), None),
            (5, 0x3c820821, Some((3, 1051013159)), None),
            (4, 0x3c800000, Some((4, 1050412346)), None),
            (3, 0x3c7c0fc1, Some((5, 1040374212)), None),
        ],
    ),
    (
        "exact/q1/s3/k6/filter-hint",
        &[
            (2, 0x3c842108, Some((2, 1053097630)), None),
            (0, 0x3d064b8a, Some((1, 1053323773)), Some((1, 1069797815))),
            (5, 0x3c820821, Some((3, 1051013159)), None),
            (4, 0x3c800000, Some((4, 1050412346)), None),
            (3, 0x3c7c0fc1, Some((5, 1040374212)), None),
        ],
    ),
    ("exact/q2/s0/k1/plain", &[(4, 0x3f1e25fa, None, None)]),
    ("exact/q2/s0/k1/filter", &[(4, 0x3f1e25fa, None, None)]),
    ("exact/q2/s0/k1/filter-hint", &[(2, 0x3e93a568, None, None)]),
    (
        "exact/q2/s0/k3/plain",
        &[
            (4, 0x3f1e25fa, None, None),
            (3, 0x3f06c163, None, None),
            (1, 0x3eae7cc8, None, None),
        ],
    ),
    (
        "exact/q2/s0/k3/filter",
        &[
            (4, 0x3f1e25fa, None, None),
            (3, 0x3f06c163, None, None),
            (2, 0x3e93a568, None, None),
        ],
    ),
    (
        "exact/q2/s0/k3/filter-hint",
        &[
            (2, 0x3e93a568, None, None),
            (4, 0x3f1e25fa, None, None),
            (3, 0x3f06c163, None, None),
        ],
    ),
    (
        "exact/q2/s0/k6/plain",
        &[
            (4, 0x3f1e25fa, None, None),
            (3, 0x3f06c163, None, None),
            (1, 0x3eae7cc8, None, None),
            (2, 0x3e93a568, None, None),
            (0, 0x3e6cb649, None, None),
            (5, 0x3dd47dae, None, None),
        ],
    ),
    (
        "exact/q2/s0/k6/filter",
        &[
            (4, 0x3f1e25fa, None, None),
            (3, 0x3f06c163, None, None),
            (2, 0x3e93a568, None, None),
            (0, 0x3e6cb649, None, None),
            (5, 0x3dd47dae, None, None),
        ],
    ),
    (
        "exact/q2/s0/k6/filter-hint",
        &[
            (2, 0x3e93a568, None, None),
            (4, 0x3f1e25fa, None, None),
            (3, 0x3f06c163, None, None),
            (0, 0x3e6cb649, None, None),
            (5, 0x3dd47dae, None, None),
        ],
    ),
    (
        "exact/q2/s1/k1/plain",
        &[(4, 0x403210bd, None, Some((1, 1077022909)))],
    ),
    (
        "exact/q2/s1/k1/filter",
        &[(4, 0x403210bd, None, Some((1, 1077022909)))],
    ),
    (
        "exact/q2/s1/k1/filter-hint",
        &[(4, 0x403210bd, None, Some((1, 1077022909)))],
    ),
    (
        "exact/q2/s1/k3/plain",
        &[
            (4, 0x403210bd, None, Some((1, 1077022909))),
            (3, 0x3f8eac53, None, Some((2, 1066314835))),
        ],
    ),
    (
        "exact/q2/s1/k3/filter",
        &[
            (4, 0x403210bd, None, Some((1, 1077022909))),
            (3, 0x3f8eac53, None, Some((2, 1066314835))),
        ],
    ),
    (
        "exact/q2/s1/k3/filter-hint",
        &[
            (4, 0x403210bd, None, Some((1, 1077022909))),
            (3, 0x3f8eac53, None, Some((2, 1066314835))),
        ],
    ),
    (
        "exact/q2/s1/k6/plain",
        &[
            (4, 0x403210bd, None, Some((1, 1077022909))),
            (3, 0x3f8eac53, None, Some((2, 1066314835))),
        ],
    ),
    (
        "exact/q2/s1/k6/filter",
        &[
            (4, 0x403210bd, None, Some((1, 1077022909))),
            (3, 0x3f8eac53, None, Some((2, 1066314835))),
        ],
    ),
    (
        "exact/q2/s1/k6/filter-hint",
        &[
            (4, 0x403210bd, None, Some((1, 1077022909))),
            (3, 0x3f8eac53, None, Some((2, 1066314835))),
        ],
    ),
    (
        "exact/q2/s2/k1/plain",
        &[(4, 0x3f3b80fc, Some((1, 1058940410)), Some((1, 1077022909)))],
    ),
    (
        "exact/q2/s2/k1/filter",
        &[(4, 0x3f3b80fc, Some((1, 1058940410)), Some((1, 1077022909)))],
    ),
    (
        "exact/q2/s2/k1/filter-hint",
        &[(2, 0x3e4eb45e, Some((3, 1049863528)), None)],
    ),
    (
        "exact/q2/s2/k3/plain",
        &[
            (4, 0x3f3b80fc, Some((1, 1058940410)), Some((1, 1077022909))),
            (3, 0x3efa315d, Some((2, 1057407331)), Some((2, 1066314835))),
            (1, 0x3e74484b, Some((3, 1051622600)), None),
        ],
    ),
    (
        "exact/q2/s2/k3/filter",
        &[
            (4, 0x3f3b80fc, Some((1, 1058940410)), Some((1, 1077022909))),
            (3, 0x3efa315d, Some((2, 1057407331)), Some((2, 1066314835))),
            (2, 0x3e4eb45e, Some((3, 1049863528)), None),
        ],
    ),
    (
        "exact/q2/s2/k3/filter-hint",
        &[
            (2, 0x3e4eb45e, Some((3, 1049863528)), None),
            (4, 0x3f3b80fc, Some((1, 1058940410)), Some((1, 1077022909))),
            (3, 0x3efa315d, Some((2, 1057407331)), Some((2, 1066314835))),
        ],
    ),
    (
        "exact/q2/s2/k6/plain",
        &[
            (4, 0x3f3b80fc, Some((1, 1058940410)), Some((1, 1077022909))),
            (3, 0x3efa315d, Some((2, 1057407331)), Some((2, 1066314835))),
            (1, 0x3e74484b, Some((3, 1051622600)), None),
            (2, 0x3e4eb45e, Some((4, 1049863528)), None),
            (0, 0x3e25b2cd, Some((5, 1047311945)), None),
            (5, 0x3d94be60, Some((6, 1037335982)), None),
        ],
    ),
    (
        "exact/q2/s2/k6/filter",
        &[
            (4, 0x3f3b80fc, Some((1, 1058940410)), Some((1, 1077022909))),
            (3, 0x3efa315d, Some((2, 1057407331)), Some((2, 1066314835))),
            (2, 0x3e4eb45e, Some((3, 1049863528)), None),
            (0, 0x3e25b2cd, Some((4, 1047311945)), None),
            (5, 0x3d94be60, Some((5, 1037335982)), None),
        ],
    ),
    (
        "exact/q2/s2/k6/filter-hint",
        &[
            (2, 0x3e4eb45e, Some((3, 1049863528)), None),
            (4, 0x3f3b80fc, Some((1, 1058940410)), Some((1, 1077022909))),
            (3, 0x3efa315d, Some((2, 1057407331)), Some((2, 1066314835))),
            (0, 0x3e25b2cd, Some((4, 1047311945)), None),
            (5, 0x3d94be60, Some((5, 1037335982)), None),
        ],
    ),
    (
        "exact/q2/s3/k1/plain",
        &[(4, 0x3d064b8a, Some((1, 1058940410)), Some((1, 1077022909)))],
    ),
    (
        "exact/q2/s3/k1/filter",
        &[(4, 0x3d064b8a, Some((1, 1058940410)), Some((1, 1077022909)))],
    ),
    (
        "exact/q2/s3/k1/filter-hint",
        &[(2, 0x3c820821, Some((3, 1049863528)), None)],
    ),
    (
        "exact/q2/s3/k3/plain",
        &[
            (4, 0x3d064b8a, Some((1, 1058940410)), Some((1, 1077022909))),
            (3, 0x3d042108, Some((2, 1057407331)), Some((2, 1066314835))),
            (1, 0x3c820821, Some((3, 1051622600)), None),
        ],
    ),
    (
        "exact/q2/s3/k3/filter",
        &[
            (4, 0x3d064b8a, Some((1, 1058940410)), Some((1, 1077022909))),
            (3, 0x3d042108, Some((2, 1057407331)), Some((2, 1066314835))),
            (2, 0x3c820821, Some((3, 1049863528)), None),
        ],
    ),
    (
        "exact/q2/s3/k3/filter-hint",
        &[
            (2, 0x3c820821, Some((3, 1049863528)), None),
            (4, 0x3d064b8a, Some((1, 1058940410)), Some((1, 1077022909))),
            (3, 0x3d042108, Some((2, 1057407331)), Some((2, 1066314835))),
        ],
    ),
    (
        "exact/q2/s3/k6/plain",
        &[
            (4, 0x3d064b8a, Some((1, 1058940410)), Some((1, 1077022909))),
            (3, 0x3d042108, Some((2, 1057407331)), Some((2, 1066314835))),
            (1, 0x3c820821, Some((3, 1051622600)), None),
            (2, 0x3c800000, Some((4, 1049863528)), None),
            (0, 0x3c7c0fc1, Some((5, 1047311945)), None),
            (5, 0x3c783e10, Some((6, 1037335982)), None),
        ],
    ),
    (
        "exact/q2/s3/k6/filter",
        &[
            (4, 0x3d064b8a, Some((1, 1058940410)), Some((1, 1077022909))),
            (3, 0x3d042108, Some((2, 1057407331)), Some((2, 1066314835))),
            (2, 0x3c820821, Some((3, 1049863528)), None),
            (0, 0x3c800000, Some((4, 1047311945)), None),
            (5, 0x3c7c0fc1, Some((5, 1037335982)), None),
        ],
    ),
    (
        "exact/q2/s3/k6/filter-hint",
        &[
            (2, 0x3c820821, Some((3, 1049863528)), None),
            (4, 0x3d064b8a, Some((1, 1058940410)), Some((1, 1077022909))),
            (3, 0x3d042108, Some((2, 1057407331)), Some((2, 1066314835))),
            (0, 0x3c800000, Some((4, 1047311945)), None),
            (5, 0x3c7c0fc1, Some((5, 1037335982)), None),
        ],
    ),
    ("exact/q3/s0/k1/plain", &[(1, 0x3f0a3115, None, None)]),
    ("exact/q3/s0/k1/filter", &[(2, 0x3ef8eaf0, None, None)]),
    ("exact/q3/s0/k1/filter-hint", &[(2, 0x3ef8eaf0, None, None)]),
    (
        "exact/q3/s0/k3/plain",
        &[
            (1, 0x3f0a3115, None, None),
            (2, 0x3ef8eaf0, None, None),
            (0, 0x3ec4d7ae, None, None),
        ],
    ),
    (
        "exact/q3/s0/k3/filter",
        &[
            (2, 0x3ef8eaf0, None, None),
            (0, 0x3ec4d7ae, None, None),
            (3, 0x3e8fee58, None, None),
        ],
    ),
    (
        "exact/q3/s0/k3/filter-hint",
        &[
            (2, 0x3ef8eaf0, None, None),
            (0, 0x3ec4d7ae, None, None),
            (3, 0x3e8fee58, None, None),
        ],
    ),
    (
        "exact/q3/s0/k6/plain",
        &[
            (1, 0x3f0a3115, None, None),
            (2, 0x3ef8eaf0, None, None),
            (0, 0x3ec4d7ae, None, None),
            (3, 0x3e8fee58, None, None),
            (4, 0x3e8b7a62, None, None),
            (5, 0x3e2960b6, None, None),
        ],
    ),
    (
        "exact/q3/s0/k6/filter",
        &[
            (2, 0x3ef8eaf0, None, None),
            (0, 0x3ec4d7ae, None, None),
            (3, 0x3e8fee58, None, None),
            (4, 0x3e8b7a62, None, None),
            (5, 0x3e2960b6, None, None),
        ],
    ),
    (
        "exact/q3/s0/k6/filter-hint",
        &[
            (2, 0x3ef8eaf0, None, None),
            (0, 0x3ec4d7ae, None, None),
            (3, 0x3e8fee58, None, None),
            (4, 0x3e8b7a62, None, None),
            (5, 0x3e2960b6, None, None),
        ],
    ),
    (
        "exact/q3/s1/k1/plain",
        &[(3, 0x3da44e11, None, Some((1, 1034178065)))],
    ),
    (
        "exact/q3/s1/k1/filter",
        &[(3, 0x3da44e11, None, Some((1, 1034178065)))],
    ),
    (
        "exact/q3/s1/k1/filter-hint",
        &[(2, 0x3d96ba65, None, Some((4, 1033288293)))],
    ),
    (
        "exact/q3/s1/k3/plain",
        &[
            (3, 0x3da44e11, None, Some((1, 1034178065))),
            (4, 0x3da44e11, None, Some((2, 1034178065))),
            (0, 0x3d96ba65, None, Some((3, 1033288293))),
        ],
    ),
    (
        "exact/q3/s1/k3/filter",
        &[
            (3, 0x3da44e11, None, Some((1, 1034178065))),
            (4, 0x3da44e11, None, Some((2, 1034178065))),
            (0, 0x3d96ba65, None, Some((3, 1033288293))),
        ],
    ),
    (
        "exact/q3/s1/k3/filter-hint",
        &[
            (2, 0x3d96ba65, None, Some((4, 1033288293))),
            (3, 0x3da44e11, None, Some((1, 1034178065))),
            (4, 0x3da44e11, None, Some((2, 1034178065))),
        ],
    ),
    (
        "exact/q3/s1/k6/plain",
        &[
            (3, 0x3da44e11, None, Some((1, 1034178065))),
            (4, 0x3da44e11, None, Some((2, 1034178065))),
            (0, 0x3d96ba65, None, Some((3, 1033288293))),
            (2, 0x3d96ba65, None, Some((4, 1033288293))),
            (5, 0x3d96ba65, None, Some((5, 1033288293))),
            (1, 0x3d861b20, None, Some((6, 1032198944))),
        ],
    ),
    (
        "exact/q3/s1/k6/filter",
        &[
            (3, 0x3da44e11, None, Some((1, 1034178065))),
            (4, 0x3da44e11, None, Some((2, 1034178065))),
            (0, 0x3d96ba65, None, Some((3, 1033288293))),
            (2, 0x3d96ba65, None, Some((4, 1033288293))),
            (5, 0x3d96ba65, None, Some((5, 1033288293))),
        ],
    ),
    (
        "exact/q3/s1/k6/filter-hint",
        &[
            (2, 0x3d96ba65, None, Some((4, 1033288293))),
            (3, 0x3da44e11, None, Some((1, 1034178065))),
            (4, 0x3da44e11, None, Some((2, 1034178065))),
            (0, 0x3d96ba65, None, Some((3, 1033288293))),
            (5, 0x3d96ba65, None, Some((5, 1033288293))),
        ],
    ),
    (
        "exact/q3/s2/k1/plain",
        &[(1, 0x3f1f6b22, Some((1, 1057632533)), Some((6, 1032198944)))],
    ),
    (
        "exact/q3/s2/k1/filter",
        &[(2, 0x3f1d9338, Some((1, 1056500464)), Some((4, 1033288293)))],
    ),
    (
        "exact/q3/s2/k1/filter-hint",
        &[(2, 0x3f1d9338, Some((1, 1056500464)), Some((4, 1033288293)))],
    ),
    (
        "exact/q3/s2/k3/plain",
        &[
            (1, 0x3f1f6b22, Some((1, 1057632533)), Some((6, 1032198944))),
            (2, 0x3f1d9338, Some((2, 1056500464)), Some((4, 1033288293))),
            (0, 0x3f0b5947, Some((3, 1053087662)), Some((3, 1033288293))),
        ],
    ),
    (
        "exact/q3/s2/k3/filter",
        &[
            (2, 0x3f1d9338, Some((1, 1056500464)), Some((4, 1033288293))),
            (0, 0x3f0b5947, Some((2, 1053087662)), Some((3, 1033288293))),
            (3, 0x3efe5a0a, Some((3, 1049620056)), Some((1, 1034178065))),
        ],
    ),
    (
        "exact/q3/s2/k3/filter-hint",
        &[
            (2, 0x3f1d9338, Some((1, 1056500464)), Some((4, 1033288293))),
            (0, 0x3f0b5947, Some((2, 1053087662)), Some((3, 1033288293))),
            (3, 0x3efe5a0a, Some((3, 1049620056)), Some((1, 1034178065))),
        ],
    ),
    (
        "exact/q3/s2/k6/plain",
        &[
            (1, 0x3f1f6b22, Some((1, 1057632533)), Some((6, 1032198944))),
            (2, 0x3f1d9338, Some((2, 1056500464)), Some((4, 1033288293))),
            (0, 0x3f0b5947, Some((3, 1053087662)), Some((3, 1033288293))),
            (3, 0x3efe5a0a, Some((4, 1049620056)), Some((1, 1034178065))),
            (4, 0x3efb3c12, Some((5, 1049328226)), Some((2, 1034178065))),
            (5, 0x3ec830a1, Some((6, 1042899126)), Some((5, 1033288293))),
        ],
    ),
    (
        "exact/q3/s2/k6/filter",
        &[
            (2, 0x3f1d9338, Some((1, 1056500464)), Some((4, 1033288293))),
            (0, 0x3f0b5947, Some((2, 1053087662)), Some((3, 1033288293))),
            (3, 0x3efe5a0a, Some((3, 1049620056)), Some((1, 1034178065))),
            (4, 0x3efb3c12, Some((4, 1049328226)), Some((2, 1034178065))),
            (5, 0x3ec830a1, Some((5, 1042899126)), Some((5, 1033288293))),
        ],
    ),
    (
        "exact/q3/s2/k6/filter-hint",
        &[
            (2, 0x3f1d9338, Some((1, 1056500464)), Some((4, 1033288293))),
            (0, 0x3f0b5947, Some((2, 1053087662)), Some((3, 1033288293))),
            (3, 0x3efe5a0a, Some((3, 1049620056)), Some((1, 1034178065))),
            (4, 0x3efb3c12, Some((4, 1049328226)), Some((2, 1034178065))),
            (5, 0x3ec830a1, Some((5, 1042899126)), Some((5, 1033288293))),
        ],
    ),
    (
        "exact/q3/s3/k1/plain",
        &[(3, 0x3d0325c5, Some((4, 1049620056)), Some((1, 1034178065)))],
    ),
    (
        "exact/q3/s3/k1/filter",
        &[(3, 0x3d0429d6, Some((3, 1049620056)), Some((1, 1034178065)))],
    ),
    (
        "exact/q3/s3/k1/filter-hint",
        &[(2, 0x3d0325c5, Some((1, 1056500464)), Some((4, 1033288293)))],
    ),
    (
        "exact/q3/s3/k3/plain",
        &[
            (3, 0x3d0325c5, Some((4, 1049620056)), Some((1, 1034178065))),
            (2, 0x3d021084, Some((2, 1056500464)), Some((4, 1033288293))),
            (0, 0x3d020821, Some((3, 1053087662)), Some((3, 1033288293))),
        ],
    ),
    (
        "exact/q3/s3/k3/filter",
        &[
            (3, 0x3d0429d6, Some((3, 1049620056)), Some((1, 1034178065))),
            (2, 0x3d0325c5, Some((1, 1056500464)), Some((4, 1033288293))),
            (0, 0x3d031494, Some((2, 1053087662)), Some((3, 1033288293))),
        ],
    ),
    (
        "exact/q3/s3/k3/filter-hint",
        &[
            (2, 0x3d0325c5, Some((1, 1056500464)), Some((4, 1033288293))),
            (3, 0x3d0429d6, Some((3, 1049620056)), Some((1, 1034178065))),
            (0, 0x3d031494, Some((2, 1053087662)), Some((3, 1033288293))),
        ],
    ),
    (
        "exact/q3/s3/k6/plain",
        &[
            (3, 0x3d0325c5, Some((4, 1049620056)), Some((1, 1034178065))),
            (2, 0x3d021084, Some((2, 1056500464)), Some((4, 1033288293))),
            (0, 0x3d020821, Some((3, 1053087662)), Some((3, 1033288293))),
            (1, 0x3d013549, Some((1, 1057632533)), Some((6, 1032198944))),
            (4, 0x3d011474, Some((5, 1049328226)), Some((2, 1034178065))),
            (5, 0x3cfa26e8, Some((6, 1042899126)), Some((5, 1033288293))),
        ],
    ),
    (
        "exact/q3/s3/k6/filter",
        &[
            (3, 0x3d0429d6, Some((3, 1049620056)), Some((1, 1034178065))),
            (2, 0x3d0325c5, Some((1, 1056500464)), Some((4, 1033288293))),
            (0, 0x3d031494, Some((2, 1053087662)), Some((3, 1033288293))),
            (4, 0x3d021084, Some((4, 1049328226)), Some((2, 1034178065))),
            (5, 0x3cfc0fc1, Some((5, 1042899126)), Some((5, 1033288293))),
        ],
    ),
    (
        "exact/q3/s3/k6/filter-hint",
        &[
            (2, 0x3d0325c5, Some((1, 1056500464)), Some((4, 1033288293))),
            (3, 0x3d0429d6, Some((3, 1049620056)), Some((1, 1034178065))),
            (0, 0x3d031494, Some((2, 1053087662)), Some((3, 1033288293))),
            (4, 0x3d021084, Some((4, 1049328226)), Some((2, 1034178065))),
            (5, 0x3cfc0fc1, Some((5, 1042899126)), Some((5, 1033288293))),
        ],
    ),
    ("codes/q0/s0/k1/plain", &[(0, 0x3f800000, None, None)]),
    ("codes/q0/s0/k1/filter", &[(0, 0x3f800000, None, None)]),
    ("codes/q0/s0/k1/filter-hint", &[(2, 0x3f800000, None, None)]),
    (
        "codes/q0/s0/k3/plain",
        &[
            (0, 0x3f800000, None, None),
            (1, 0x3f800000, None, None),
            (2, 0x3f800000, None, None),
        ],
    ),
    (
        "codes/q0/s0/k3/filter",
        &[
            (0, 0x3f800000, None, None),
            (2, 0x3f800000, None, None),
            (3, 0x3f3504f4, None, None),
        ],
    ),
    (
        "codes/q0/s0/k3/filter-hint",
        &[
            (2, 0x3f800000, None, None),
            (0, 0x3f800000, None, None),
            (3, 0x3f3504f4, None, None),
        ],
    ),
    (
        "codes/q0/s0/k4/plain",
        &[
            (0, 0x3f800000, None, None),
            (1, 0x3f800000, None, None),
            (2, 0x3f800000, None, None),
            (3, 0x3f3504f4, None, None),
        ],
    ),
    (
        "codes/q0/s0/k4/filter",
        &[
            (0, 0x3f800000, None, None),
            (2, 0x3f800000, None, None),
            (3, 0x3f3504f4, None, None),
        ],
    ),
    (
        "codes/q0/s0/k4/filter-hint",
        &[
            (2, 0x3f800000, None, None),
            (0, 0x3f800000, None, None),
            (3, 0x3f3504f4, None, None),
        ],
    ),
    (
        "codes/q0/s1/k1/plain",
        &[(1, 0x3fbcbbaa, None, Some((1, 1069333418)))],
    ),
    (
        "codes/q0/s1/k1/filter",
        &[(0, 0x3eac88ce, None, Some((1, 1051494606)))],
    ),
    (
        "codes/q0/s1/k1/filter-hint",
        &[(2, 0x3eac88ce, None, Some((2, 1051494606)))],
    ),
    (
        "codes/q0/s1/k3/plain",
        &[
            (1, 0x3fbcbbaa, None, Some((1, 1069333418))),
            (0, 0x3eac88ce, None, Some((2, 1051494606))),
            (2, 0x3eac88ce, None, Some((3, 1051494606))),
        ],
    ),
    (
        "codes/q0/s1/k3/filter",
        &[
            (0, 0x3eac88ce, None, Some((1, 1051494606))),
            (2, 0x3eac88ce, None, Some((2, 1051494606))),
        ],
    ),
    (
        "codes/q0/s1/k3/filter-hint",
        &[
            (2, 0x3eac88ce, None, Some((2, 1051494606))),
            (0, 0x3eac88ce, None, Some((1, 1051494606))),
        ],
    ),
    (
        "codes/q0/s1/k4/plain",
        &[
            (1, 0x3fbcbbaa, None, Some((1, 1069333418))),
            (0, 0x3eac88ce, None, Some((2, 1051494606))),
            (2, 0x3eac88ce, None, Some((3, 1051494606))),
        ],
    ),
    (
        "codes/q0/s1/k4/filter",
        &[
            (0, 0x3eac88ce, None, Some((1, 1051494606))),
            (2, 0x3eac88ce, None, Some((2, 1051494606))),
        ],
    ),
    (
        "codes/q0/s1/k4/filter-hint",
        &[
            (2, 0x3eac88ce, None, Some((2, 1051494606))),
            (0, 0x3eac88ce, None, Some((1, 1051494606))),
        ],
    ),
    (
        "codes/q0/s2/k1/plain",
        &[(1, 0x3f800000, Some((2, 1065353216)), Some((1, 1069333418)))],
    ),
    (
        "codes/q0/s2/k1/filter",
        &[(0, 0x3f800000, Some((1, 1065353216)), Some((1, 1051494606)))],
    ),
    (
        "codes/q0/s2/k1/filter-hint",
        &[(2, 0x3f800000, Some((2, 1065353216)), Some((2, 1051494606)))],
    ),
    (
        "codes/q0/s2/k3/plain",
        &[
            (1, 0x3f800000, Some((2, 1065353216)), Some((1, 1069333418))),
            (0, 0x3f44c089, Some((1, 1065353216)), Some((2, 1051494606))),
            (2, 0x3f44c089, Some((3, 1065353216)), Some((3, 1051494606))),
        ],
    ),
    (
        "codes/q0/s2/k3/filter",
        &[
            (0, 0x3f800000, Some((1, 1065353216)), Some((1, 1051494606))),
            (2, 0x3f800000, Some((2, 1065353216)), Some((2, 1051494606))),
            (3, 0x3efd6d55, Some((3, 1060439284)), None),
        ],
    ),
    (
        "codes/q0/s2/k3/filter-hint",
        &[
            (2, 0x3f800000, Some((2, 1065353216)), Some((2, 1051494606))),
            (0, 0x3f800000, Some((1, 1065353216)), Some((1, 1051494606))),
            (3, 0x3efd6d55, Some((3, 1060439284)), None),
        ],
    ),
    (
        "codes/q0/s2/k4/plain",
        &[
            (1, 0x3f800000, Some((2, 1065353216)), Some((1, 1069333418))),
            (0, 0x3f44c089, Some((1, 1065353216)), Some((2, 1051494606))),
            (2, 0x3f44c089, Some((3, 1065353216)), Some((3, 1051494606))),
            (3, 0x3efd6d55, Some((4, 1060439284)), None),
        ],
    ),
    (
        "codes/q0/s2/k4/filter",
        &[
            (0, 0x3f800000, Some((1, 1065353216)), Some((1, 1051494606))),
            (2, 0x3f800000, Some((2, 1065353216)), Some((2, 1051494606))),
            (3, 0x3efd6d55, Some((3, 1060439284)), None),
        ],
    ),
    (
        "codes/q0/s2/k4/filter-hint",
        &[
            (2, 0x3f800000, Some((2, 1065353216)), Some((2, 1051494606))),
            (0, 0x3f800000, Some((1, 1065353216)), Some((1, 1051494606))),
            (3, 0x3efd6d55, Some((3, 1060439284)), None),
        ],
    ),
    (
        "codes/q0/s3/k1/plain",
        &[(0, 0x3d053649, Some((1, 1065353216)), Some((2, 1051494606)))],
    ),
    (
        "codes/q0/s3/k1/filter",
        &[(0, 0x3d064b8a, Some((1, 1065353216)), Some((1, 1051494606)))],
    ),
    (
        "codes/q0/s3/k1/filter-hint",
        &[(2, 0x3d042108, Some((2, 1065353216)), Some((2, 1051494606)))],
    ),
    (
        "codes/q0/s3/k3/plain",
        &[
            (0, 0x3d053649, Some((1, 1065353216)), Some((2, 1051494606))),
            (1, 0x3d053649, Some((2, 1065353216)), Some((1, 1069333418))),
            (2, 0x3d020821, Some((3, 1065353216)), Some((3, 1051494606))),
        ],
    ),
    (
        "codes/q0/s3/k3/filter",
        &[
            (0, 0x3d064b8a, Some((1, 1065353216)), Some((1, 1051494606))),
            (2, 0x3d042108, Some((2, 1065353216)), Some((2, 1051494606))),
            (3, 0x3c820821, Some((3, 1060439284)), None),
        ],
    ),
    (
        "codes/q0/s3/k3/filter-hint",
        &[
            (2, 0x3d042108, Some((2, 1065353216)), Some((2, 1051494606))),
            (0, 0x3d064b8a, Some((1, 1065353216)), Some((1, 1051494606))),
            (3, 0x3c820821, Some((3, 1060439284)), None),
        ],
    ),
    (
        "codes/q0/s3/k4/plain",
        &[
            (0, 0x3d053649, Some((1, 1065353216)), Some((2, 1051494606))),
            (1, 0x3d053649, Some((2, 1065353216)), Some((1, 1069333418))),
            (2, 0x3d020821, Some((3, 1065353216)), Some((3, 1051494606))),
            (3, 0x3c800000, Some((4, 1060439284)), None),
        ],
    ),
    (
        "codes/q0/s3/k4/filter",
        &[
            (0, 0x3d064b8a, Some((1, 1065353216)), Some((1, 1051494606))),
            (2, 0x3d042108, Some((2, 1065353216)), Some((2, 1051494606))),
            (3, 0x3c820821, Some((3, 1060439284)), None),
        ],
    ),
    (
        "codes/q0/s3/k4/filter-hint",
        &[
            (2, 0x3d042108, Some((2, 1065353216)), Some((2, 1051494606))),
            (0, 0x3d064b8a, Some((1, 1065353216)), Some((1, 1051494606))),
            (3, 0x3c820821, Some((3, 1060439284)), None),
        ],
    ),
    ("codes/q1/s0/k1/plain", &[(0, 0x00000000, None, None)]),
    ("codes/q1/s0/k1/filter", &[(0, 0x00000000, None, None)]),
    ("codes/q1/s0/k1/filter-hint", &[(2, 0x00000000, None, None)]),
    (
        "codes/q1/s0/k3/plain",
        &[
            (0, 0x00000000, None, None),
            (1, 0x00000000, None, None),
            (2, 0x00000000, None, None),
        ],
    ),
    (
        "codes/q1/s0/k3/filter",
        &[
            (0, 0x00000000, None, None),
            (2, 0x00000000, None, None),
            (3, 0x00000000, None, None),
        ],
    ),
    (
        "codes/q1/s0/k3/filter-hint",
        &[
            (2, 0x00000000, None, None),
            (0, 0x00000000, None, None),
            (3, 0x00000000, None, None),
        ],
    ),
    (
        "codes/q1/s0/k4/plain",
        &[
            (0, 0x00000000, None, None),
            (1, 0x00000000, None, None),
            (2, 0x00000000, None, None),
            (3, 0x00000000, None, None),
        ],
    ),
    (
        "codes/q1/s0/k4/filter",
        &[
            (0, 0x00000000, None, None),
            (2, 0x00000000, None, None),
            (3, 0x00000000, None, None),
        ],
    ),
    (
        "codes/q1/s0/k4/filter-hint",
        &[
            (2, 0x00000000, None, None),
            (0, 0x00000000, None, None),
            (3, 0x00000000, None, None),
        ],
    ),
    (
        "codes/q1/s1/k1/plain",
        &[(1, 0x3f919976, None, Some((1, 1066506614)))],
    ),
    ("codes/q1/s1/k1/filter", &[]),
    ("codes/q1/s1/k1/filter-hint", &[]),
    (
        "codes/q1/s1/k3/plain",
        &[(1, 0x3f919976, None, Some((1, 1066506614)))],
    ),
    ("codes/q1/s1/k3/filter", &[]),
    ("codes/q1/s1/k3/filter-hint", &[]),
    (
        "codes/q1/s1/k4/plain",
        &[(1, 0x3f919976, None, Some((1, 1066506614)))],
    ),
    ("codes/q1/s1/k4/filter", &[]),
    ("codes/q1/s1/k4/filter-hint", &[]),
    (
        "codes/q1/s2/k1/plain",
        &[(1, 0x3e99999a, None, Some((1, 1066506614)))],
    ),
    ("codes/q1/s2/k1/filter", &[]),
    ("codes/q1/s2/k1/filter-hint", &[]),
    (
        "codes/q1/s2/k3/plain",
        &[(1, 0x3e99999a, None, Some((1, 1066506614)))],
    ),
    ("codes/q1/s2/k3/filter", &[]),
    ("codes/q1/s2/k3/filter-hint", &[]),
    (
        "codes/q1/s2/k4/plain",
        &[(1, 0x3e99999a, None, Some((1, 1066506614)))],
    ),
    ("codes/q1/s2/k4/filter", &[]),
    ("codes/q1/s2/k4/filter-hint", &[]),
    (
        "codes/q1/s3/k1/plain",
        &[(1, 0x3c864b8a, None, Some((1, 1066506614)))],
    ),
    ("codes/q1/s3/k1/filter", &[]),
    ("codes/q1/s3/k1/filter-hint", &[]),
    (
        "codes/q1/s3/k3/plain",
        &[(1, 0x3c864b8a, None, Some((1, 1066506614)))],
    ),
    ("codes/q1/s3/k3/filter", &[]),
    ("codes/q1/s3/k3/filter-hint", &[]),
    (
        "codes/q1/s3/k4/plain",
        &[(1, 0x3c864b8a, None, Some((1, 1066506614)))],
    ),
    ("codes/q1/s3/k4/filter", &[]),
    ("codes/q1/s3/k4/filter-hint", &[]),
    ("codes/q2/s0/k1/plain", &[(3, 0x3f3504f4, None, None)]),
    ("codes/q2/s0/k1/filter", &[(3, 0x3f3504f4, None, None)]),
    ("codes/q2/s0/k1/filter-hint", &[(2, 0x00000000, None, None)]),
    (
        "codes/q2/s0/k3/plain",
        &[
            (3, 0x3f3504f4, None, None),
            (0, 0x00000000, None, None),
            (1, 0x00000000, None, None),
        ],
    ),
    (
        "codes/q2/s0/k3/filter",
        &[
            (3, 0x3f3504f4, None, None),
            (0, 0x00000000, None, None),
            (2, 0x00000000, None, None),
        ],
    ),
    (
        "codes/q2/s0/k3/filter-hint",
        &[
            (2, 0x00000000, None, None),
            (3, 0x3f3504f4, None, None),
            (0, 0x00000000, None, None),
        ],
    ),
    (
        "codes/q2/s0/k4/plain",
        &[
            (3, 0x3f3504f4, None, None),
            (0, 0x00000000, None, None),
            (1, 0x00000000, None, None),
            (2, 0x00000000, None, None),
        ],
    ),
    (
        "codes/q2/s0/k4/filter",
        &[
            (3, 0x3f3504f4, None, None),
            (0, 0x00000000, None, None),
            (2, 0x00000000, None, None),
        ],
    ),
    (
        "codes/q2/s0/k4/filter-hint",
        &[
            (2, 0x00000000, None, None),
            (3, 0x3f3504f4, None, None),
            (0, 0x00000000, None, None),
        ],
    ),
    ("codes/q2/s1/k1/plain", &[]),
    ("codes/q2/s1/k1/filter", &[]),
    ("codes/q2/s1/k1/filter-hint", &[]),
    ("codes/q2/s1/k3/plain", &[]),
    ("codes/q2/s1/k3/filter", &[]),
    ("codes/q2/s1/k3/filter-hint", &[]),
    ("codes/q2/s1/k4/plain", &[]),
    ("codes/q2/s1/k4/filter", &[]),
    ("codes/q2/s1/k4/filter-hint", &[]),
    (
        "codes/q2/s2/k1/plain",
        &[(3, 0x3efd6d55, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s2/k1/filter",
        &[(3, 0x3efd6d55, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s2/k1/filter-hint",
        &[(3, 0x3efd6d55, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s2/k3/plain",
        &[(3, 0x3efd6d55, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s2/k3/filter",
        &[(3, 0x3efd6d55, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s2/k3/filter-hint",
        &[(3, 0x3efd6d55, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s2/k4/plain",
        &[(3, 0x3efd6d55, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s2/k4/filter",
        &[(3, 0x3efd6d55, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s2/k4/filter-hint",
        &[(3, 0x3efd6d55, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s3/k1/plain",
        &[(3, 0x3c864b8a, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s3/k1/filter",
        &[(3, 0x3c864b8a, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s3/k1/filter-hint",
        &[(3, 0x3c864b8a, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s3/k3/plain",
        &[(3, 0x3c864b8a, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s3/k3/filter",
        &[(3, 0x3c864b8a, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s3/k3/filter-hint",
        &[(3, 0x3c864b8a, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s3/k4/plain",
        &[(3, 0x3c864b8a, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s3/k4/filter",
        &[(3, 0x3c864b8a, Some((1, 1060439284)), None)],
    ),
    (
        "codes/q2/s3/k4/filter-hint",
        &[(3, 0x3c864b8a, Some((1, 1060439284)), None)],
    ),
];
