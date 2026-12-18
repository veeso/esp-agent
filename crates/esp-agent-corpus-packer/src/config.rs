//! The settings and the documents of a packing run.

use esp_agent_chunker::ChunkConfig;
use esp_agent_model::EmbedderConfig;
use esp_agent_pack::Encoding;
use esp_agent_ranking::LexicalConfig;

/// How [`pack_corpus`](crate::pack_corpus) chunks, embeds, and indexes documents.
///
/// The default stores the model as `f32`, embeds with [`EmbedderConfig::default`], splits
/// with [`DEFAULT_CHUNKER`](Self::DEFAULT_CHUNKER), and keeps a lexical index with
/// [`LexicalConfig::default`]. The firmware must embed with the same model encoding and
/// [`EmbedderConfig`] to load the artifact.
#[derive(Debug, Clone, Copy)]
pub struct CorpusPackerConfig<'a> {
    /// How the embedding table of the model is stored while the passages are embedded.
    pub encoding: Encoding,
    /// The truncation and normalization of the embedder that computes the passage vectors.
    pub embedder: EmbedderConfig,
    /// The strategy and the limits that split each document into passages.
    pub chunker: ChunkConfig<'a>,
    /// The lexical index to store next to the vectors, or `None` for a corpus that only
    /// answers semantic queries.
    pub lexical: Option<LexicalConfig>,
}

impl CorpusPackerConfig<'static> {
    /// The recursive strategy with a preferred minimum of 32 tokens, a maximum of 128 tokens,
    /// up to 16 overlap tokens, and the separators `"\n\n"`, `"\n"`, and `" "`.
    pub const DEFAULT_CHUNKER: ChunkConfig<'static> = ChunkConfig::Recursive {
        min_tokens: 32,
        max_tokens: 128,
        overlap_tokens: 16,
        separators: &["\n\n", "\n", " "],
    };
}

impl Default for CorpusPackerConfig<'_> {
    fn default() -> Self {
        Self {
            encoding: Encoding::F32,
            embedder: EmbedderConfig::default(),
            chunker: CorpusPackerConfig::DEFAULT_CHUNKER,
            lexical: Some(LexicalConfig::default()),
        }
    }
}

/// A document to pack: its name and its text.
///
/// The name is the source information that the corpus keeps with the document, such as the
/// path it was read from. The identifier of a document is its position in the slice given to
/// [`pack_corpus`](crate::pack_corpus).
#[derive(Debug, Clone, Copy)]
pub struct SourceDocument<'a> {
    /// The source information to keep with the document.
    pub name: &'a str,
    /// The text to split into passages.
    pub text: &'a str,
}
