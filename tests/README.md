# tests

- [golden.rs](golden.rs) pins the synthetic IUPAC FASTA golden vector, its record index, committed
  corrupt and truncated vectors, every byte flip, every truncation, empty and generic roundtrips,
  thread count validation, multi-block determinism for generic and FASTA inputs across thread
  counts, and multi-block FASTA splitting.
- [cross_platform.rs](cross_platform.rs) pins golden BLAKE3 hashes for multi-block generic, FASTA,
  and FASTQ archive bytes and verifies single-thread and four-thread output equality; both Linux CI
  targets must pass the same constants.
- [hardening.rs](hardening.rs) covers crafted huge record and block lengths, chunked streaming for
  repeated FASTA runs and FASTQ RLE quality, footer digest validation during decompression with repaired
  metadata CRC, and malformed payload rejection for embedded line breaks, non-final header literals, and
  sequence lines starting with structural markers.
- [cli.rs](cli.rs) exercises compress, decompress, test, list, info, and extract through the binary,
  including atomic output and failure recovery, preservation of an existing regular destination and
  its permissions, symlink replacement, special-file rejection, every corrupt byte, block-boundary
  truncation, broken-pipe handling, multi-block thread determinism, and usage versus I/O exit codes.
- [c_smoke.c](c_smoke.c) exercises the C ABI through `helixpack_open`, `helixpack_list`,
  `helixpack_extract`, and `helixpack_close`.
- [codec.rs](codec.rs) pins the exact FASTA stream codec payload for a uniform block, covers raw
  fallback, padding bits, RNA alphabet selection, malformed payload rejection, varint boundaries, and
  a roundtrip corpus with FASTA record extraction.
- [fastq.rs](fastq.rs) pins the exact FASTQ stream codec payload, covers quality raw and RLE modes,
  malformed payload rejection, wrapped sequences, CRLF, plus-line variants, empty records, malformed
  trailing bytes, multi-block records, multi-block thread determinism and malformed fallback, and
  record access.
- [extract.rs](extract.rs) compares every extracted FASTA and FASTQ record against the reference
  input bytes and verifies block seeking on corrupted non-overlapping blocks.
- [vectors](vectors) holds the committed golden inputs and archives.

## Golden vectors

| File | Bytes | SHA-256 |
|---|---|---|
| `vectors/iupac.fa` | 304 | `65cc888d7fca2a3bc2193cd772bfa20400e7cc5e36ed8d67b1b5f545dac8b7ce` |
| `vectors/iupac.fa.hlx` | 541 | `f47a674d3b97a840dec4ee38161b87183341904b0825b0aea2420ffff8f7ff79` |
| `vectors/iupac-flip-20.hlx` | 541 | `ff483c0a4d51bbdff53ab95011597d142f1d6572b255664dab768cebc777f57f` |
| `vectors/iupac-flip-30.hlx` | 541 | `e381fa519f6de4681879159b43bd03b62abe6bed9fc4fa1f295b4e6bd8acdd6b` |
| `vectors/iupac-truncated.hlx` | 100 | `d375511916d9f706ce15307874cfc1a5d28268300d909fac2a8d6cf8fcb26afe` |
| `vectors/mini.fq` | 173 | `1826385d7b54e0a931426b0e7456ca414ad2db6f4f3376cf3dee16304d076560` |
| `vectors/mini.fq.hlx` | 401 | `4c4d3c38a996c58f07db2ad75c5d23d391a421d171653021ce2f5395509c2a56` |

The FASTQ tests cover every printable quality character from `!` through `~`, IUPAC bases, lowercase
bases, wrapped sequences and qualities, LF and CRLF endings, empty sequences, plus and minus
separators, repeated plus headers, trailing bytes after malformed records, and a missing final
terminator. The synthetic FASTA input
covers every IUPAC ambiguity code, lowercase bases, gaps, LF and CRLF line
endings, an empty sequence line, an empty record, irregular wrapping, a long header, and a final line
without a terminator.

## Fuzzing and limits

Fuzzing complements these tests. [fuzz/README.md](../fuzz/README.md) lists the five targets
`container_parser`, `block_decoder`, `record_index`, `cli_args`, and `archive_writer`; the workflow
runs each target for 300 seconds. Threading tests cover thread count validation and deterministic
multi-block archives across thread counts. Recovery tests cover failed writes, existing destination
preservation, symlink replacement, and special-file handling. Tests and fuzzing do not replace
external security review; no external audit is claimed.
