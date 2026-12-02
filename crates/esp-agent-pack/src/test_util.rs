//! Builds small model folders for the tests of this crate and of the macros.

use std::fs;

use serde_json::{Value, json};
use tempfile::TempDir;

/// Writes a model folder into the temporary directory and returns it.
#[must_use]
pub fn write_model(name: &str, tokenizer: Value, header: Value, data: &[u8]) -> TempDir {
    let dir = tempfile::Builder::new()
        .prefix(name)
        .tempdir()
        .expect("the temporary folder can be created");
    fs::write(dir.path().join("tokenizer.json"), tokenizer.to_string())
        .expect("tokenizer.json can be written");
    let header = header.to_string().into_bytes();
    let mut file = u64::try_from(header.len())
        .expect("the header length fits in u64")
        .to_le_bytes()
        .to_vec();
    file.extend_from_slice(&header);
    file.extend_from_slice(data);
    fs::write(dir.path().join("model.safetensors"), file)
        .expect("model.safetensors can be written");
    dir
}

/// Returns a tokenizer, a safetensors header, and table data that compile.
#[must_use]
pub fn valid() -> (Value, Value, Vec<u8>) {
    let tokenizer = json!({
        "model": {
            "type": "WordPiece",
            "unk_token": "[UNK]",
            "continuing_subword_prefix": "##",
            "vocab": {"[UNK]": 0, "hi": 1},
        }
    });
    let header = json!({
        "embeddings": {"dtype": "F32", "shape": [2, 2], "data_offsets": [0, 16]}
    });
    (tokenizer, header, vec![0; 16])
}
