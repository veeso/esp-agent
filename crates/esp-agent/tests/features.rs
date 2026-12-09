//! Checks which layers each feature set of the facade compiles and exposes.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

const MODEL: &str = r#"
use esp_agent::{Embedder, Model};
pub use esp_agent::model;
pub fn embed(model: Model, text: &str) -> Vec<f32> { Embedder::new(model).embed(text) }
"#;

const SEARCH: &str = r#"
use esp_agent::{Agent, Knowledge};
pub fn store(model: Model) -> Knowledge<u32> { Knowledge::new(Embedder::new(model)) }
pub fn best(agent: &Agent<'_, u32>, query: &str) -> usize { agent.search(query, 1).len() }
"#;

const TURNS: &str = r#"
use esp_agent::{Conversation, TurnCommands};
#[derive(Clone, Debug, PartialEq, Eq, TurnCommands)]
pub enum Action { #[command("turn on {target}")] TurnOn }
pub fn conversation(model: Model) -> Conversation<Action> { Conversation::new(Embedder::new(model)) }
"#;

const CLASSIFIER: &str = r#"
use esp_agent::{ClassifiedResult, SemanticClassifier};
pub fn route(embedder: &Embedder, query: &str) -> Vec<ClassifiedResult<u8>> {
    let mut classifier = SemanticClassifier::new(embedder);
    classifier.add_examples(1, &["motor noise"]).unwrap();
    classifier.classify(query, 1)
}
"#;

const MINIMAL: &str = ", default-features = false";
const DEFAULT: &str = "";
const TURNS_ONLY: &str = r#", default-features = false, features = ["turns"]"#;
const CLASSIFIER_ONLY: &str = r#", default-features = false, features = ["classifier"]"#;
const SEARCH_AND_TURNS: &str = r#", features = ["turns"]"#;
const ALL_FEATURES: &str = r#", features = ["classifier", "turns"]"#;

/// One feature set of the facade and the crates it must and must not compile.
struct Case {
    name: &'static str,
    attributes: &'static str,
    sources: &'static [&'static str],
    present: &'static [&'static str],
    absent: &'static [&'static str],
}

const CASES: [Case; 6] = [
    Case {
        name: "minimal",
        attributes: MINIMAL,
        sources: &[MODEL],
        present: &["esp-agent-model"],
        absent: &[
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
        sources: &[MODEL, SEARCH],
        present: &["esp-agent-model", "esp-agent-retrieval"],
        absent: &[
            "esp-agent-classifier",
            "esp-agent-turns",
            "esp-agent-patterns",
            "esp-agent-pack",
        ],
    },
    Case {
        name: "turns-only",
        attributes: TURNS_ONLY,
        sources: &[MODEL, TURNS],
        present: &["esp-agent-model", "esp-agent-turns", "esp-agent-patterns"],
        absent: &[
            "esp-agent-classifier",
            "esp-agent-retrieval",
            "esp-agent-pack",
        ],
    },
    Case {
        name: "classifier-only",
        attributes: CLASSIFIER_ONLY,
        sources: &[MODEL, CLASSIFIER],
        present: &["esp-agent-model", "esp-agent-classifier"],
        absent: &[
            "esp-agent-retrieval",
            "esp-agent-turns",
            "esp-agent-patterns",
            "esp-agent-pack",
        ],
    },
    Case {
        name: "search-and-turns",
        attributes: SEARCH_AND_TURNS,
        sources: &[MODEL, SEARCH, TURNS],
        present: &["esp-agent-model", "esp-agent-retrieval", "esp-agent-turns"],
        absent: &["esp-agent-classifier", "esp-agent-pack"],
    },
    Case {
        name: "all-features",
        attributes: ALL_FEATURES,
        sources: &[MODEL, SEARCH, TURNS, CLASSIFIER],
        present: &[
            "esp-agent-model",
            "esp-agent-retrieval",
            "esp-agent-turns",
            "esp-agent-classifier",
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
fn search_items_are_absent_without_the_search_feature() {
    let suite = tempfile::tempdir().unwrap();
    let target = suite.path().join("target");
    for (name, attributes) in [("minimal", MINIMAL), ("turns-only", TURNS_ONLY)] {
        let root = suite.path().join(name);
        write_consumer(
            &root,
            attributes,
            "pub use esp_agent::{Agent, Knowledge};\n",
        );
        let output = check(&root, &target, true);
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success(),
            "{name}: search items must not resolve\n{stdout}\n{stderr}"
        );
        let unresolved = stdout
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter_map(|event| event.get("message").cloned())
            .any(|diagnostic| {
                diagnostic["level"] == "error"
                    && diagnostic["message"].as_str().is_some_and(|message| {
                        message.contains("esp_agent::Agent")
                            && message.contains("esp_agent::Knowledge")
                    })
            });
        assert!(
            unresolved,
            "{name}: missing the unresolved import error for Agent and Knowledge\n{stdout}\n{stderr}"
        );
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
