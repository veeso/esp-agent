//! Splits documents into traceable, token-bounded passages that firmware can index. Re-exports
//! `esp-agent-chunker`.

#[doc(inline)]
pub use esp_agent_chunker::{ChunkConfig, ChunkError, Chunker, Metadata, Passage, Section};
