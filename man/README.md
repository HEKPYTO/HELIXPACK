# man

[helixpack.1](helixpack.1) is the HelixPack 0.1.1 manual page for the command-line interface. It
documents the `compress`, `decompress`, `test`, `info`, `list`, and `extract` commands, their
options, exit codes, and examples. The page notes that `-t` and `--threads` are accepted but the
current release compresses on one thread.

Install it with `install -Dm644 man/helixpack.1 /usr/local/share/man/man1/helixpack.1` or copy it
into the target system's man directory.
