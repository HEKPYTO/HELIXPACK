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
