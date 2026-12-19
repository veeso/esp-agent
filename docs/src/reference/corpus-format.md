# Corpus Artifact Format

A corpus artifact is the file that `esp-agent-corpus-packer` and `pack_corpus!`
write and `PackedCorpus::from_bytes` reads. It holds a header and five sections,
all little-endian. The sections start at multiples of 4 bytes, in the order below,
with zero padding in between. Every offset counts from the start of the artifact.
The [Packed Knowledge guide](../packed-corpus.md) shows how to pack and load one.

## Header

The header takes 104 bytes (`HEADER_LEN`).

| Offset | Size | Field                                                                            |
| ------ | ---- | -------------------------------------------------------------------------------- |
| 0      | 8    | magic `b"ESPCORPS"`                                                              |
| 8      | 4    | format version, `1`                                                              |
| 12     | 4    | flags: bit 0 is set when a lexical section is present, other bits are zero       |
| 16     | 4    | `total_len`: bytes from the start of the artifact to the end of its last section |
| 20     | 4    | `dim`: the dimension of the vectors                                              |
| 24     | 8    | model fingerprint (`Model::fingerprint`)                                         |
| 32     | 4    | vector encoding: `0` is `f32`                                                    |
| 36     | 4    | `EmbedderConfig::max_length`                                                     |
| 40     | 4    | `EmbedderConfig::normalize`: `0` or `1`                                          |
| 44     | 4    | document count                                                                   |
| 48     | 4    | passage count                                                                    |
| 52     | 8    | documents section: offset `u32`, length `u32`                                    |
| 60     | 8    | passages section: offset, length                                                 |
| 68     | 8    | text section: offset, length                                                     |
| 76     | 8    | vectors section: offset, length                                                  |
| 84     | 8    | lexical section: offset, length, or `0, 0` when absent                           |
| 92     | 4    | reserved, written as `0`                                                         |
| 96     | 8    | checksum                                                                         |

The sections come in the order documents, passages, text, vectors, and lexical.
The writer places the documents section at offset 104, right after the header, and
sets `total_len` to the end of the last section.

## Sections

The **documents** section holds 16 bytes per document: `name_offset`,
`name_len`, `text_offset`, and `text_len`, each a `u32` relative to the start of
the text section.

The **text** section holds the name of each document followed by its text, in
document order, with no separator. Names and texts are UTF-8.

The **passages** section holds 12 bytes per passage: `document`, `start`, and `end`,
each a `u32`. The range `start..end` is a range of bytes of the text of that
document. Passages are ordered by document, then in the order of the chunker.
Ends increase strictly within a document, even when ranges overlap.

The **vectors** section holds `passages * dim` `f32` values, row-major, one row per
passage in the order of the passages section. The encoding of the model does not
change it: the vectors are stored as `f32`.

The **lexical** section holds the BM25 postings of the passages. It is present only
when bit 0 of the flags is set.

## Lexical section

The lexical section has one entry per passage, in the same order.

| Offset | Size          | Field                                                                        |
| ------ | ------------- | ---------------------------------------------------------------------------- |
| 0      | 4             | `candidates` (`LexicalConfig::candidates`)                                   |
| 4      | 4             | entries `N`                                                                  |
| 8      | 4             | terms `T`                                                                    |
| 12     | 4             | postings `P`                                                                 |
| 16     | 8             | `total_length`: the sum of the token counts                                  |
| 24     | `4 * N`       | token count of each entry                                                    |
| after  | `4 * (T + 1)` | term offsets into the term bytes, starting at `0` and ending at their length |
| after  | `4 * (T + 1)` | posting offsets, counted in postings, starting at `0` and ending at `P`      |
| after  | `6 * P`       | postings: entry `u32`, term frequency `u16`                                  |
| after  | rest          | term bytes: the sorted, lowercased terms, concatenated                       |

## Checksum

The checksum is the FNV-1a 64-bit hash (offset basis `0xcbf29ce484222325`, prime
`0x100000001b3`) of the bytes `0..96` followed by the bytes `104..total_len`. It
covers everything except itself. It detects damage. It does not detect tampering,
because anyone who changes the artifact can compute it again: integrity is not
authenticity.

## Loading checks

`PackedCorpus::from_bytes` returns the first check that fails, in this order:

1. The bytes hold at least a header (`Truncated`).
2. The magic matches (`NotAPackedCorpus`).
3. The version is `1` (`UnsupportedVersion`).
4. `total_len` is at least the header length and at most the length of the bytes
   (`Truncated`). The artifact is the first `total_len` bytes. Bytes after it,
   such as erased flash, are ignored.
5. The checksum matches (`ChecksumMismatch`).
6. The vector encoding is `0` (`UnsupportedEncoding`).
7. No flag bit other than bit 0 is set (`InvalidLayout`).
8. The model fingerprint equals the fingerprint of the embedder
   (`ModelMismatch`).
9. `dim` equals the dimension of the embedder (`InvalidLayout`).
10. `max_length` and `normalize` equal the settings of the embedder
    (`ConfigMismatch`).
11. The layout holds (`InvalidLayout`):
    - every section starts at a multiple of 4, at or after the end of the section
      before it and after the header, and ends inside `total_len`;
    - without the lexical flag, the lexical offset and length are both `0`;
    - the documents section holds `16 * documents` bytes, the passages section
      `12 * passages` bytes, and the vectors section `4 * passages * dim` bytes, by
      checked arithmetic.
12. The document table fits on the heap (`InsufficientMemory`), and every
    name and text field is valid UTF-8 and starts where the previous one ends,
    starting at offset zero (`InvalidDocument`). Together the fields fill the
    entire text section (`InvalidLayout`).
13. The passage table fits on the heap (`InsufficientMemory`), and every passage
    names a document, never an earlier one than the passage before it, is not
    empty, and is a range of that document that starts and ends at a character
    boundary. Its end is after the preceding passage's end in the same document
    (`InvalidPassage`).
14. Every vector value is finite (`NonFiniteVector`).
15. When the lexical section is present, it passes the checks below and holds one
    entry per passage (`InvalidLexicalIndex`).

The lexical section is accepted only when:

- its length is exactly the length that its counts imply, by checked arithmetic;
- both offset tables start at `0`, never decrease, and end at the length of the
  term bytes and at `P`;
- every term is not empty, is valid UTF-8, is equal to its own lowercase, and is
  greater than the term before it;
- every posting list is not empty, has strictly increasing entries below `N`, and
  has frequencies of at least 1 and no greater than the entry's token count;
- the token counts add up to `total_length`.

A change to the layout needs a new format version, and the loader rejects a
version it does not read.
