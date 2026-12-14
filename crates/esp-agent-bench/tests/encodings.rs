//! Checks every table encoding against the µSEM host fixtures, and at width 128 against
//! potion-base-4M. `just download_bench_models` fetches the files.

use std::fs;
use std::path::PathBuf;

use esp_agent::classifier::{ClassifierError, SemanticClassifier};
use esp_agent::model::{Embedder, Encoding as ModelEncoding, Model};
use esp_agent::search::{Agent, AgentError, Knowledge};
use esp_agent_bench::corpus::CORPUS;
use esp_agent_pack::{Encoding, HEADER_LEN, pack, pack_with};
use serde_json::Value;

/// The largest difference the published tolerance allows between a vector component and
/// its host reference.
const TOLERANCE: f32 = 1e-5;

/// Embedding width of the pinned Potion 4M source weights.
const POTION_4M_WIDTH: usize = 128;

/// Every low-precision variant, the folder with its `f32` weights, and its encoding.
const CASES: &[(&str, &str, &str)] = &[
    ("d64-f16", "reference", "f16"),
    ("d64-int8-table", "reference", "int8-table"),
    ("d64-int8-row", "reference", "int8-row"),
    ("d32-f16", "d32-f32", "f16"),
    ("d32-int8-table", "d32-f32", "int8-table"),
    ("d32-int8-row", "d32-f32", "int8-row"),
    ("d16-f16", "d16-f32", "f16"),
    ("d16-int8-table", "d16-f32", "int8-table"),
    ("d16-int8-row", "d16-f32", "int8-row"),
];

/// The `f32` variants with host references, packed here from their weights.
const F32_VARIANTS: &[&str] = &["d32-f32", "d16-f32"];

fn models() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/common/models")
}

fn lab(folder: &str) -> PathBuf {
    models().join("usem-lab").join(folder)
}

#[test]
fn packing_reproduces_the_usem_images() {
    for (variant, source, encoding) in CASES {
        let ours = pack_with(&lab(source), encoding.parse().unwrap()).unwrap();
        let theirs = fs::read(lab(variant).join("packed.bin")).unwrap();
        // The published images are format v2 with a 64-byte header. Everything after the
        // header, and the header fields that hold no offsets, must match.
        assert!(ours[HEADER_LEN..] == theirs[64..], "{variant}");
        for range in [12..28, 32..44, 48..52, 56..60] {
            assert!(ours[range.clone()] == theirs[range], "{variant}");
        }
    }
}

#[test]
fn usem_images_embed_their_reference_vectors() {
    let packed = CASES.iter().map(|(variant, source, encoding)| {
        let image = pack_with(&lab(source), encoding.parse().unwrap()).unwrap();
        (variant, *encoding, image)
    });
    let f32s = F32_VARIANTS
        .iter()
        .map(|variant| (variant, "f32", pack(&lab(variant)).unwrap()));
    for (variant, encoding, image) in packed.chain(f32s) {
        let model = Model::from_bytes(image.leak()).unwrap();
        assert_eq!(model.encoding().to_string(), encoding, "{variant}");
        let worst = check_reference(model, &lab(variant).join("reference.json"));
        println!("{variant}: max abs difference {worst:e}");
        assert!(worst <= TOLERANCE, "{variant}: {worst}");
    }
}

#[test]
fn released_usem_models_pack_to_their_published_images() {
    let common = models().join("..");
    for folder in [common.join("model"), models().join("usem-1m-en")] {
        let name = folder.display();
        let image = pack_with(&folder, Encoding::Int8PerRow).unwrap();
        assert!(
            image == fs::read(folder.join("packed.bin")).unwrap(),
            "{name}"
        );
        let model = Model::from_bytes(image.leak()).unwrap();
        let worst = check_reference(model, &folder.join("reference.json"));
        assert!(worst <= TOLERANCE, "{name}: {worst}");
    }
}

/// Compares the token ids of every reference text, and returns the largest difference
/// between a vector component and its reference.
fn check_reference(model: Model, path: &std::path::Path) -> f32 {
    let reference: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let embedder = Embedder::new(model);
    let texts = reference["texts"].as_array().unwrap();
    assert!(!texts.is_empty());
    let mut worst = 0.0_f32;
    for entry in texts {
        let text = entry["text"].as_str().unwrap();
        let ids: Vec<u32> = serde_json::from_value(entry["ids_with_unk"].clone()).unwrap();
        assert_eq!(embedder.tokenizer().encode_with_unk(text), ids, "{text:?}");
        let expected: Vec<f32> = serde_json::from_value(entry["vector"].clone()).unwrap();
        worst = worst.max(largest_difference(&embedder.embed(text), &expected));
    }
    worst
}

fn largest_difference(vector: &[f32], expected: &[f32]) -> f32 {
    assert_eq!(vector.len(), expected.len());
    let differences = vector.iter().zip(expected).map(|(a, b)| (a - b).abs());
    // A NaN component must fail the comparison instead of being skipped by `max`.
    differences.fold(0.0, |worst, difference| {
        if difference.is_nan() {
            f32::INFINITY
        } else {
            worst.max(difference)
        }
    })
}

fn shapes(folder: &str) -> PathBuf {
    models().join("usem-shapes").join(folder)
}

/// Two models with the same vocabulary size and width, before and after training.
fn equal_width_models() -> [Model; 2] {
    [
        "v8k-d64-copied-start-int8-row",
        "v8k-d64-copied-trained-int8-row",
    ]
    .map(|folder| {
        let image = pack_with(&shapes(folder), Encoding::Int8PerRow).unwrap();
        Model::from_bytes(image.leak()).unwrap()
    })
}

#[test]
fn equal_width_index_of_another_model_is_refused() {
    let [old, new] = equal_width_models();
    assert_eq!((old.dim(), old.vocab_size()), (new.dim(), new.vocab_size()));
    let mut index = Knowledge::with_capacity(Embedder::new(old), CORPUS.len());
    index.extend(CORPUS.map(|text| (text, ())));
    assert!(Agent::new(old, &index).is_ok());
    assert_eq!(
        Agent::new(new, &index).err(),
        Some(AgentError::ModelMismatch)
    );
}

#[test]
fn equal_width_prototype_of_another_model_is_refused() {
    let [old, new] = equal_width_models();
    assert_ne!(old.fingerprint(), new.fingerprint());
    let text = CORPUS[0];
    let old_embedder = Embedder::new(old);
    let stale = old_embedder.embed(text);
    let embedder = Embedder::new(new);
    // ANCHOR: save_prototype
    let saved_prototype = (embedder.model().fingerprint(), embedder.embed(text));
    // ANCHOR_END: save_prototype
    assert_ne!(stale, saved_prototype.1);
    let mut classifier = SemanticClassifier::new(&embedder);

    // A prototype made by the current model still works.
    // ANCHOR: restore_prototype
    let (saved_fingerprint, vector) = saved_prototype;
    let result = classifier.add_prototype("greeting", saved_fingerprint, &vector);
    // ANCHOR_END: restore_prototype
    assert_eq!(result, Ok(()));

    // The models refuse each other's prototypes, regardless of fingerprint ordering.
    assert_eq!(
        classifier.add_prototype("stale", old.fingerprint(), &stale),
        Err(ClassifierError::ModelMismatch)
    );
    let mut old_classifier = SemanticClassifier::new(&old_embedder);
    assert_eq!(
        old_classifier.add_prototype("greeting", saved_fingerprint, &vector),
        Err(ClassifierError::ModelMismatch)
    );
}

#[test]
fn width_128_round_trips_every_encoding() {
    let folder = models().join("potion-base-4M");
    let source = fs::read(folder.join("model.safetensors")).unwrap();
    let header_len = u64::from_le_bytes(*source.first_chunk::<8>().unwrap());
    let table_start = 8 + usize::try_from(header_len).unwrap();
    // The pinned source has one f32 tensor immediately after the safetensors header.
    let (rows, remainder) = source[table_start..].as_chunks::<{ POTION_4M_WIDTH * 4 }>();
    assert!(remainder.is_empty());
    let weights: Vec<[f32; POTION_4M_WIDTH]> = rows
        .iter()
        .map(|row| core::array::from_fn(|i| f32::from_le_bytes(row.as_chunks::<4>().0[i])))
        .collect();
    let table_scale = reference_scale(weights.as_flattened());

    for (encoding, expected_encoding) in [
        (Encoding::F32, ModelEncoding::F32),
        (Encoding::F16, ModelEncoding::F16),
        (Encoding::Int8PerTable, ModelEncoding::Int8PerTable),
        (Encoding::Int8PerRow, ModelEncoding::Int8PerRow),
    ] {
        let image: &'static [u8] = pack_with(&folder, encoding).unwrap().leak();
        let model = Model::from_bytes(image).unwrap();
        assert_eq!(model.dim(), POTION_4M_WIDTH);
        assert_eq!(model.vocab_size(), weights.len());
        assert_eq!(model.encoding(), expected_encoding);
        let embedder = Embedder::new(model);
        let mut worst = 0.0_f32;
        for text in CORPUS {
            let ids = embedder.tokenizer().encode(text);
            let expected = reference_vector(&weights, encoding, table_scale, &ids);
            worst = worst.max(largest_difference(&embedder.embed(text), &expected));
        }
        println!("potion-base-4M {encoding:?}: max abs difference {worst:e}");
        assert!(worst <= TOLERANCE, "{encoding:?}: {worst}");
    }
}

/// Computes the symmetric quantization scale from the original weights.
fn reference_scale(weights: &[f32]) -> f32 {
    weights
        .iter()
        .copied()
        .map(f32::abs)
        .reduce(f32::max)
        .unwrap()
        / 127.0
}

/// Quantizes the source rows independently and computes their normalized mean in `f64`.
fn reference_vector(
    weights: &[[f32; POTION_4M_WIDTH]],
    encoding: Encoding,
    table_scale: f32,
    ids: &[u32],
) -> [f32; POTION_4M_WIDTH] {
    let mut sum = [0.0; POTION_4M_WIDTH];
    for &id in ids {
        let row = &weights[id as usize];
        let scale = if encoding == Encoding::Int8PerRow {
            reference_scale(row)
        } else {
            table_scale
        };
        let decoded = row.map(|weight| match encoding {
            Encoding::F32 => f64::from(weight),
            Encoding::F16 => half::f16::from_f32(weight).to_f64(),
            Encoding::Int8PerTable | Encoding::Int8PerRow if scale != 0.0 => {
                let code = (weight / scale).round_ties_even().clamp(-127.0, 127.0);
                f64::from(code) * f64::from(scale)
            }
            Encoding::Int8PerTable | Encoding::Int8PerRow => 0.0,
        });
        sum.iter_mut()
            .zip(decoded)
            .for_each(|(sum, value)| *sum += value);
    }
    let mean = sum.map(|value| value / ids.len() as f64);
    let norm = mean.iter().map(|value| value * value).sum::<f64>().sqrt();
    mean.map(|value| (value / norm) as f32)
}
