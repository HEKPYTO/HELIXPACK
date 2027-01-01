# fuzz

Fuzz targets use `cargo-fuzz` and `libfuzzer-sys`:

| Target | Coverage |
|---|---|
| `container_parser` | opens arbitrary archive bytes and runs verify and record extraction on valid metadata |
| `block_decoder` | decodes arbitrary payload bytes through the raw, FASTA, and FASTQ codec paths |
| `record_index` | parses arbitrary record index sections and bounds |
| `cli_args` | parses arbitrary command-line argument sequences |

Run all targets with `./scripts/check-fuzz.sh`. The script seeds local corpora from golden vectors
and runs for `FUZZ_SECONDS` per target (default 10). The nightly workflow runs each target for 300
seconds. The fuzz package builds against the library at the repository root and shares its version.
The block decoder target caps the declared decoded length at 16 MiB so fuzzing exercises parser and
validation paths without materializing multi-gigabyte outputs through the owning decode API.
