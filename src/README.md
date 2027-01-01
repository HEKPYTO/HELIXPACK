# Source layout

`Cargo.toml` defines the `helixpack` library with `rlib` and `staticlib` crate types, plus the
`helixpack` binary. [lib.rs](lib.rs) is the library root and [main.rs](main.rs) delegates to the CLI.
[ffi.rs](ffi.rs) exports the C ABI for [include/helixpack.h](../include/helixpack.h) and
`libhelixpack.a`.

| Module | Responsibility |
|---|---|
| [format](format/README.md) | Normative format v1 contract: layout, varints, checksums, codecs, validation, limits, and interoperability |
| [codec](codec/README.md) | raw, FASTA stream, and FASTQ stream block codecs |
| [archive](archive/README.md) | writer, reader, verifier, record access, layout validation helpers |
| [cli](cli/README.md) | command line parsing, atomic file output, exit codes, command and error contract helpers |
| [ffi](ffi.rs) | C ABI for open, list, extract, and close with mutex-serialized access, owned list snapshots, and contract helpers |
| [error](error/README.md) | typed errors and exit code mapping |

`lib.rs` wires the modules and denies unsafe code outside the FFI module, and denies panic, unwrap,
and expect in library code. `main.rs` delegates to the CLI entry point.

## Dependencies

Runtime crates:

| Crate | Use |
|---|---|
| `blake3` | BLAKE3 footer digest of the original stream |
| `crc32c` | CRC32C checksums for blocks and metadata |
| `clap` | Command-line argument parsing |

Tests use `serde_json` to validate JSON output and `tempfile` to create isolated test directories.
These two crates are development dependencies only.

HelixPack requires Rust 1.88 or newer with Cargo. It is CPU only and needs no Python or JavaScript
runtime. Third-party dependency licenses for supported Linux release archives are listed in
[THIRD_PARTY_NOTICES](../THIRD_PARTY_NOTICES).
