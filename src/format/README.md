# format

[mod.rs](mod.rs) implements the byte layout defined by archive format version 1.0.

- Header encoding and validation: magic `HLXPACK\0`, version 1.0, flags, content kind, reserved bytes.
- Block table entries: source offset, raw length, stored length, CRC32C, codec id.
- Record index entries: source offset, source length, name length, raw name bytes.
- Footer: magic `HLXPEND\0`, metadata CRC32C, section offsets and counts, original length, BLAKE3 digest.
- Minimal unsigned LEB128 varints with overflow and non-minimal encoding rejection.
- Metadata CRC32C coverage over the header, block table, record index, and footer tail.

`ContentKind` distinguishes generic byte streams from FASTA streams. FASTQ and FASTQ stream codec ids
are reserved in v1 and rejected by readers that do not implement them.
