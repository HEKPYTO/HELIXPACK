# archive

- [writer.rs](writer.rs) implements `Archive::create`. It detects FASTA input by a leading `>` byte,
  splits blocks at line boundaries with an 8 MiB target, writes raw blocks, builds the FASTA record
  index, and closes the footer with the BLAKE3 digest of the original stream. Archive output is
  independent of the thread option.
- [reader.rs](reader.rs) implements `Archive::open`, `verify`, `read_record`, `records`,
  `decompress_to`, and metadata accessors. Opening validates the canonical layout, metadata CRC32C,
  block table, and record index. Verification checks every block CRC32C, decodes every block, checks
  the footer digest, and validates the FASTA record index against decoded content. Record extraction
  reads only blocks that overlap the selected record.

The writer writes to the supplied `Write` sink. The CLI wraps file output in an atomic temporary file
and rename to prevent partial output on failure.
