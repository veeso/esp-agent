//! Opens a model and turns text into vectors. Re-exports [`esp-agent-model`](esp_agent_model).
//!
//! This module is always available, and every other module builds on it. Firmware embeds its
//! own model with [`model!`], pairs it with an [`Embedder`], and gets one vector per text.
//!
//! # Embedding a model
//!
//! The library ships no model. [`model!`] takes a folder that holds `tokenizer.json` (a
//! WordPiece tokenizer with the `##` continuation prefix) and `model.safetensors` (one `f32`
//! matrix with a row for every token). A relative path is resolved against the crate that
//! calls the macro, which is the firmware. The macro validates the folder while the firmware
//! compiles, and its result can initialize a `static`. Call it once per model: the same
//! firmware can embed several.
//!
//! The table stays in flash, where it is read in place. The default [`Encoding`] keeps its
//! `f32` weights. With the `int8` feature, `model!("model", encoding = "int8-row")` stores
//! one-byte weights with a scale per row, and the `f16` feature enables the `"f16"` encoding.
//! The model is part of the app image, so the application partition must be large enough for
//! both the firmware and its model. [`Model::from_bytes`] loads a packed image from elsewhere,
//! such as a flash partition of its own, and reports a [`ModelError`] when the image is
//! invalid.
//!
//! # Embedding text
//!
//! An [`Embedder`] pairs a [`Model`] with an [`EmbedderConfig`]. [`Embedder::new`] uses the
//! default settings, and [`Embedder::with_config`] takes your own. Both are `const fn`, so an
//! embedder can sit in a `static`, and [`Embedder::config_mut`] changes its settings at run
//! time:
//!
//! ```rust,ignore
//! use esp_agent::{Embedder, EmbedderConfig, Model, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//!
//! let mut config = EmbedderConfig::default();
//! config.max_length = 128;
//! let embedder = Embedder::with_config(USEM, config);
//! let vector = embedder.embed("Replace the pump bearing when vibration rises above 7 millimeters per second.");
//! ```
//!
//! The embedder also gives scratch buffers, tokenization, and pooling, and
//! [`Embedder::similarity`] compares two texts. Pass it to the constructor of a component, such
//! as `Corpus::new(embedder)`, to build on the same model.
//!
//! [`cosine_similarity`] compares two vectors, and [`normalize`] scales one to unit length.
//! A [`WordPieceTokenizer`] gives the [`Encoding`] of a text, which is its token IDs, for
//! firmware that needs the tokens themselves.
//!
//! # Reusing buffers
//!
//! The one-call methods allocate fresh buffers on every call. A firmware loop can keep a
//! [`Scratch`] and an output vector alive instead. Once the scratch is warm,
//! [`WordPieceTokenizer::encode_with`] and [`Embedder::embed_with`] reuse its buffers and
//! allocate only if it needs to grow:
//!
//! ```rust,ignore
//! use esp_agent::model::Scratch;
//! use esp_agent::{Embedder, Model, model};
//!
//! static USEM: Model = model!("model", encoding = "int8-row");
//!
//! let embedder = Embedder::new(USEM);
//! let mut scratch = Scratch::new();
//! let mut vector = vec![0f32; embedder.dim()];
//! loop {
//!     embedder.embed_with(&next_text(), &mut scratch, &mut vector);
//! }
//! ```

#[doc(inline)]
pub use esp_agent_model::{
    Embedder, EmbedderConfig, Encoding, Model, ModelError, Scratch, WordPieceTokenizer,
    cosine_similarity, model, normalize,
};
