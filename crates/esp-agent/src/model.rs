//! Opens a model and turns text into vectors. Re-exports `esp-agent-model`.

#[doc(inline)]
pub use esp_agent_model::{
    Embedder, EmbedderConfig, Encoding, Model, ModelError, Scratch, WordPieceTokenizer,
    cosine_similarity, model, normalize,
};
