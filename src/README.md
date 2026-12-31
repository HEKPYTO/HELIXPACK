# Source layout

The crate exposes a library and a `helixpack` binary.

| Module | Responsibility |
|---|---|
| [format](format/README.md) | v1 constants, header, block table, record index, footer, varints, metadata checksum coverage |
| [codec](codec/README.md) | block codec dispatch and raw codec |
| [archive](archive/README.md) | writer, reader, verifier, record access |
| [cli](cli/README.md) | command line parsing, atomic file output, exit codes |
| [error](error/README.md) | typed errors and exit code mapping |

`src/lib.rs` wires the modules and forbids unsafe code, panic, unwrap, and expect in library code.
`src/main.rs` delegates to the CLI entry point.
