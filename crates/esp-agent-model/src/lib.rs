//! Static embedding models for `esp-agent` on bare-metal ESP32 chips.
//!
//! The crate opens a static (Model2Vec-style) embedding model and turns text into vectors
//! on the chip. It is the bottom layer of
//! [`esp-agent`](https://docs.rs/esp-agent): the search and conversation crates build on
//! it. It is based on [`static-models-bm`](https://github.com/qdrant-labs/static-models-bm)
//! by [AstraBert](https://github.com/AstraBert).
//!
//! The crate is chip-agnostic: it depends on no HAL and sets up no linker configuration.
//! The firmware that uses it keeps ownership of the chip setup and must provide a global
//! allocator (for example with `esp-alloc`).
//!
//! # Embedding a model
//!
//! The crate ships no model. The firmware embeds its own with [`model!`], which takes a
//! folder that holds `tokenizer.json` (a WordPiece tokenizer with the `##` continuation
//! prefix) and `model.safetensors` (one `f32` matrix with a row for every token). A
//! relative path is resolved against the crate that calls the macro, which is the firmware.
//! The macro validates the folder while the firmware compiles, and its result can
//! initialize a `static`. Call it once per model: the same firmware can embed several.
//!
//! The table is included as-is and stays in flash, where it is read in place. The
//! vocabulary is compiled into a sorted binary blob that is also read in place.
//! [`model!`] embeds the model in the app image, so the application partition must be
//! large enough to hold every model: potion-2M takes about 7.2 MiB. [`Model::from_bytes`]
//! loads a packed image from elsewhere, such as a flash partition of its own, as the
//! [guide](https://esp-agent.veeso.dev/partitions.html) explains.
//!
//! # Embedding text
//!
//! An [`Embedder`] pairs a [`Model`] with an [`EmbedderConfig`] that can change at run
//! time:
//!
//! ```rust,ignore
//! use esp_agent_model::{Embedder, Model, model};
//!
//! static POTION: Model = model!("model");
//!
//! let mut embedder = Embedder::new(POTION);
//! embedder.config_mut().max_length = 128;
//! let vector = embedder.embed("Replace the pump bearing when vibration rises above 7 millimeters per second.");
//! ```
//!
//! # Reusing buffers
//!
//! The one-call methods allocate fresh buffers on every call. A firmware loop can keep a
//! [`Scratch`] alive instead. Once it is warm, [`WordPieceTokenizer::encode_with`],
//! [`Embedder::embed_with`], and [`Embedder::embed_scratch`] allocate only if a buffer
//! needs to grow:
//!
//! ```rust,ignore
//! use esp_agent_model::Scratch;
//!
//! let mut scratch = Scratch::new();
//! loop {
//!     let vector = embedder.embed_scratch(&next_line(), &mut scratch);
//! }
//! ```
#![no_std]
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

extern crate alloc;

mod embedder;
mod model;
mod scratch;
mod tokenizer;

#[doc(inline)]
pub use embedder::{Embedder, EmbedderConfig, cosine_similarity};
#[doc(inline)]
pub use model::{Model, ModelError};
#[doc(inline)]
pub use scratch::Scratch;
#[doc(inline)]
pub use tokenizer::{WordPieceTokenizer, normalize};

#[cfg(test)]
mod test_util;

/// Embeds a WordPiece model folder in the firmware and evaluates to a `Model`.
///
/// The argument is a string literal naming a folder that holds two files:
///
/// * `tokenizer.json`: a Hugging Face WordPiece tokenizer whose continuing
///   subword prefix is `##`. Each vocabulary token must fit in 255 UTF-8 bytes.
///   The run-time tokenizer always lowercases, strips accents, and splits on
///   whitespace and punctuation like BERT, regardless of the normalizer and pre-tokenizer
///   declared in the JSON.
/// * `model.safetensors`: one matrix of finite `f32` weights with a row for every vocabulary id.
///
/// A relative path is resolved against the `CARGO_MANIFEST_DIR` of the crate
/// that calls the macro, which is the firmware crate and not `esp-agent-model`.
/// The folder is validated while the firmware compiles, and every problem is a
/// compile error that points at the string literal.
///
/// The expansion is a constant expression, so it can initialize a `static`.
/// The table stays in flash and is read in place.
///
/// ```rust,ignore
/// use esp_agent::model::{Model, model};
/// // With a direct esp-agent-model dependency, use this import instead:
/// // use esp_agent_model::{Model, model};
///
/// static POTION: Model = model!("model");
/// ```
#[macro_export]
macro_rules! model {
    ($($input:tt)*) => {{
        use $crate::_private::RawModel;
        $crate::_private::model($crate::_private::compile_model!($($input)*))
    }};
}

/// Support items for [`model!`]. Not part of the public API.
#[doc(hidden)]
pub mod _private {
    pub use esp_agent_model_macros::compile_model;

    /// The pieces of a compiled model folder, as laid out by `model!`.
    #[derive(Debug)]
    pub struct RawModel {
        /// The whole `model.safetensors` file, 4-byte aligned.
        pub file: &'static [u8],
        /// Byte offset of the table inside `file`.
        pub tensor_start: usize,
        /// Byte offset one past the end of the table inside `file`.
        pub tensor_end: usize,
        /// The sorted vocabulary blob.
        pub vocab: &'static [u8],
        /// Rows of the table.
        pub vocab_size: usize,
        /// Columns of the table.
        pub dim: usize,
        /// Id of the unknown token.
        pub unk_id: u32,
        /// Words longer than this many chars become the unknown token.
        pub max_chars_per_word: usize,
    }

    /// Builds a [`Model`](crate::Model) from the pieces `model!` compiled.
    ///
    /// # Panics
    ///
    /// Panics if the table's byte range is reversed or extends beyond the file,
    /// or if the table does not hold `vocab_size * dim` `f32` values.
    #[must_use]
    pub const fn model(raw: RawModel) -> crate::Model {
        crate::Model::from_raw(raw)
    }
}
