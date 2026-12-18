//! Packs documents into a read-only corpus artifact for `esp-agent` firmware.
//!
//! [`pack_corpus`] runs on the build machine. It splits each document into passages with the
//! chunker of [`esp-agent-chunker`](https://docs.rs/esp-agent-chunker), embeds every passage
//! with the model of a model folder, builds the optional lexical index, and writes one
//! versioned artifact. Firmware includes the bytes in flash and loads them with
//! `PackedCorpus::from_bytes` of
//! [`esp-agent-retrieval`](https://docs.rs/esp-agent-retrieval), so the chip never chunks,
//! embeds, or indexes a passage. The `pack_corpus!` macro of `esp-agent` calls this crate while
//! the firmware compiles.
//!
//! # Packing documents
//!
//! A [`SourceDocument`] is a name and a text. The name is the source information that the
//! corpus keeps for the document, such as its path. The identifier of a document is its
//! position in the slice, passages never cross documents, and a document with an empty
//! text keeps its place without passages. A build script packs the documents and writes
//! the artifact next to the other generated files:
//!
//! ```rust,ignore
//! use std::path::Path;
//!
//! use esp_agent_corpus_packer::{CorpusPackerConfig, SourceDocument, pack_corpus};
//!
//! let manual = std::fs::read_to_string("manual.md")?;
//! let documents = [SourceDocument { name: "manual.md", text: &manual }];
//! let bytes = pack_corpus(Path::new("model"), &documents, &CorpusPackerConfig::default())?;
//! std::fs::write(Path::new(&std::env::var("OUT_DIR")?).join("manual.espcorpus"), bytes)?;
//! ```
//!
//! # Settings
//!
//! [`CorpusPackerConfig`] has four settings, and its default fits most manuals:
//!
//! | field      | default                                                              |
//! | ---------- | -------------------------------------------------------------------- |
//! | `encoding` | `Encoding::F32`, the storage of the model table while packing        |
//! | `embedder` | `EmbedderConfig::default()`                                          |
//! | `chunker`  | [`DEFAULT_CHUNKER`](CorpusPackerConfig::DEFAULT_CHUNKER)             |
//! | `lexical`  | `Some(LexicalConfig::default())`, so lexical and hybrid searches work |
//!
//! [`DEFAULT_CHUNKER`](CorpusPackerConfig::DEFAULT_CHUNKER) is the recursive strategy with
//! a preferred minimum of 32 tokens, a maximum of 128 tokens, up to 16 overlap tokens,
//! and the separators `"\n\n"`, `"\n"`, and `" "`. The artifact records the model
//! fingerprint and the embedder settings, so firmware must embed with the same model
//! encoding and settings to load it.
#![doc(html_logo_url = "https://esp-agent.veeso.dev/logo-200.png")]

mod artifact;
mod config;
mod pack;

#[doc(hidden)]
pub use artifact::reseal;
pub use artifact::{HEADER_LEN, MAGIC, VERSION};
pub use config::{CorpusPackerConfig, SourceDocument};
pub use esp_agent_pack::Encoding;
pub use pack::{CorpusPackError, pack_corpus};
