# archive

- [writer.rs](writer.rs) implements `Archive::create`. It detects FASTA input by a leading `>` byte
  and FASTQ input by a leading `@` byte. FASTA blocks split at line boundaries with an 8 MiB target.
  FASTQ blocks split at record boundaries. Generic input splits into 8 MiB raw chunks. It writes the
  selected block codec, builds the FASTA or FASTQ record index, and closes the footer with the BLAKE3
  digest of the original stream. Bytes after a malformed FASTQ record are stored in raw blocks.
  Blocks compress concurrently in scoped worker threads when `threads` exceeds 1. Pending blocks
  flush at the thread count or 64 MiB of raw pending input, whichever comes first. If a worker thread
  cannot be spawned, remaining blocks compress serially in input order. Blocks are written in input
  order, and archive output is byte-identical for every thread count from 1 to 256.
- [reader.rs](reader.rs) implements `Archive::open`, `verify`, `read_record`, `records`,
  `decompress_to`, and metadata accessors. Opening validates the canonical layout, metadata CRC32C,
  block table, and record index, and rejects metadata larger than 64 MiB before allocation.
  Verification checks every block CRC32C, streams each decoded block in bounded chunks into the
  digest and record scanner, checks the footer digest, and validates the FASTA or FASTQ record index
  against decoded content. Decompression streams decoded chunks to the writer and checks the footer
  digest. Record extraction reads only blocks that overlap the selected record and collects only
  overlapping decoded chunks. Allocation failures return typed errors instead of aborting.
- [layout.rs](layout.rs) holds pure layout and overlap validation helpers for footer and section
  positions, metadata consistency, and record-to-block overlap selection. Formal modeling covers
  only these pure layout and overlap helper properties and the thread-count validation helper;
  metadata validation beyond those helpers, reader file I/O, CRC and digest verification, writer
  I/O, and worker-thread behavior rely on tests and fuzzing.

The writer writes to the supplied `Write` sink. The CLI wraps file output in an atomic temporary file
and rename to prevent partial output on failure.

## Scope and compatibility

| Area | Status | Notes |
|---|---|---|
| 2-bit ACGT packing | Implemented | FASTA and FASTQ sequence streams pack DNA bases in 2 bits. RNA alphabet selection is also implemented. |
| IUPAC, lowercase, and formatting exceptions | Implemented | Exception and formatting streams keep IUPAC codes, lowercase bases, gaps, line wraps, and line endings byte-exact. |
| Deterministic output | Implemented | The same input and options produce identical archive bytes for a given build; thread count does not change output. |
| Threaded compression | Implemented | `-t` and `--threads` accept 1 to 256 threads. Only compression uses worker threads; decompression, verification, and extraction are sequential. Archive bytes are identical across thread counts. |
| FASTA and FASTQ archive | Implemented | v1 container with a record index, block checksums, listing, and extraction. |
| FASTR representation | Not implemented | HelixPack accepts FASTA, FASTQ, and arbitrary bytes only. |
| GenZ ACGTN rewrite mode | Not implemented | HelixPack does not rewrite sequences to ACGTN for generic compressors. |
| `.genz` archive compatibility | Incompatible | HelixPack reads and writes only HelixPack v1 archives. |
| FASTQ quality encoding | Implemented, with losses | Raw and byte-RLE quality streams exist. On DRR185769_1, HelixPack archives are larger than zstd -19 and GenZ checksum; see [benches/README.md](../../benches/README.md). |
| Per-block CRC32C | Always on | Mandatory on every block, plus a metadata CRC32C over the header, block table, record index, and footer fields. |
| BLAKE3 stream digest | Implemented | The footer stores a BLAKE3 digest of the original byte stream. |
| Record index and block seeking | Implemented | `list` and `extract` use record metadata. Extraction reads only overlapping blocks. |
| JSON info and C ABI | Implemented | `info --json` emits one JSON line. `helixpack.h` exposes open, list, extract, and close. |
| Recovery | No repair command | A failed compress, decompress, or extract to a path removes its temporary file, leaves no partial destination, and preserves an existing regular destination file. Archives are never modified in place. Recover by re-extracting or restoring from the original input or a verified copy. |

## Trust model and integrity

- Roundtrip is byte-exact for FASTA, FASTQ, and arbitrary bytes. Every header, IUPAC code, lowercase
  base, gap, line wrap, line ending, separator line, and quality score is restored unchanged.
- Integrity is mandatory. Each block stores a CRC32C over its stored bytes. Metadata carries a CRC32C
  over the header, block table, record index, and footer fields. The footer stores a BLAKE3 digest of
  the original stream. `test` and `decompress` verify every block, the stream digest, and the record
  index.
- Metadata damage and truncation are rejected on open. Data corruption in block payloads is rejected
  when those bytes are read. `extract` checks the CRC32C of each block overlapping the selected
  record. `list` and `info` read metadata only, so run `test` to verify the whole archive.
- `decompress` without `-o` writes to stdout only after full verification. `extract --stdout` writes
  only after the full record is read. The library `decompress_to` verifies the footer digest and
  returns an error on mismatch.
- Archive bytes are deterministic for a given build and options; thread count does not affect output.
  Cross-platform tests pin BLAKE3 hashes for multi-block generic, FASTA, and FASTQ archives and run
  on both supported Linux targets; public CI does not directly compare archive files across
  machines.
- Checksums are unkeyed. They detect accidental corruption, not tampering by someone who can rewrite
  the archive and recompute them. Archives are not encrypted, so anyone with the file can read its
  contents. Sign or hash the archive file with a separate trusted mechanism when you need
  authenticity.
- A failed compress, decompress, or extract to a path removes its temporary file, leaves no partial
  destination, and preserves an existing regular destination file. Archives are never modified in
  place. There is no repair command; recovery means re-extracting or restoring from the original
  input or a verified copy.
- Tests and fuzzing do not replace external security review; no external audit is claimed.
- The `helixpack` CLI makes no network calls and collects no telemetry.
- Only archive format v1.0 is accepted. Other format versions, unknown codec IDs, and unknown content
  kinds are rejected.

## Resource limits

- Archive metadata is capped at 64 MiB, where metadata is the block table plus the record index.
  Opening rejects larger metadata with a typed error before allocation; malformed metadata returns
  a typed error and a nonzero CLI exit.
- The block target is 8 MiB. FASTA blocks split between lines, FASTQ blocks split between records,
  and generic input uses 8 MiB chunks. A FASTQ record larger than the block target, up to the 64 MiB
  record limit, stays in a single larger block, so pending memory can exceed the 64 MiB budget by
  that block's size.
- Compression caps FASTA/FASTQ input lines at 8 MiB and FASTQ records at 64 MiB. Longer lines or
  FASTQ records return a typed error and a nonzero CLI exit before blocks are emitted. Generic input
  has no line or record cap.
- The thread count must be between 1 and 256. Compression flushes pending blocks at the thread count
  or 64 MiB of raw pending input, whichever comes first, writes blocks in input order, and falls
  back to serial compression if a worker thread cannot be spawned. Archive bytes are independent of
  the thread count. Only compression uses worker threads; decompression, verification, and
  extraction are sequential.
- File lengths, block counts, block offsets, block lengths, record offsets, and record lengths are
  64-bit values. Record name length is a 32-bit value.
- Allocation failures return typed errors instead of aborting. Opening loads the block table and
  record index into memory within the 64 MiB metadata cap. Verification processes one block at a
  time. Extraction loads the selected record into memory, so an oversized record can require memory
  proportional to its size. A failed path write removes its temporary file and preserves an existing
  regular destination file.

## Versioning and upgrades

Releases follow Semantic Versioning 2.0.0. The archive header stores major and minor format version
1.0. Format v1.0 is frozen from v0.1.x; 0.2.x accepts and writes the same format. Any incompatible
wire-format change requires a new major format version, and deprecation of v1 read or write support
is announced in release notes before removal. Upgrade by replacing the binary. HelixPack stores no
configuration or state directory. Prebuilt 0.2.0 artifacts cover Linux x86-64 glibc and Linux arm64
glibc only; other targets are unsupported and not release-gated, and macOS, Windows, and musl
artifacts are not provided.
