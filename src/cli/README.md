# cli

[mod.rs](mod.rs) defines the `helixpack` command line with clap. [contract.rs](contract.rs) holds
pure command, error, and extraction selection rules: broken-pipe tolerance by command, exit-code
classification, extraction destination selection, and record or ordinal target selection.

| Command | Behavior |
|---|---|
| `compress [-t N] [-o OUT] IN` | create an archive; writes to stdout when `-o` is omitted |
| `decompress [-o OUT] IN` | verify, then restore original bytes; writes to stdout when `-o` is omitted |
| `test IN` | verify block checksums, digest, and record index |
| `list IN` | print record ordinal, name, source offset, and source length as tab-separated lines |
| `info [--json] IN` | print or emit JSON for format version, content kind, sizes, block and record counts, digest |
| `extract --record NAME --stdout IN` | write the named record bytes to stdout |
| `extract --ordinal N -o OUT IN` | write the numbered record bytes to a file atomically |

`compress -t N` uses 1 to 256 worker threads and defaults to 1. The thread count changes speed only:
archive bytes are identical for every valid count. Values outside 1 to 256 are usage errors (exit 2)
reported before input is read.

Regular file destinations use a temporary file in the destination directory and an atomic rename. For
an existing regular destination, the temp file preserves its permissions before the rename. The temp
file is synced before the rename, the parent directory is synced on Unix after the rename, and any
failure or panic removes the temp file while leaving an existing destination unchanged. An existing
directory destination returns an error.

A symlink destination is replaced by a new regular file through the same temporary file and atomic
rename. The symlink target is not modified, and no permissions are copied from the symlink. On Unix,
character devices and FIFOs are written directly without a temporary file. Other special destinations
such as sockets and block devices return an error.

`compress`, `decompress`, and `extract --stdout` exit 1 on a broken stdout pipe because output is
truncated. `list`, `info`, and `test` treat a broken stdout pipe as success. Exit codes are 0 for
success, 1 for corruption or I/O errors, and 2 for usage errors.

A failed `compress`, `decompress`, or `extract` to a path leaves no partial destination and preserves
an existing regular destination file. Archives are never modified in place. There is no repair
command; recovery means re-extracting or restoring from the original input or a verified copy. Only
`compress` uses worker threads; decompression, verification, and extraction are sequential. The CLI
accepts FASTA, FASTQ, and arbitrary byte streams only. FASTR and `.genz` archives are unsupported.
Supported release platforms are Linux x86-64 glibc and Linux arm64 glibc; other targets are
unsupported and not release-gated, and macOS, Windows, and musl artifacts are not provided. No
encryption, code signing, notarization, or incremental append is provided.
