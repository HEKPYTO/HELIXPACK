# archive

- [writer.rs](writer.rs) implements `Archive::create`. It detects FASTA input by a leading `>` byte and
  FASTQ input by a leading `@` byte. FASTA blocks split at line boundaries with an 8 MiB target;
  FASTQ blocks split at record boundaries; generic input splits into 8 MiB raw chunks. It writes the
  selected block codec, builds the FASTA or FASTQ record index, and closes the footer with the BLAKE3
  digest of the original stream. Bytes after a malformed FASTQ record are stored in raw blocks.
  Archive output is independent of the thread option; this release accepts the option but compresses
  on one thread.
- [reader.rs](reader.rs) implements `Archive::open`, `verify`, `read_record`, `records`,
  `decompress_to`, and metadata accessors. Opening validates the canonical layout, metadata CRC32C,
  block table, and record index. Verification checks every block CRC32C, decodes every block, checks
  the footer digest, and validates the FASTA or FASTQ record index against decoded content. Record
  extraction reads only blocks that overlap the selected record.

The writer writes to the supplied `Write` sink. The CLI wraps file output in an atomic temporary file
and rename to prevent partial output on failure.
