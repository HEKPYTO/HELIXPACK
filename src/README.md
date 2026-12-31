# Source layout

The crate exposes a library and a `helixpack` binary.

| Module | Responsibility |
|---|---|
| [format](format/README.md) | v1 constants, header, block table, record index, footer, varints, metadata checksum coverage |
| [codec](codec/README.md) | raw, FASTA stream, and FASTQ stream block codecs |
| [archive](archive/README.md) | writer, reader, verifier, record access |
| [cli](cli/README.md) | command line parsing, atomic file output, exit codes |
| [ffi](ffi.rs) | C ABI for open, list, extract, and close |
| [error](error/README.md) | typed errors and exit code mapping |

`src/lib.rs` wires the modules and denies unsafe code outside the FFI module, and denies panic,
unwrap, and expect in library code. `src/main.rs` delegates to the CLI entry point.
