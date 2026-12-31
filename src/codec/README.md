# codec

[mod.rs](mod.rs) dispatches block decoding by codec id.

- Codec 0 stores raw bytes and requires stored and raw lengths to match.
- Codec 1 is the FASTA stream codec defined by format v1.
- Codec 2 is reserved for the FASTQ stream codec.

Unknown codec ids fail with an unsupported-codec error. Codec 1 payloads are decoded by the FASTA
stream codec implementation when it lands; until then a codec 1 block returns an unsupported-codec
error.
