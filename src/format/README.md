# HelixPack archive format v1

Status: frozen at format version 1.0. Any change to the byte layout, field meaning, checksum coverage,
or registered block codec semantics requires a new major format version.

## Scope

A HelixPack archive is a single seekable file that stores a byte-exact copy of one input stream
(FASTA, FASTQ, or arbitrary bytes). It contains:

- a fixed header;
- a contiguous sequence of stored blocks, each independently decodable;
- a block table;
- a record index;
- a fixed footer with a digest of the complete original stream.

All integers are unsigned little-endian unless stated otherwise. Byte offsets are absolute file offsets.
Reserved fields MUST be zero in v1 and MUST be rejected as malformed when nonzero.

## Unsigned varint

An unsigned varint is unsigned LEB128: seven data bits per byte, least significant group first, high bit
set on every byte except the last. Encodings MUST be minimal: a multi-byte varint MUST NOT end in 0x00,
a varint MUST NOT exceed 10 bytes, and its value MUST NOT exceed `u64::MAX`. Any non-minimal, overlong,
or overflowing varint is malformed.

## Checksums

- `CRC32C` is CRC-32 Castagnoli: reflected polynomial `0x82F63B78` (normal `0x1EDC6F41`),
  initial value `0xFFFFFFFF`, reflected input and output, final XOR `0xFFFFFFFF`.
  Check value for ASCII `123456789` is `0xE3069283`.
- `BLAKE3` is the standard BLAKE3 hash with a 32-byte output.

## Layout

```
+---------------------------+ offset 0
| header (24 bytes)         |
+---------------------------+ offset 24
| block 0 stored bytes      |
| block 1 stored bytes      |
| ...                       |
+---------------------------+ block_table_offset
| block table (32 * N)      |
+---------------------------+ record_index_offset
| record index (variable)   |
+---------------------------+ footer_offset
| footer (84 bytes)         |
+---------------------------+ file length = footer_offset + 84
```

The layout is canonical: there are no gaps, padding bytes, or trailing bytes. All section boundaries
derive from the header, block table, and footer as specified below.

### Header (24 bytes)

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | magic | ASCII `HLXPACK\0` (`48 4C 58 50 41 43 4B 00`) |
| 8 | 2 | version_major | `1` |
| 10 | 2 | version_minor | `0` |
| 12 | 4 | flags | `0` (all bits reserved) |
| 16 | 4 | content_kind | `0` generic, `1` FASTA, `2` FASTQ |
| 20 | 4 | reserved | `0` |

A reader MUST reject any other magic, major version, minor version, nonzero flags, nonzero reserved
field, or content_kind outside `{0, 1, 2}`. A reader without a registered FASTQ codec MUST reject
archives containing content_kind `2` with an unsupported-feature error.

### Block table entry (32 bytes each)

Entries are stored in block id order (`0 .. block_count - 1`).

| Offset | Size | Field | Meaning |
|---|---|---|---|
| 0 | 8 | source_offset | byte offset in the original stream of the block's first byte |
| 8 | 8 | raw_len | number of original bytes in the block (must be > 0) |
| 16 | 8 | stored_len | number of stored bytes in the block (must be > 0) |
| 24 | 4 | crc32c | CRC32C of the stored bytes |
| 28 | 4 | codec_id | block codec id (0 raw, 1 FASTA stream v1, 2 FASTQ stream v1) |

Block data offsets are not stored. Block `i` starts at `24 + sum(stored_len[0..i])`.
The block table MUST satisfy:

- `raw_len > 0` and `stored_len > 0` for every block;
- `source_offset[0] = 0`;
- `source_offset[i] = source_offset[i-1] + raw_len[i-1]` for `i > 0`;
- `sum(raw_len) = original_len`;
- `sum(stored_len) + 24 = block_table_offset` (no gaps, no overlap);
- codec_id is a registered codec id (`0`, `1`, or `2` in v1; unknown ids are an unsupported-feature
  error); codec 1 is valid only for FASTA and codec 2 only for FASTQ;
- `block_count = 0` is valid only when `original_len = 0` and `record_count = 0`.

### Block payload codecs

A block's stored bytes are located at `24 + sum(stored_len[0..i])`. Before decoding, the reader MUST
verify `crc32c(stored_bytes) = crc32c`; a mismatch is a corruption error. The decoder MUST produce
exactly `raw_len` original bytes; any other length is corruption.

#### Codec 0: raw

The stored bytes are the original bytes. `stored_len` MUST equal `raw_len`.

#### Codec 1: FASTA stream v1

Used only for line-aligned blocks of a FASTA archive. The payload is:

```
alphabet: u8
seq_len:  varint
exc_len:  varint
fmt_len:  varint
seq_stream: [u8; seq_len]
exc_stream: [u8; exc_len]
fmt_stream: [u8; fmt_len]
```

The sum of the three prefix varint lengths, the three stream lengths, and one alphabet byte MUST equal
`stored_len`. No trailing bytes are allowed.

`alphabet`:

- `0`: canonical bases `A, C, G, T` with 2-bit codes `A=0, C=1, G=2, T=3`.
- `1`: canonical bases `A, C, G, U` with 2-bit codes `A=0, C=1, G=2, U=3`.
- Any other value is malformed.

The writer selects alphabet `0` when `count(T) >= count(U)` over uppercase bytes on sequence lines and
alphabet `1` when `count(U) > count(T)`. The choice is deterministic.

##### Sequence stream

Canonical bases on sequence lines are packed four per byte, low-order bits first: base `i` of the
canonical stream occupies bits `2 * (i % 4)` through `2 * (i % 4) + 1` of byte `i / 4`. Unused high bits
in the last byte MUST be zero. `seq_len` MUST equal `ceil(canonical_count / 4)`.

##### Exception stream

Every byte on a sequence line that is not a canonical base of the selected alphabet is an exception.
Exceptions are listed in original byte order. Each entry is:

```
delta: varint   # number of canonical bases since the previous exception (0 for adjacent)
byte:  u8       # the literal original byte
```

`delta` counts canonical bases only. The entry list occupies exactly `exc_len` bytes with no trailing
bytes. An exception byte MUST NOT be a canonical base of the selected alphabet. The combination of
sequence stream and exception stream MUST produce exactly the total content bytes implied by the
formatting stream.

##### Formatting stream

The formatting stream is a sequence of tokens that reproduces the block's line structure in order.
It MUST end exactly after its last token, and the total reconstructed length MUST equal `raw_len`.
The tokens are:

| Opcode | Name | Payload | Meaning |
|---|---|---|---|
| `0x01` | HEADER | `literal_len: varint`, then `literal_len` bytes | one header line, literal bytes starting with `>` |
| `0x02` | SEQ_RUN | `content_len: varint`, `term: u8`, `repeat_count: varint` | `repeat_count` identical sequence lines |

For `0x01`, `literal_len >= 1` and the first literal byte MUST be `>` (0x3E). The literal includes the
line terminator bytes when present; the token itself adds no bytes.

For `0x02`:

- `content_len` is the number of sequence content bytes on each line (may be 0);
- `term` is `0` none, `1` LF (`0x0A`), `2` CRLF (`0x0D 0x0A`); other values are malformed;
- `term = 0` is allowed only for the final line of the block;
- `repeat_count >= 1`.

Sequence content bytes are drawn in order from the canonical and exception streams. Line terminators
are not counted in `content_len` and are not exceptions.

Any other opcode, a truncated token, an invalid `term`, `repeat_count = 0`, `literal_len = 0`, a
literal not starting with `>`, placeholder bits set, or a length mismatch is malformed.

#### Codec 2: FASTQ stream v1

Used only for record-aligned blocks of a FASTQ archive. A block contains one or more complete FASTQ
records. The payload is:

```
alphabet:     u8
quality_mode: u8
seq_len:      varint
exc_len:      varint
qual_len:     varint
fmt_len:      varint
seq_stream:   [u8; seq_len]
exc_stream:   [u8; exc_len]
qual_stream:  [u8; qual_len]
fmt_stream:   [u8; fmt_len]
```

The prefix and four streams MUST fill `stored_len` with no trailing bytes.

`alphabet` selects canonical bases as in codec 1, using the uppercase `T`/`U` counts over all
sequence-line content bytes in the block. Sequence lines are concatenated in block order for stream
purposes: canonical bases are 2-bit packed four per byte low-order bits first, zero padding in the
final byte, and non-canonical bytes are exception entries `delta: varint, byte: u8` with `delta`
counting canonical bases since the previous exception across the whole block. Exception bytes MUST NOT
be canonical.

`quality_mode` selects the quality stream encoding over the concatenation of all quality-line content
bytes in block order:

- `0` raw: `qual_stream` is the concatenation itself; `qual_len` equals the total quality content
  length.
- `1` rle: `qual_stream` is a sequence of runs `run_len: varint (>= 1), byte: u8`; the sum of
  `run_len` equals the total quality content length; consecutive runs MUST have different byte values.
  The writer selects mode `1` only when its encoded byte length is strictly smaller than the raw
  quality content length, otherwise mode `0`.

`fmt_stream` is a sequence of tokens that reproduces the block's lines in order:

| Opcode | Name | Payload | Meaning |
|---|---|---|---|
| `0x01` | HEADER | `literal_len: varint`, `literal_len` bytes | header line, literal bytes starting with `@` |
| `0x02` | SEQ_RUN | `content_len: varint`, `term: u8`, `repeat_count: varint` | sequence lines |
| `0x03` | SEPARATOR | `literal_len: varint`, `literal_len` bytes | separator line, literal bytes starting with `+` or `-` |
| `0x04` | QUAL_RUN | `content_len: varint`, `term: u8`, `repeat_count: varint` | quality lines |

Literal lengths MUST be at least 1 and include line terminator bytes when present. For run tokens,
`content_len` is the content byte count (terminators excluded), `term` is `0` none, `1` LF, `2`
CRLF, `repeat_count >= 1`, and `term = 0` is allowed only for the final line of the block. Sequence
runs consume the combined sequence and exception streams; quality runs consume the decoded quality
stream. The streams MUST be consumed exactly, the reconstructed length MUST equal `raw_len`, and the
formatting stream MUST end exactly after its last token.

Malformed codec 2 payloads include: empty/truncated payload, invalid alphabet or quality_mode,
non-minimal or overflowing varints, stream length or trailing byte mismatch, wrong literal prefix
(header must start with `@`, separator must start with `+` or `-`), literal with embedded LF or no
line terminator, incomplete or out-of-order record structure, quality content exceeding the record
sequence content, repeated empty quality line, invalid opcode or terminator kind, zero repeat,
repeated or non-final `term = 0`, canonical exception byte, nonzero sequence padding bits, zero RLE
run, adjacent equal RLE runs, or RLE run total different from the quality content total.

### Record index

The record index contains `record_count` entries in source order:

```
source_offset: u64
source_len:    u64
name_len:      u32
name:          [u8; name_len]
```

`source_len > 0` for every record. Entries MUST satisfy:

- `source_offset + source_len <= original_len` (checked arithmetic);
- entries are ordered and non-overlapping: `source_offset[i] >= source_offset[i-1] + source_len[i-1]`;
- `record_index_offset + sum(20 + name_len) = footer_offset`;
- name bytes are arbitrary bytes; `name_len` bytes MUST fit inside the record index section.

For content_kind `1` (FASTA), the record index MUST match the FASTA record scan of the original stream:

- lines are split at LF (`0x0A`); line starts are offset 0 and the byte after every LF;
- a line is a header line when its first byte is `>` (0x3E);
- each header line starts one record; the record ends at the next header line start or at `original_len`;
- the record name is the bytes after `>` up to the first byte in `{0x20, 0x09, 0x0D, 0x0A}` or the end of
  the input/line; the name length may be 0.

For content_kind `0` (generic), `record_count` MUST be 0.

For content_kind `2` (FASTQ), the record index MUST match the FASTQ record scan of the original
stream:

- lines split at LF; line starts are offset 0 and the byte after every LF;
- a record starts at offset 0 or immediately after the previous record's final quality line, and its
  header line MUST start with `@`;
- the record name is the bytes after `@` up to the first byte in `{0x20, 0x09, 0x0D, 0x0A}` or the end
  of the line;
- sequence lines follow until a line whose first byte is `+` or `-`; the sequence content length is
  the sum of the sequence-line content bytes, where content excludes the LF or CRLF terminator; zero
  sequence length is allowed when the next line starts with `+` or `-`;
- the separator line starts with `+` or `-` and is preserved literally, including any text after it;
- quality lines follow until their content-byte total equals the sequence content length, and at least
  one quality line is required; if the total exceeds the sequence content length or EOF is reached,
  the record is incomplete;
- the record ends after the quality line that reaches the sequence content length; `source_len`
  covers the header through that quality line;
- the first line that fails the scan rules stops indexing. Bytes from the start of the failed record
  or the offending line are stored in raw blocks after the last indexed record and are not part of
  `record_count`.

A reader's verify path MUST compare the decoded stream's FASTQ scan result with the stored record
index and reject a mismatch.

### Footer (84 bytes)

The footer is the last 84 bytes of the file.

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | magic | ASCII `HLXPEND\0` (`48 4C 58 50 45 4E 44 00`) |
| 8 | 4 | metadata_crc32c | CRC32C of the concatenation of header bytes, block table bytes, record index bytes, and footer bytes 12..84 |
| 12 | 8 | block_table_offset | absolute offset of the block table |
| 20 | 8 | block_count | number of block table entries |
| 28 | 8 | record_index_offset | absolute offset of the record index |
| 36 | 8 | record_count | number of record entries |
| 44 | 8 | original_len | length in bytes of the original stream |
| 52 | 32 | blake3_digest | BLAKE3 digest of the original stream |

`metadata_crc32c` covers, in order: the 24 header bytes, all block table bytes, all record index bytes,
and footer bytes 12 through 83. A mismatch is a metadata corruption error.

The canonical layout order is: header, block data, block table, record index, footer. The footer fields
MUST match the derived values:

- `block_table_offset = 24 + sum(stored_len)`;
- `record_index_offset = block_table_offset + 32 * block_count`;
- `footer_offset = record_index_offset + record_index_size`;
- `file_length = footer_offset + 84`.

`blake3_digest` is BLAKE3 over the concatenation of all decoded blocks in block id order, which MUST
equal `original_len` bytes. A mismatch between computed digest and `blake3_digest` is a digest
corruption error.

## Block splitting and encoding rules

This section pins writer behavior so identical input and options produce identical archive bytes.

- Block target is `8 * 1024 * 1024` original bytes.
- Generic input (content_kind 0): split the original byte stream into consecutive raw chunks of at most
  the block target. Every block uses codec 0. Empty input produces 0 blocks.
- FASTA input (content_kind 1): split at line boundaries (after each LF; a final line without LF ends at
  EOF). Accumulate complete lines into a block while the block would not exceed the target; if the next
  line would overflow the block, flush the block first. A line larger than the 8 MiB input line limit
  is rejected with a typed error. Block boundaries are always line starts and line ends. Use codec 1
  when its encoded payload is strictly smaller than `raw_len`; otherwise use codec 0. Empty input
  produces 0 blocks.
- FASTQ input (content_kind 2): split at complete record boundaries. Accumulate complete records into a
  block while the block would not exceed the target; a single record larger than the target forms a
  block alone up to the 64 MiB FASTQ record limit, and a larger record is rejected with a typed error.
  Use codec 2 when its encoded payload is strictly smaller than `raw_len`; otherwise use codec 0. After
  the first line that fails the FASTQ scan rules, the remaining bytes are split into raw codec 0
  blocks of at most the block target. Empty input produces 0 blocks.
- Thread count and other execution options MUST NOT affect block boundaries, codec selection, payload
  bytes, or archive bytes.
- Content kind detection when no explicit override is given: content_kind is `1` if the input is
  non-empty and its first byte is `>` (0x3E), `2` if its first byte is `@` (0x40), otherwise `0`.

## Implementation limits

These implementation limits are part of the HelixPack v1 contract:

- Opening an archive rejects metadata larger than 64 MiB, where metadata is the block table plus
  the record index. This check runs after footer magic and section arithmetic and before metadata
  CRC32C and header validation. Counts, offsets, and lengths are validated with checked arithmetic
  before allocation, and oversize or failed allocations return typed errors.
- During FASTA and FASTQ record parsing, lines longer than 8 MiB and FASTQ records larger than 64 MiB
  are rejected with a typed error before block emission. Bytes remaining after a malformed FASTQ
  record are stored as raw chunks without line or record limits. Generic input has no line or record
  limit and is chunked by the block target.
- Malformed metadata, oversized lines or records, and allocation failures return nonzero typed
  errors instead of aborting. A failed path write removes its temporary file and leaves no partial
  destination.

## Reader validation and error classes

Validation is ordered: footer location and magic, footer fields and arithmetic, metadata CRC32C, header
fields, layout consistency, block payloads (CRC32C then decode), digest, record index content match.

Malformed inputs MUST fail with a nonzero exit and MUST leave no partial output file. Error classes:

- truncated file: file length below 108 bytes, or section/entry extends past file bounds;
- invalid magic, version, flags, reserved field, content_kind, or layout inconsistency (gaps, overlaps,
  non-contiguous source offsets, wrong counts, arithmetic overflow);
- metadata CRC32C mismatch, block CRC32C mismatch, digest mismatch;
- malformed block payload (invalid varint, invalid alphabet, nonzero padding bits, invalid opcode or
  terminator, exception byte that is canonical, length mismatch, trailing bytes);
- unsupported codec id or unsupported content_kind;
- resource limit violation (metadata larger than 64 MiB, parsed FASTA/FASTQ input line longer than
  8 MiB, or FASTQ record larger than 64 MiB) or allocation failure, reported as a typed error;
- record index mismatch against the decoded FASTA or FASTQ stream.

Counts, offsets, and lengths MUST be validated with checked arithmetic before allocating memory or
seeking. A reader MUST NOT trust a count larger than the remaining file bytes allows.

## Exit codes and output rules

CLI exit codes: `0` success, `1` corruption or I/O error, `2` usage error.

For commands that write a file (`compress -o`, `decompress -o`), write to a temporary file in the
destination directory, flush, and rename into place only after the operation succeeds. Delete the
temporary file on failure. The output path MUST NOT exist with partial bytes after a failed command.

## Golden vectors

Golden vectors live in the project test suite. Each vector pins exact archive bytes and the SHA-256 of
both input and archive for:

- a synthetic FASTA input containing every IUPAC base code, lowercase bases, gaps, mixed LF/CRLF
  endings, irregular line wrapping, an empty record, and a long header;
- every single-byte flip of a small valid archive;
- every truncation length of a small valid archive.

The format specification itself is the authority for all byte values in those vectors.

The committed vectors in the repository are:

| Vector | Bytes | SHA-256 |
|---|---|---|
| `iupac.fa` | 304 | `65cc888d7fca2a3bc2193cd772bfa20400e7cc5e36ed8d67b1b5f545dac8b7ce` |
| `iupac.fa.hlx` | 541 | `f47a674d3b97a840dec4ee38161b87183341904b0825b0aea2420ffff8f7ff79` |
| `iupac-flip-20.hlx` | 541 | `ff483c0a4d51bbdff53ab95011597d142f1d6572b255664dab768cebc777f57f` |
| `iupac-flip-30.hlx` | 541 | `e381fa519f6de4681879159b43bd03b62abe6bed9fc4fa1f295b4e6bd8acdd6b` |
| `iupac-truncated.hlx` | 100 | `d375511916d9f706ce15307874cfc1a5d28268300d909fac2a8d6cf8fcb26afe` |
| `mini.fq` | 173 | `1826385d7b54e0a931426b0e7456ca414ad2db6f4f3376cf3dee16304d076560` |
| `mini.fq.hlx` | 401 | `4c4d3c38a996c58f07db2ad75c5d23d391a421d171653021ce2f5395509c2a56` |

## Interoperability

- A conforming v1 reader accepts any archive that satisfies this contract within the implementation
  limits and rejects malformed, non-canonical, or unsupported archives with a typed nonzero error.
- A conforming v1 writer emits the canonical layout, registered codec ids, minimal varints, zero
  reserved fields, and the block splitting and codec selection rules above. The same input and
  options produce the same archive bytes for a conforming writer.
- Unknown format versions, content kinds, codec ids, flags, and reserved fields are never silently
  ignored; a reader rejects them as unsupported or malformed.
- Implementations may enforce smaller resource limits than those listed above only when oversized
  input fails cleanly with a typed nonzero error and leaves no partial output file.
