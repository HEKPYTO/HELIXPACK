# codec

[mod.rs](mod.rs) dispatches block decoding by codec id.

- Codec 0 stores raw bytes and requires stored and raw lengths to match.
- Codec 1 is the FASTA stream codec defined by format v1: 2-bit sequence packing, exception stream,
  and formatting run tokens.
- Codec 2 is the FASTQ stream codec defined by format v1: record-aligned blocks with FASTA-style
  sequence and exception streams, header and separator literals, sequence and quality line runs, and raw
  or byte-RLE quality streams.

The encoder selects a stream codec only when its payload is strictly smaller than the raw block;
otherwise the block uses codec 0. Unknown codec ids fail with an unsupported-codec error.

Block decoding streams into fixed-size chunks. Verification, decompression, and record extraction use
bounded decode buffers, and quality RLE is expanded while streaming. Non-raw allocations are fallible
and return errors instead of aborting. Decoders reject line breaks in FASTA header literals except an
optional final LF, reject non-final FASTA header literals without LF, reject line breaks in sequence
exceptions and quality content, reject FASTA sequence lines starting with `>`, and reject FASTQ
sequence lines starting with `+` or `-`.

Encoding compresses one block at a time in memory; compression threads operate on separate blocks.
Decompression, verification, and extraction are sequential. Extraction materializes the selected
record, so an oversized record can require memory proportional to its size.

Formal modeling covers only pure codec helper properties: canonical base code and 2-bit packing
roundtrips for bounded inputs, line-search and terminator classification for short slices, single
exception routing, raw-block decode exactness, codec-id classification, and stream-budget and
chunk-sizing helpers. Full FASTA/FASTQ encoding and decoding, RLE quality decoding, exception-stream
decoding from bytes, stream scanners, CRC32C and BLAKE3, decompression, archive I/O, command-line
parser internals, and caller-supplied C callbacks are not formally modeled; they rely on tests,
fuzzing, and caller contracts. No external security audit is claimed.
