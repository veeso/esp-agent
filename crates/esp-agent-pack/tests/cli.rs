//! Runs the `esp-agent-pack` command against the tiny test model.

use std::fs;
use std::path::Path;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_esp-agent-pack");
const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../esp-agent-model/tests/fixtures/tiny-2d"
);

#[test]
fn packs_a_model_folder_into_the_output_file() {
    let out = tempfile::tempdir().unwrap();
    let output = out.path().join("model.bin");
    let status = Command::new(BIN)
        .arg(FIXTURE)
        .arg(&output)
        .status()
        .unwrap();
    assert!(status.success());
    let image = fs::read(&output).unwrap();
    assert_eq!(image, esp_agent_pack::pack(Path::new(FIXTURE)).unwrap());
    assert_eq!(image[8..12], [3, 0, 0, 0]);
    assert_eq!(image[36..44], [0; 8]);
}

#[test]
fn encoding_selects_how_the_table_is_stored() {
    let out = tempfile::tempdir().unwrap();
    let output = out.path().join("model.bin");
    let status = Command::new(BIN)
        .args(["--encoding", "int8-row", FIXTURE])
        .arg(&output)
        .status()
        .unwrap();
    assert!(status.success());
    let image = fs::read(&output).unwrap();
    assert_eq!(image[8..12], [3, 0, 0, 0]);
    assert_eq!(image[36..44], [2, 0, 0, 0, 2, 0, 0, 0]);

    let rejected = out.path().join("rejected.bin");
    let result = Command::new(BIN)
        .args(["--encoding", "int4", FIXTURE])
        .arg(&rejected)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("unknown encoding \"int4\""));
    assert!(!rejected.exists());
}

#[test]
fn prints_usage_and_exits_2_without_arguments() {
    let result = Command::new(BIN).output().unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains(
        "Usage: esp-agent-pack [--encoding <f32|f16|int8-table|int8-row>] <MODEL_DIR> <OUTPUT>"
    ));
}

#[test]
fn reports_a_folder_that_is_not_a_model_and_exits_1() {
    let empty = tempfile::tempdir().unwrap();
    let output = empty.path().join("model.bin");
    let result = Command::new(BIN)
        .arg(empty.path())
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("tokenizer.json"));
    assert!(!output.exists());
}

#[test]
fn help_prints_usage_on_stdout_and_exits_successfully() {
    let result = Command::new(BIN).arg("--help").output().unwrap();
    assert!(result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains(
        "Usage: esp-agent-pack [--encoding <f32|f16|int8-table|int8-row>] <MODEL_DIR> <OUTPUT>"
    ));
}

#[test]
fn write_failure_reports_the_output_path_and_exits_1() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("missing/model.bin");
    let result = Command::new(BIN)
        .arg(FIXTURE)
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains(output.to_str().unwrap()));
}
