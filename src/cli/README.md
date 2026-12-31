# cli

[mod.rs](mod.rs) defines the `helixpack` command line with clap.

| Command | Behavior |
|---|---|
| `compress [-t N] [-o OUT] IN` | create an archive; writes to stdout when `-o` is omitted |
| `decompress [-o OUT] IN` | verify, then restore original bytes; writes to stdout when `-o` is omitted |
| `test IN` | verify block checksums, digest, and record index |
| `list IN` | print record ordinal, name, source offset, and source length as tab-separated lines |
| `info [--json] IN` | print or emit JSON for format version, content kind, sizes, block and record counts, digest |
| `extract --record NAME --stdout IN` | write the named record bytes to stdout |
| `extract --ordinal N -o OUT IN` | write the numbered record bytes to a file atomically |

File outputs use a temporary file in the destination directory and an atomic rename. Exit codes are 0
for success, 1 for corruption or I/O errors, and 2 for usage errors.
