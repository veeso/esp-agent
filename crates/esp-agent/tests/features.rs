//! Checks which layers each feature set of the facade compiles and exposes.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

const MODEL: &str = r#"
pub use esp_agent::model::{
    Embedder, EmbedderConfig, Encoding, Model, ModelError, Scratch, WordPieceTokenizer,
    cosine_similarity, model, normalize,
};
pub fn embed(model: Model, text: &str) -> Vec<f32> { Embedder::new(model).embed(text) }
pub use esp_agent::{Agent, EmbedderConfig as RootConfig, Model as RootModel};
pub const fn agent(model: RootModel) -> Agent { Agent::new(model) }
pub const fn custom(model: RootModel, config: RootConfig) -> Agent { Agent::with_config(model, config) }
pub fn agent_traits(agent: Agent) -> impl Copy + core::fmt::Debug { agent }
pub fn agent_embed(agent: &Agent, text: &str) -> Vec<f32> { agent.embed(text) }
pub fn agent_similarity(agent: &Agent, a: &str, b: &str) -> f32 { agent.similarity(a, b) }
"#;

const RANKING: &str = r#"
pub use esp_agent::ranking::{FusionConfig, Predicate, Query, QueryParts, Ranking, SearchError, SearchStrategy, Unset};
pub fn query(text: &str) -> Query<'_, u16> { Query::new(text).with_ranking(Ranking::hybrid(0.7)) }
pub fn root_query(text: &str) -> esp_agent::Query<'_, u16> { esp_agent::Query::new(text).with_ranking(esp_agent::Ranking::lexical()) }
"#;

const SEARCH: &str = r#"
pub use esp_agent::search::{Corpus, Hit, Index, TextHit};
pub fn store(model: Model) -> Corpus<u32> { Corpus::new(Embedder::new(model)) }
pub fn best(corpus: &Corpus<u32>, query: &str) -> usize { corpus.search(esp_agent::ranking::Query::new(query), 1).unwrap().len() }
pub fn factory_corpus(agent: &Agent) -> Corpus<u32> { agent.corpus() }
"#;

const TURNS: &str = r#"
pub use esp_agent::turns::{
    ActionSpec, ActiveVocabulary, Command, CommandHandler, Conversation, ConversationBuilder,
    NamedActions, RuntimeVocabulary, TargetSelector, TurnCommands, TurnHandler, TurnOutcome,
    Vocabulary, VocabularyError, VocabularyLimits, target, targets, vocabulary,
};
#[derive(Clone, Debug, PartialEq, Eq, TurnCommands)]
pub enum Action { #[command("turn on {target}")] TurnOn }
pub fn conversation(model: Model) -> Conversation<Action, u8> { Conversation::new(Embedder::new(model)) }
pub fn factory_conversation(agent: &Agent) -> Conversation<Action, u8> { agent.conversation() }
pub fn factory_memory(agent: &Agent) -> Conversation<Action, u8> { agent.conversation_builder().context(4).build() }
"#;

const ENTITY_RESOLUTION: &str = r#"
pub use esp_agent::entity_resolution::{
    CatalogError, Entity, EntityCatalog, EntityResolver, Resolution, ResolveError, ResolvePolicy,
    ResolveScope, ResolverError, ResolverLimits, TargetCatalog, TargetLookup, TargetMatch,
    UnresolvedReason,
};
pub fn factory_resolver(agent: &Agent) -> Result<EntityResolver<u8, ()>, ResolverError<u8>> {
    agent.entity_resolver(EntityCatalog::new())
}
"#;

const CHUNKER: &str = r#"
pub use esp_agent::chunker::{ChunkConfig, ChunkError, Chunker, Metadata, Passage, Section};
pub fn passages(embedder: &Embedder, text: &str) -> usize {
    let config = ChunkConfig::Recursive {
        min_tokens: 0,
        max_tokens: 8,
        overlap_tokens: 0,
        separators: &["\n"],
    };
    Chunker::new(embedder, config).unwrap().split(1, text).unwrap().len()
}
pub fn factory_chunker<'cfg>(agent: &Agent, config: ChunkConfig<'cfg>) -> Result<Chunker<'cfg>, ChunkError> { agent.chunker(config) }
"#;

const CLASSIFIER: &str = r#"
pub use esp_agent::classifier::{
    ClassifierError, ClassifierLimits, Evidence, MatchDecision, MatchPolicy,
    PolicyError, SemanticClassifier, UnknownReason,
};
pub fn route(embedder: &Embedder, query: &str) -> Vec<esp_agent::classifier::RankedLabel<u8>> {
    let mut classifier = SemanticClassifier::new(embedder);
    classifier.add_examples(1, &["motor noise"]).unwrap();
    classifier.classify(esp_agent::ranking::Query::new(query), 1).unwrap()
}
pub fn decide(embedder: &Embedder, query: &str) -> Result<MatchDecision<u8>, PolicyError> {
    let mut classifier = SemanticClassifier::new(embedder);
    classifier.add_examples(1, &["motor noise"]).unwrap();
    classifier.decide(esp_agent::ranking::Query::new(query), &MatchPolicy::default())
}
pub fn factory_classifier(agent: &Agent) -> SemanticClassifier<u8> { agent.classifier() }
"#;

const EVIDENCE: &str = r#"
// The classifier has its own `Evidence`, so the evidence items live in a module.
pub mod evidence_layer {
    use super::*;
    pub use esp_agent::evidence::{
        ContextCues, Evidence, EvidenceError, EvidenceExtractor, EvidenceLimits, EvidencePolicy,
        EvidenceSpan, ExtractorLimits, Omitted, SpanContext,
    };
    pub fn factory_evidence(agent: &Agent) -> EvidenceExtractor { agent.evidence_extractor() }
}
"#;

const MINIMAL: &str = ", default-features = false";
const DEFAULT: &str = "";
const RANKING_ONLY: &str = r#", default-features = false, features = ["ranking"]"#;
const TURNS_ONLY: &str = r#", default-features = false, features = ["turns"]"#;
const ENTITY_RESOLUTION_ONLY: &str =
    r#", default-features = false, features = ["entity-resolution"]"#;
const CLASSIFIER_ONLY: &str = r#", default-features = false, features = ["classifier"]"#;
const SEARCH_AND_TURNS: &str = r#", features = ["turns"]"#;
const EVIDENCE_ONLY: &str = r#", default-features = false, features = ["evidence"]"#;
const CHUNKER_ONLY: &str = r#", default-features = false, features = ["chunker"]"#;
const ALL_FEATURES: &str =
    r#", features = ["chunker", "classifier", "evidence", "f16", "int8", "turns"]"#;

/// One feature set of the facade and the crates it must and must not compile.
struct Case {
    name: &'static str,
    attributes: &'static str,
    sources: &'static [&'static str],
    present: &'static [&'static str],
    absent: &'static [&'static str],
}

const CASES: [Case; 10] = [
    Case {
        name: "minimal",
        attributes: MINIMAL,
        sources: &[MODEL],
        present: &["esp-agent-model"],
        absent: &[
            "esp-agent-evidence",
            "esp-agent-entity-resolution",
            "esp-agent-ranking",
            "esp-agent-chunker",
            "esp-agent-classifier",
            "esp-agent-retrieval",
            "esp-agent-turns",
            "esp-agent-patterns",
            "esp-agent-pack",
        ],
    },
    Case {
        name: "default",
        attributes: DEFAULT,
        sources: &[MODEL, RANKING, SEARCH],
        present: &[
            "esp-agent-model",
            "esp-agent-ranking",
            "esp-agent-retrieval",
        ],
        absent: &[
            "esp-agent-evidence",
            "esp-agent-entity-resolution",
            "esp-agent-chunker",
            "esp-agent-classifier",
            "esp-agent-turns",
            "esp-agent-patterns",
            "esp-agent-pack",
        ],
    },
    Case {
        name: "ranking-only",
        attributes: RANKING_ONLY,
        sources: &[MODEL, RANKING],
        present: &["esp-agent-model", "esp-agent-ranking"],
        absent: &[
            "esp-agent-evidence",
            "esp-agent-entity-resolution",
            "esp-agent-chunker",
            "esp-agent-classifier",
            "esp-agent-retrieval",
            "esp-agent-turns",
            "esp-agent-patterns",
            "esp-agent-pack",
        ],
    },
    Case {
        name: "turns-only",
        attributes: TURNS_ONLY,
        sources: &[MODEL, RANKING, ENTITY_RESOLUTION, TURNS],
        present: &[
            "esp-agent-entity-resolution",
            "esp-agent-model",
            "esp-agent-ranking",
            "esp-agent-turns",
            "esp-agent-patterns",
        ],
        absent: &[
            "esp-agent-evidence",
            "esp-agent-chunker",
            "esp-agent-classifier",
            "esp-agent-retrieval",
            "esp-agent-pack",
        ],
    },
    Case {
        name: "entity-resolution-only",
        attributes: ENTITY_RESOLUTION_ONLY,
        sources: &[MODEL, RANKING, ENTITY_RESOLUTION],
        present: &[
            "esp-agent-model",
            "esp-agent-ranking",
            "esp-agent-entity-resolution",
        ],
        absent: &[
            "esp-agent-evidence",
            "esp-agent-chunker",
            "esp-agent-classifier",
            "esp-agent-retrieval",
            "esp-agent-turns",
            "esp-agent-patterns",
            "esp-agent-pack",
        ],
    },
    Case {
        name: "classifier-only",
        attributes: CLASSIFIER_ONLY,
        sources: &[MODEL, RANKING, CLASSIFIER],
        present: &[
            "esp-agent-model",
            "esp-agent-ranking",
            "esp-agent-classifier",
        ],
        absent: &[
            "esp-agent-evidence",
            "esp-agent-entity-resolution",
            "esp-agent-chunker",
            "esp-agent-retrieval",
            "esp-agent-turns",
            "esp-agent-patterns",
            "esp-agent-pack",
        ],
    },
    Case {
        name: "chunker-only",
        attributes: CHUNKER_ONLY,
        sources: &[MODEL, CHUNKER],
        present: &["esp-agent-model", "esp-agent-chunker"],
        absent: &[
            "esp-agent-evidence",
            "esp-agent-entity-resolution",
            "esp-agent-ranking",
            "esp-agent-classifier",
            "esp-agent-retrieval",
            "esp-agent-turns",
            "esp-agent-patterns",
            "esp-agent-pack",
        ],
    },
    Case {
        name: "evidence-only",
        attributes: EVIDENCE_ONLY,
        sources: &[MODEL, RANKING, SEARCH, EVIDENCE],
        present: &[
            "esp-agent-evidence",
            "esp-agent-model",
            "esp-agent-ranking",
            "esp-agent-retrieval",
        ],
        absent: &[
            "esp-agent-entity-resolution",
            "esp-agent-chunker",
            "esp-agent-classifier",
            "esp-agent-turns",
            "esp-agent-patterns",
            "esp-agent-pack",
        ],
    },
    Case {
        name: "search-and-turns",
        attributes: SEARCH_AND_TURNS,
        sources: &[MODEL, RANKING, SEARCH, ENTITY_RESOLUTION, TURNS],
        present: &[
            "esp-agent-entity-resolution",
            "esp-agent-model",
            "esp-agent-ranking",
            "esp-agent-retrieval",
            "esp-agent-turns",
        ],
        absent: &[
            "esp-agent-evidence",
            "esp-agent-chunker",
            "esp-agent-classifier",
            "esp-agent-pack",
        ],
    },
    Case {
        name: "all-features",
        attributes: ALL_FEATURES,
        sources: &[
            MODEL,
            RANKING,
            SEARCH,
            ENTITY_RESOLUTION,
            TURNS,
            CLASSIFIER,
            CHUNKER,
            EVIDENCE,
        ],
        present: &[
            "esp-agent-entity-resolution",
            "esp-agent-model",
            "esp-agent-ranking",
            "esp-agent-chunker",
            "esp-agent-retrieval",
            "esp-agent-turns",
            "esp-agent-classifier",
            "esp-agent-evidence",
        ],
        absent: &["esp-agent-pack"],
    },
];

#[test]
fn feature_sets_compile_only_their_layers() {
    let suite = tempfile::tempdir().unwrap();
    // Keep consumer sources isolated while reusing their dependency builds.
    let target = suite.path().join("target");
    for case in &CASES {
        let root = suite.path().join(case.name);
        write_consumer(&root, case.attributes, &case.sources.concat());
        let output = check(&root, &target, false);
        assert!(
            output.status.success(),
            "{name}: the consumer must compile\n{stdout}\n{stderr}",
            name = case.name,
            stdout = String::from_utf8_lossy(&output.stdout),
            stderr = String::from_utf8_lossy(&output.stderr),
        );
        let dependencies = tree(&root);
        for krate in case.present {
            assert!(
                dependencies.contains(*krate),
                "{name}: {krate} must be a dependency\n{dependencies:?}",
                name = case.name,
            );
        }
        for krate in case.absent {
            assert!(
                !dependencies.contains(*krate),
                "{name}: {krate} must not be a dependency\n{dependencies:?}",
                name = case.name,
            );
        }
    }
    suite.close().expect("remove feature test directory");
}

#[test]
fn root_vocabulary_initializes_a_static_agent() {
    let suite = tempfile::tempdir().unwrap();
    let target = suite.path().join("target");
    let root = suite.path().join("static-agent");
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../esp-agent-model/tests/fixtures/tiny-2d");
    // `use esp_agent::model` imports both the module and the macro.
    let source = format!(
        "#![no_std]
         use esp_agent::{{Agent, Model, model}};
         static MODEL: Model = model!({fixture:?});
         pub static AGENT: Agent = Agent::new(MODEL);
         pub static EMBEDDER: model::Embedder = *Agent::new(model!({fixture:?})).embedder();"
    );
    write_consumer(&root, MINIMAL, &source);
    let output = check(&root, &target, false);
    assert!(
        output.status.success(),
        "{stderr}",
        stderr = String::from_utf8_lossy(&output.stderr)
    );
    suite.close().expect("remove feature test directory");
}

#[test]
fn modules_are_absent_without_their_feature() {
    let suite = tempfile::tempdir().unwrap();
    let target = suite.path().join("target");
    let cases: [(&str, [(&str, &str); 2]); 2] = [
        ("search", [("minimal", MINIMAL), ("turns-only", TURNS_ONLY)]),
        (
            "entity_resolution",
            [("default", DEFAULT), ("classifier-only", CLASSIFIER_ONLY)],
        ),
    ];
    for (module, sets) in cases {
        for (name, attributes) in sets {
            let root = suite.path().join(format!("{module}-{name}"));
            write_consumer(
                &root,
                attributes,
                &format!("pub use esp_agent::{module};\n"),
            );
            let output = check(&root, &target, true);
            let stdout = String::from_utf8(output.stdout).unwrap();
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                !output.status.success(),
                "{name}: the {module} module must not resolve\n{stdout}\n{stderr}"
            );
            let expected = format!("unresolved import `esp_agent::{module}`");
            let unresolved = stdout
                .lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .filter_map(|event| event.get("message").cloned())
                .any(|diagnostic| {
                    diagnostic["level"] == "error" && diagnostic["message"] == expected.as_str()
                });
            assert!(
                unresolved,
                "{name}: missing the unresolved import error for the {module} module\n{stdout}\n{stderr}"
            );
        }
    }
    suite.close().expect("remove feature test directory");
}

/// Every factory method with a call that needs no argument types.
const FACTORY_METHODS: [(&str, &str); 7] = [
    ("chunker", "agent.chunker(());"),
    ("classifier", "agent.classifier::<u8>();"),
    ("conversation", "agent.conversation::<u8, u8>();"),
    ("conversation_builder", "agent.conversation_builder();"),
    ("corpus", "agent.corpus::<u8>();"),
    ("entity_resolver", "agent.entity_resolver::<u8, ()>(());"),
    ("evidence_extractor", "agent.evidence_extractor();"),
];

#[test]
fn unselected_capabilities_leave_the_factory_and_the_root() {
    let suite = tempfile::tempdir().unwrap();
    let target = suite.path().join("target");
    // Each feature set with the factory methods it must not have, and whether it has ranking.
    let cases: [(&str, &str, &[&str], bool); 7] = [
        (
            "minimal",
            MINIMAL,
            &[
                "chunker",
                "classifier",
                "conversation",
                "conversation_builder",
                "corpus",
                "entity_resolver",
                "evidence_extractor",
            ],
            false,
        ),
        (
            "default",
            DEFAULT,
            &[
                "chunker",
                "classifier",
                "conversation",
                "conversation_builder",
                "entity_resolver",
                "evidence_extractor",
            ],
            true,
        ),
        (
            "ranking-only",
            RANKING_ONLY,
            &[
                "chunker",
                "classifier",
                "conversation",
                "conversation_builder",
                "corpus",
                "entity_resolver",
                "evidence_extractor",
            ],
            true,
        ),
        (
            "turns-only",
            TURNS_ONLY,
            &["chunker", "classifier", "corpus", "evidence_extractor"],
            true,
        ),
        (
            "entity-resolution-only",
            ENTITY_RESOLUTION_ONLY,
            &[
                "chunker",
                "classifier",
                "conversation",
                "conversation_builder",
                "corpus",
                "evidence_extractor",
            ],
            true,
        ),
        (
            "classifier-only",
            CLASSIFIER_ONLY,
            &[
                "chunker",
                "conversation",
                "conversation_builder",
                "corpus",
                "entity_resolver",
                "evidence_extractor",
            ],
            true,
        ),
        (
            "chunker-only",
            CHUNKER_ONLY,
            &[
                "classifier",
                "conversation",
                "conversation_builder",
                "corpus",
                "entity_resolver",
                "evidence_extractor",
            ],
            false,
        ),
    ];
    for (name, attributes, missing, ranking) in cases {
        let root = suite.path().join(name);
        let mut source = String::new();
        if !ranking {
            source.push_str("pub use esp_agent::Query;\npub use esp_agent::Ranking;\n");
        }
        source.push_str("pub fn probe(agent: &esp_agent::Agent) {\n");
        for (method, call) in FACTORY_METHODS {
            if missing.contains(&method) {
                source.push_str(call);
            }
        }
        source.push_str("}\n");
        write_consumer(&root, attributes, &source);
        let output = check(&root, &target, true);
        assert!(
            !output.status.success(),
            "{name}: the probe must not compile"
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        let errors: Vec<String> = stdout
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|event| event["message"]["level"] == "error")
            .filter_map(|event| event["message"]["message"].as_str().map(str::to_owned))
            .collect();
        for method in missing {
            let expected = format!("no method named `{method}` found");
            assert!(
                errors.iter().any(|error| error.starts_with(&expected)),
                "{name}: missing {expected}\n{errors:?}"
            );
        }
        if !ranking {
            for item in ["Query", "Ranking"] {
                let expected = format!("unresolved import `esp_agent::{item}`");
                assert!(
                    errors.contains(&expected),
                    "{name}: missing {expected}\n{errors:?}"
                );
            }
        }
    }
    suite.close().expect("remove feature test directory");
}

#[test]
fn function_local_models_require_their_encoding_feature() {
    let suite = tempfile::tempdir().unwrap();
    let target = suite.path().join("target");
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../esp-agent-model/tests/fixtures/tiny-2d");
    for (encoding, feature) in [("f16", "f16"), ("int8-table", "int8"), ("int8-row", "int8")] {
        let root = suite.path().join(encoding);
        let source = format!(
            r#"use esp_agent::model::{{Model, model}};
               pub fn load() -> Model {{ model!({fixture:?}, encoding = "{encoding}") }}"#
        );
        write_consumer(&root, MINIMAL, &source);
        let output = check(&root, &target, true);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let expected = format!("enable the `{feature}` feature of esp-agent-model");
        let missing_feature = stdout
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .any(|event| {
                let diagnostic = &event["message"];
                diagnostic["code"]["code"] == "E0080"
                    && diagnostic["message"]
                        .as_str()
                        .is_some_and(|message| message.contains(&expected))
            });
        assert!(
            !output.status.success() && missing_feature,
            "{encoding}: expected {expected}\n{stdout}\n{stderr}"
        );
    }
}

#[test]
fn single_encoding_features_enable_only_the_selected_decoder() {
    let suite = tempfile::tempdir().unwrap();
    let target = suite.path().join("target");
    for (feature, f16, int8) in [("f16", true, false), ("int8", false, true)] {
        let root = suite.path().join(feature);
        let attributes = format!(r#", default-features = false, features = ["{feature}"]"#);
        let source = format!(
            "use esp_agent::model::Encoding;
             const _: () = assert!(Encoding::F16.is_enabled() == {f16});
             const _: () = assert!(Encoding::Int8PerRow.is_enabled() == {int8});
             const _: () = assert!(Encoding::Int8PerTable.is_enabled() == {int8});"
        );
        write_consumer(&root, &attributes, &source);
        let output = check(&root, &target, false);
        assert!(
            output.status.success(),
            "{feature}: {stderr}",
            stderr = String::from_utf8_lossy(&output.stderr)
        );
    }
    suite.close().expect("remove feature test directory");
}

#[test]
fn specialized_items_stay_in_their_modules() {
    const ROOT_ITEMS: &[&str] = &[
        "ActionSpec",
        "ActiveVocabulary",
        "CandidateFamily",
        "CatalogError",
        "ChunkConfig",
        "ChunkError",
        "Chunker",
        "ClassifierError",
        "ClassifierLimits",
        "Command",
        "CommandCandidate",
        "CommandHandler",
        "Component",
        "Conversation",
        "ConversationBuilder",
        "Corpus",
        "Embedder",
        "Encoding",
        "Entity",
        "EntityCatalog",
        "EntityResolver",
        "Evidence",
        "EvidenceExtractor",
        "EvidenceSpan",
        "FusionConfig",
        "Hit",
        "HybridIndex",
        "Index",
        "LexicalConfig",
        "LexicalIndex",
        "LexicalScratch",
        "MatchDecision",
        "MatchPolicy",
        "Metadata",
        "ModelError",
        "NamedActions",
        "Passage",
        "PolicyError",
        "Predicate",
        "QueryParts",
        "RankedLabel",
        "Resolution",
        "ResolveError",
        "ResolvePolicy",
        "ResolveScope",
        "ResolverError",
        "ResolverLimits",
        "RuntimeVocabulary",
        "Scratch",
        "SearchError",
        "SearchStrategy",
        "Section",
        "SemanticClassifier",
        "TargetCatalog",
        "TargetLookup",
        "TargetMatch",
        "TargetSelector",
        "TextHit",
        "TurnCommands",
        "TurnHandler",
        "TurnOutcome",
        "TurnQuery",
        "UnknownReason",
        "UnresolvedReason",
        "Unset",
        "Vocabulary",
        "VocabularyError",
        "VocabularyLimits",
        "WordPieceTokenizer",
        "_private",
        "cosine_similarity",
        "normalize",
    ];
    const ROOT_MACROS: &[&str] = &["target", "targets", "vocabulary"];
    let suite = tempfile::tempdir().unwrap();
    let target = suite.path().join("target");
    let root = suite.path().join("root-items");
    let mut source = String::new();
    for item in ROOT_ITEMS {
        source.push_str(&format!("pub use esp_agent::{item};\n"));
    }
    source.push_str("pub fn probe() {\n");
    for name in ROOT_MACROS {
        source.push_str(&format!("esp_agent::{name}!();\n"));
    }
    source.push_str("}\n");
    write_consumer(&root, ALL_FEATURES, &source);
    let output = check(&root, &target, true);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "root items must not resolve\n{stdout}\n{stderr}"
    );
    let errors: Vec<String> = stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|event| event.get("message").cloned())
        .filter(|diagnostic| diagnostic["level"] == "error")
        .filter_map(|diagnostic| diagnostic["message"].as_str().map(str::to_owned))
        .collect();
    for item in ROOT_ITEMS {
        let expected = format!("unresolved import `esp_agent::{item}`");
        assert!(errors.contains(&expected), "missing {expected}\n{errors:?}");
    }
    for name in ROOT_MACROS {
        let expected = format!("cannot find `{name}` in `esp_agent`");
        assert!(errors.contains(&expected), "missing {expected}\n{errors:?}");
    }
    suite.close().expect("remove feature test directory");
}

/// Writes a library crate at `root` that depends on the facade with `attributes`.
fn write_consumer(root: &Path, attributes: &str, source: &str) {
    let library_path = serde_json::to_string(env!("CARGO_MANIFEST_DIR")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        format!(
            "[package]\nname = \"feature-test\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
             [dependencies]\nesp-agent = {{ path = {library_path}{attributes} }}\n"
        ),
    )
    .unwrap();
    fs::write(root.join("src/lib.rs"), source).unwrap();
}

/// Runs `cargo check` on the consumer at `root`, with JSON diagnostics when `json` is set.
fn check(root: &Path, target: &Path, json: bool) -> Output {
    let mut command = Command::new(env!("CARGO"));
    command
        .current_dir(root)
        .args([
            "check",
            "--offline",
            "--target",
            "host-tuple",
            "--target-dir",
        ])
        .arg(target);
    if json {
        command.arg("--message-format=json");
    }
    command.output().unwrap()
}

/// Returns the names of the crates the consumer at `root` links at run time.
///
/// `no-proc-macro` leaves out the build-time subtree of the procedural macros, where
/// the `std` model compiler lives.
fn tree(root: &Path) -> BTreeSet<String> {
    let output = Command::new(env!("CARGO"))
        .current_dir(root)
        .args([
            "tree",
            "--offline",
            "--prefix",
            "none",
            "--edges",
            "normal,no-proc-macro",
            "--format",
            "{p}",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "cargo tree failed in {root}\n{stdout}\n{stderr}",
        root = root.display(),
        stderr = String::from_utf8_lossy(&output.stderr),
    );
    stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}
