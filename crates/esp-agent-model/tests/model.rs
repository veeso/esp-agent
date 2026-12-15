//! Checks that firmware can embed several models from their own folders.

use esp_agent_model::{Embedder, Model, Scratch, model};

static TINY_2D: Model = model!("tests/fixtures/tiny-2d");
static TINY_3D: Model = model!("tests/fixtures/tiny-3d");

#[test]
fn models_report_their_shape() {
    assert_eq!((TINY_2D.dim(), TINY_2D.vocab_size()), (2, 5));
    assert_eq!((TINY_3D.dim(), TINY_3D.vocab_size()), (3, 2));
}

#[test]
fn model_tokenizer_uses_its_own_unknown_id_and_word_limit() {
    let tokenizer = Embedder::new(TINY_2D).tokenizer();
    assert_eq!(tokenizer.encode_with_unk("hello hotdog"), [1, 4]);
    assert_eq!(tokenizer.encode("hello hotdog"), [1]);
}

#[test]
fn two_models_embed_side_by_side() {
    assert_eq!(Embedder::new(TINY_2D).embed("hello"), [1.0, 0.0]);
    assert_eq!(Embedder::new(TINY_3D).embed("hello"), [0.0, 0.0, 1.0]);
}

#[test]
fn macro_uses_builtin_names_when_the_caller_shadows_them() {
    #[expect(unused_imports, reason = "the imports exercise macro hygiene")]
    use core::{compile_error as include_bytes, marker::Copy as Sized, primitive::bool as u8};

    let model = model!("tests/fixtures/tiny-2d");
    assert_eq!(model.dim(), 2);
}

#[test]
fn embed_scratch_matches_embed() {
    let embedder = Embedder::new(TINY_2D);
    let mut scratch = Scratch::new();
    assert_eq!(
        embedder.embed_scratch("hello world", &mut scratch),
        embedder.embed("hello world").as_slice()
    );
}

#[cfg(all(feature = "f16", feature = "int8"))]
#[test]
fn embedded_and_packed_quantized_models_embed_identically() {
    use esp_agent_model::Encoding;
    use esp_agent_pack::Encoding as Packed;

    static ROW: Model = model!("tests/fixtures/tiny-3d", encoding = "int8-row");
    static HALF: Model = model!("tests/fixtures/tiny-3d", encoding = "f16");

    for (embedded, encoding, packed) in [
        (ROW, Encoding::Int8PerRow, Packed::Int8PerRow),
        (HALF, Encoding::F16, Packed::F16),
    ] {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tiny-3d");
        let image = esp_agent_pack::pack_with(folder.as_ref(), packed).unwrap();
        let loaded = Model::from_bytes(image.leak()).unwrap();
        assert_eq!(
            (embedded.encoding(), loaded.encoding()),
            (encoding, encoding)
        );
        assert_eq!(embedded.fingerprint(), loaded.fingerprint(), "{encoding}");
        for text in ["", "hello", "hello unknown hello"] {
            assert_eq!(
                Embedder::new(embedded).embed(text),
                Embedder::new(loaded).embed(text),
                "{encoding}: {text:?}"
            );
        }
    }
}

#[test]
fn packed_and_embedded_models_share_their_fingerprint() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tiny-2d");
    let loaded = Model::from_bytes(esp_agent_pack::pack(folder.as_ref()).unwrap().leak()).unwrap();
    assert_eq!(loaded.fingerprint(), TINY_2D.fingerprint());
}

#[cfg(feature = "int8")]
#[test]
fn int8_table_fingerprint_is_stable() {
    // Persisted prototypes must keep matching this model across builds.
    const EXPECTED: u64 = 0x1889_690e_496c_4a52;
    let embedded = model!("tests/fixtures/tiny-3d", encoding = "int8-table");
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tiny-3d");
    let image =
        esp_agent_pack::pack_with(folder.as_ref(), esp_agent_pack::Encoding::Int8PerTable).unwrap();
    let loaded = Model::from_bytes(image.leak()).unwrap();

    assert_eq!(embedded.fingerprint(), EXPECTED, "embedded model");
    assert_eq!(loaded.fingerprint(), EXPECTED, "packed model");
}

#[test]
fn same_as_tells_models_apart() {
    assert!(TINY_2D.same_as(&TINY_2D));
    assert!(!TINY_2D.same_as(&TINY_3D));
}

#[test]
fn similarity_compares_two_texts_for_either_normalization() {
    for normalize in [true, false] {
        let mut embedder = Embedder::new(TINY_2D);
        embedder.config_mut().normalize = normalize;
        for (a, b, expected) in [
            ("fox", "fox", 1.0),
            ("hello", "fox", core::f32::consts::FRAC_1_SQRT_2),
            ("hello", "world", 0.0),
            ("hotdog", "hello", 0.0),
            ("", "", 0.0),
        ] {
            let actual = embedder.similarity(a, b);
            assert!(
                (actual - expected).abs() < 1e-6,
                "{a:?} and {b:?} scored {actual}, expected {expected} (normalize: {normalize})"
            );
        }
    }
}
