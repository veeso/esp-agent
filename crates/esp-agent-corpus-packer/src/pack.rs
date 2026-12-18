//! Chunks, embeds, and indexes documents, then serializes them.

use std::fmt;
use std::path::Path;

use esp_agent_chunker::{ChunkError, Chunker};
use esp_agent_model::{Embedder, Model, ModelError, Scratch};
use esp_agent_pack::{PackError, pack_with};
use esp_agent_ranking::{Index, LexicalIndex};
use esp_agent_retrieval::PackedPassage;

use crate::artifact::{self, Parts};
use crate::config::{CorpusPackerConfig, SourceDocument};

/// Why documents cannot be packed.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CorpusPackError {
    /// The model folder cannot be packed.
    Model(PackError),
    /// The packed model image cannot be loaded.
    ModelImage(ModelError),
    /// The chunker rejects its configuration or a document.
    Chunk {
        /// The position of the document, or `0` when the configuration itself is invalid.
        document: usize,
        /// Why the chunker failed.
        error: ChunkError,
    },
    /// A count, a length, or an offset does not fit its 32-bit field in the artifact.
    TooLarge,
}

impl fmt::Display for CorpusPackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(error) => write!(f, "cannot pack the model: {error}"),
            Self::ModelImage(error) => write!(f, "cannot load the packed model: {error}"),
            Self::Chunk { document, error } => {
                write!(f, "cannot chunk document {document}: {error}")
            }
            Self::TooLarge => {
                f.write_str("the corpus does not fit the 32-bit fields of the artifact")
            }
        }
    }
}

impl std::error::Error for CorpusPackError {}

/// Packs `documents` into one corpus artifact for the model in `model_dir`.
///
/// The model folder is packed with `config.encoding` and loaded, which gives the embedder
/// that embeds every passage. Each document is split by the chunker of `config` with its
/// position in `documents` as the document identifier, and passages never cross documents.
/// A document with an empty text keeps its place and has no passages. The result is what
/// `PackedCorpus::from_bytes` of `esp-agent-retrieval` loads.
///
/// The model image is released when packing returns, including on error.
///
/// # Errors
///
/// Returns [`CorpusPackError::Model`] when the model folder cannot be packed,
/// [`CorpusPackError::ModelImage`] when the image cannot be loaded,
/// [`CorpusPackError::Chunk`] when the chunker configuration or a document is rejected, and
/// [`CorpusPackError::TooLarge`] when a count, a length, or an offset exceeds `u32::MAX`.
pub fn pack_corpus(
    model_dir: &Path,
    documents: &[SourceDocument<'_>],
    config: &CorpusPackerConfig<'_>,
) -> Result<Vec<u8>, CorpusPackError> {
    let image = pack_with(model_dir, config.encoding).map_err(CorpusPackError::Model)?;
    let model = Model::from_bytes(&image).map_err(CorpusPackError::ModelImage)?;
    let embedder = Embedder::with_config(model, config.embedder);
    let chunker = Chunker::new(&embedder, config.chunker)
        .map_err(|error| CorpusPackError::Chunk { document: 0, error })?;
    let text_len = documents
        .iter()
        .try_fold(0_usize, |len, document| {
            len.checked_add(document.name.len())?
                .checked_add(document.text.len())
        })
        .ok_or(CorpusPackError::TooLarge)?;
    let dim = embedder.dim();
    // Reject a corpus that cannot fit even without passages before splitting it.
    artifact::base_len(documents.len(), 0, text_len, dim).ok_or(CorpusPackError::TooLarge)?;

    let split = documents
        .iter()
        .enumerate()
        .map(|(index, document)| {
            chunker
                .split(index as u64, document.text)
                .map_err(|error| CorpusPackError::Chunk {
                    document: index,
                    error,
                })
        })
        .collect::<Result<Vec<_>, _>>()?;

    let count = split
        .iter()
        .map(Vec::len)
        .try_fold(0_usize, usize::checked_add)
        .ok_or(CorpusPackError::TooLarge)?;
    let (mut index, base_len) = prepare_index(documents.len(), count, text_len, dim)?;
    let mut lexical = config.lexical.map(LexicalIndex::new);
    let mut scratch = Scratch::new();
    for (document, passages) in split.iter().enumerate() {
        let document = u32::try_from(document).map_err(|_| CorpusPackError::TooLarge)?;
        for passage in passages {
            let range = &passage.metadata.range;
            let payload = PackedPassage {
                document,
                start: u32::try_from(range.start).map_err(|_| CorpusPackError::TooLarge)?,
                end: u32::try_from(range.end).map_err(|_| CorpusPackError::TooLarge)?,
            };
            index.insert(embedder.embed_scratch(passage.text, &mut scratch), payload);
            if let Some(lexical) = &mut lexical {
                lexical.insert(passage.text);
            }
        }
    }

    let parts = Parts {
        model,
        config: config.embedder,
        documents,
        index: &index,
        lexical: lexical.as_ref(),
    };
    artifact::write(&parts, base_len)
}

/// Checks the required artifact size before reserving the vector index.
fn prepare_index(
    documents: usize,
    passages: usize,
    text_len: usize,
    dim: usize,
) -> Result<(Index<PackedPassage>, usize), CorpusPackError> {
    let len =
        artifact::base_len(documents, passages, text_len, dim).ok_or(CorpusPackError::TooLarge)?;
    Ok((Index::with_capacity(dim, passages), len))
}

#[cfg(test)]
mod tests {
    use super::{CorpusPackError, prepare_index};

    #[test]
    fn index_preflight_rejects_an_oversized_base() {
        let limit = (u32::MAX as usize).min(isize::MAX as usize) - 3;
        // The header, one document, one passage, and one 3D row occupy 144 bytes.
        let (_, len) = prepare_index(1, 1, limit - 144, 3).unwrap();
        assert_eq!(len, limit);
        assert!(matches!(
            prepare_index(1, 1, limit - 143, 3),
            Err(CorpusPackError::TooLarge)
        ));
        // If reservation runs first, this panics on capacity overflow instead of returning.
        assert!(matches!(
            prepare_index(1, 1, 0, usize::MAX),
            Err(CorpusPackError::TooLarge)
        ));
    }
}
