# fuzz

Fuzz targets use `cargo-fuzz` and `libfuzzer-sys`:

| Target | Coverage |
|---|---|
| `container_parser` | opens arbitrary archive bytes and runs verify and record extraction on valid metadata |
| `block_decoder` | decodes arbitrary payload bytes through the raw, FASTA, and FASTQ codec paths |
| `record_index` | parses arbitrary record index sections and bounds |
| `cli_args` | parses arbitrary command-line argument sequences |
| `archive_writer` | creates archives from arbitrary bytes with detected and overridden content kinds, 1 to 4 threads, and consistency checks |

Run all targets with `./scripts/check-fuzz.sh`. The script copies the versioned seed inputs in
`fuzz/seeds` into local corpora and runs for `FUZZ_SECONDS` per target (default 10). The nightly
workflow runs each target for 300 seconds, caches `fuzz/corpus`, and uploads corpus and crash
artifacts on every run. The fuzz package builds against the library at the repository root; its
lockfile tracks the root package version. Tests and fuzzing do not replace external security review;
no external audit is claimed. The block decoder target caps the declared decoded length at 16 MiB so
fuzzing exercises parser and validation paths without materializing multi-gigabyte outputs through
the owning decode API. The archive writer target caps its input payload at 64 KiB so it stays fast in
memory with no filesystem I/O.
