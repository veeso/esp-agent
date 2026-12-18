//! Writes the corpus artifact that `PackedCorpus::from_bytes` of `esp-agent-retrieval` loads.
//!
//! The layout is defined by the reference page `Corpus Artifact Format` of the documentation.
//! Keep these constants and the writer in step with `crates/esp-agent-retrieval/src/packed.rs`:
//! change both together.

use esp_agent_model::{EmbedderConfig, Model};
use esp_agent_ranking::{Index, LexicalIndex};
use esp_agent_retrieval::PackedPassage;

use crate::config::SourceDocument;
use crate::pack::CorpusPackError;

/// The first eight bytes of every corpus artifact.
pub const MAGIC: [u8; 8] = *b"ESPCORPS";

/// The format version this crate writes.
pub const VERSION: u32 = 1;

/// Bytes in the artifact header, which is also the offset of the documents section.
pub const HEADER_LEN: usize = 104;

/// Bytes the sections of the artifact are aligned to.
const SECTION_ALIGN: usize = 4;

/// The offset of the checksum in the header.
const CHECKSUM_AT: usize = 96;

/// The flag bit that marks a lexical section.
const FLAG_LEXICAL: u32 = 1;

/// The code of the `f32` vector encoding, the only one the format defines.
const ENCODING_F32: u32 = 0;

/// The FNV-1a 64 offset basis.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// The FNV-1a 64 prime.
const FNV_PRIME: u64 = 0x100_0000_01b3;

/// What an artifact stores.
pub(crate) struct Parts<'a> {
    /// The model whose fingerprint and dimension the artifact records.
    pub(crate) model: Model<&'a [u8]>,
    /// The embedder settings the vectors were computed with.
    pub(crate) config: EmbedderConfig,
    /// The documents, in the order of their identifiers.
    pub(crate) documents: &'a [SourceDocument<'a>],
    /// The vector and the passage of every row.
    pub(crate) index: &'a Index<PackedPassage>,
    /// The lexical index with one entry per row, if the artifact has one.
    pub(crate) lexical: Option<&'a LexicalIndex>,
}

/// Folds `bytes` into an FNV-1a 64 `hash`.
fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME)
    })
}

/// Narrows `value` to a 32-bit field.
fn to_u32(value: usize) -> Result<u32, CorpusPackError> {
    u32::try_from(value).map_err(|_| CorpusPackError::TooLarge)
}

/// Sizes the header and the four required sections, including padding before vectors.
pub(crate) fn base_len(
    documents: usize,
    passages: usize,
    text: usize,
    dim: usize,
) -> Option<usize> {
    let len = HEADER_LEN
        .checked_add(documents.checked_mul(16)?)?
        .checked_add(passages.checked_mul(12)?)?
        .checked_add(text)?
        .checked_next_multiple_of(SECTION_ALIGN)?
        .checked_add(passages.checked_mul(dim)?.checked_mul(4)?)?;
    (len <= (u32::MAX as usize).min(isize::MAX as usize)).then_some(len)
}

/// Pads `out` to the section alignment, lets `fill` append a section, and returns the offset
/// and the length of that section.
fn section(
    out: &mut Vec<u8>,
    fill: impl FnOnce(&mut Vec<u8>) -> Result<(), CorpusPackError>,
) -> Result<[u32; 2], CorpusPackError> {
    out.resize(out.len().next_multiple_of(SECTION_ALIGN), 0);
    let start = out.len();
    fill(out)?;
    Ok([to_u32(start)?, to_u32(out.len() - start)?])
}

/// Serializes `parts` with a valid checksum, using the preflighted `base_len`.
pub(crate) fn write(parts: &Parts<'_>, base_len: usize) -> Result<Vec<u8>, CorpusPackError> {
    let dim = to_u32(parts.model.dim())?;
    let max_length = to_u32(parts.config.max_length)?;
    let mut len = base_len;
    // The vectors start aligned and take four bytes per component, so lexical needs no padding.
    if let Some(lexical) = parts.lexical {
        len += lexical
            .packed_size(len)
            .map_err(|_| CorpusPackError::TooLarge)?;
    }
    let mut out = Vec::with_capacity(len);
    out.resize(HEADER_LEN, 0);

    let documents = section(&mut out, |out| {
        let mut at = 0;
        for document in parts.documents {
            let name = (at, to_u32(document.name.len())?);
            at += document.name.len();
            let text = (at, to_u32(document.text.len())?);
            at += document.text.len();
            for value in [to_u32(name.0)?, name.1, to_u32(text.0)?, text.1] {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        Ok(())
    })?;
    let passages = section(&mut out, |out| {
        for (_, passage) in parts.index.iter() {
            for value in [passage.document, passage.start, passage.end] {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        Ok(())
    })?;
    let text = section(&mut out, |out| {
        for document in parts.documents {
            out.extend_from_slice(document.name.as_bytes());
            out.extend_from_slice(document.text.as_bytes());
        }
        Ok(())
    })?;
    let vectors = section(&mut out, |out| {
        for (vector, _) in parts.index.iter() {
            for value in vector {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        Ok(())
    })?;
    let lexical = match parts.lexical {
        Some(lexical) => section(&mut out, |out| {
            lexical
                .encode_packed(out)
                .map_err(|_| CorpusPackError::TooLarge)
        })?,
        None => [0, 0],
    };
    debug_assert_eq!(out.len(), len);

    let flags = if parts.lexical.is_some() {
        FLAG_LEXICAL
    } else {
        0
    };
    let mut header = Vec::with_capacity(HEADER_LEN);
    header.extend_from_slice(&MAGIC);
    for value in [VERSION, flags, to_u32(out.len())?, dim] {
        header.extend_from_slice(&value.to_le_bytes());
    }
    header.extend_from_slice(&parts.model.fingerprint().to_le_bytes());
    for value in [
        ENCODING_F32,
        max_length,
        u32::from(parts.config.normalize),
        to_u32(parts.documents.len())?,
        to_u32(parts.index.len())?,
    ] {
        header.extend_from_slice(&value.to_le_bytes());
    }
    for value in [documents, passages, text, vectors, lexical]
        .into_iter()
        .flatten()
    {
        header.extend_from_slice(&value.to_le_bytes());
    }
    header.extend_from_slice(&0_u32.to_le_bytes());
    header.resize(HEADER_LEN, 0);
    out[..HEADER_LEN].copy_from_slice(&header);
    reseal(&mut out);
    Ok(out)
}

/// Recomputes the checksum of `artifact` in place.
///
/// The checksum is the FNV-1a 64 hash of the bytes before it and of the bytes from the end
/// of the header to `total_len`, so it covers the whole artifact except itself. A test
/// that changes a field calls this to get an artifact that fails only the check it targets.
///
/// # Panics
///
/// Panics when `artifact` is shorter than the header.
#[doc(hidden)]
pub fn reseal(artifact: &mut [u8]) {
    let total = u32::from_le_bytes(
        artifact[16..20]
            .try_into()
            .expect("the header holds the total length"),
    ) as usize;
    let end = total.clamp(HEADER_LEN, artifact.len());
    let hash = fnv1a(FNV_OFFSET, &artifact[..CHECKSUM_AT]);
    let hash = fnv1a(hash, &artifact[HEADER_LEN..end]);
    artifact[CHECKSUM_AT..HEADER_LEN].copy_from_slice(&hash.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::base_len;

    #[test]
    fn base_length_counts_alignment_and_vector_bytes_at_the_limit() {
        let limit = (u32::MAX as usize).min(isize::MAX as usize) - 3;
        // One document and one 3D passage take 144 bytes before text and padding.
        assert_eq!(base_len(1, 1, limit - 145, 3), Some(limit));
        assert_eq!(base_len(1, 1, limit - 144, 3), Some(limit));
        assert_eq!(base_len(1, 1, limit - 143, 3), None);
        assert_eq!(base_len(1, 1, limit - 144, 4), None);
    }
}
