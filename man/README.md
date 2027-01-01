# man

[helixpack.1](helixpack.1) is the HelixPack 0.2.0 manual page for the command-line interface. It
documents the `compress`, `decompress`, `test`, `info`, `list`, and `extract` commands, their
options, exit codes, limits, and examples. The page documents `-t` and `--threads` for deterministic
compression with 1 to 256 threads and byte-identical output across thread counts.

Install it with `install -Dm644 man/helixpack.1 /usr/local/share/man/man1/helixpack.1` or copy it
into the target system's man directory.
