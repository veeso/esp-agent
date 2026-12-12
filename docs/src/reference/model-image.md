# Model Image Format

A model image is the file that `esp-agent-pack` writes and `Model::from_bytes`
reads. It holds a header, the vocabulary, the scales, and the embedding table,
all little-endian. The vocabulary, the scales, and the table start at offsets
that are multiples of 4 bytes, with zero padding in between. The
[partition guide](../partitions.md) shows how to pack and load one.

## Header

The header takes 72 bytes. Every offset in it counts from the start of the
image.

| Offset | Size | Field                                                |
| ------ | ---- | ---------------------------------------------------- |
| 0      | 8    | magic `b"ESPAGENT"`                                  |
| 8      | 4    | format version, `3`                                  |
| 12     | 4    | `vocab_size` (table rows)                            |
| 16     | 4    | `dim` (table columns)                                |
| 20     | 4    | `unk_id`                                             |
| 24     | 4    | `max_chars_per_word`                                 |
| 28     | 4    | `vocab_offset`, always `72`                          |
| 32     | 4    | `vocab_len`                                          |
| 36     | 4    | `dtype`: 0 `f32`, 1 `f16`, 2 `i8`                    |
| 40     | 4    | `scale_mode`: 0 none, 1 one per table, 2 one per row |
| 44     | 4    | `scales_offset` (multiple of 4)                      |
| 48     | 4    | `scales_len` (bytes of `f32` scales)                 |
| 52     | 4    | `table_offset` (multiple of 4)                       |
| 56     | 4    | `table_len` (`vocab_size * dim * bytes per weight`)  |
| 60     | 8    | `fingerprint`                                        |
| 68     | 4    | reserved, written as `0`                             |

## Sections

The vocabulary blob starts with a `u32` token count and one `u32` offset per
token, sorted by token bytes. Each offset counts from the start of the
vocabulary blob. Each entry is a `u32` id, a `u8` length, and the UTF-8 bytes of
the token.

The scales are `f32` values: none for `f32` and `f16` tables, one for
`int8-table`, and one per row for `int8-row`.

The table is a row-major `[vocab_size, dim]` matrix. Each weight takes 4 bytes
for `f32`, 2 for `f16`, and 1 for the 8-bit encodings.

## Fingerprint

The fingerprint is the FNV-1a 64-bit hash (offset basis `0xcbf29ce484222325`,
prime `0x100000001b3`) of these values, in this order:

1. `vocab_size`, `dim`, `unk_id`, `max_chars_per_word`, `dtype`, and
   `scale_mode`, each as a little-endian `u64`.
2. The vocabulary blob.
3. The scales.
4. The table.

Header offsets, alignment padding between sections, and reserved header bytes
are not part of the hash, but the vocabulary blob's entry offsets are.
`esp-agent-pack` and `model!` therefore compute the same fingerprint for the
same folder and encoding. The fingerprint is a non-cryptographic content
identifier: different models can share a fingerprint. Read it with
`Model::fingerprint()`.

## Loading checks

`Model::from_bytes` validates the header length, magic, format version, shape,
encoding and its Cargo feature, section layout, scales, and vocabulary. If
those checks pass, it verifies the fingerprint. A fingerprint mismatch returns
`ModelError::FingerprintMismatch`.

The loader validates structural fields separately from the fingerprint check,
which hashes only the model content listed above. Loading takes longer for a
larger model. Do it once at boot and keep the `Model`.

## Prototypes

A vector you embed ahead of time is only comparable with vectors of the same
model. When you embed the prototype text with the source embedder, save its
model fingerprint and the vector together in the same record:

```rust,ignore
{{#include ../../../crates/esp-agent-bench/tests/encodings.rs:save_prototype}}
```

When you restore the record, pass its saved fingerprint, not the currently
loaded model's fingerprint. `add_prototype` returns
`ClassifierError::ModelMismatch` if the saved fingerprint differs from the
classifier's model fingerprint, even if the vector has the expected length:

```rust,ignore
{{#include ../../../crates/esp-agent-bench/tests/encodings.rs:restore_prototype}}
```
