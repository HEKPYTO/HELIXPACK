# completions

Shell completion files for the HelixPack 0.2.0 command-line interface:

| File | Shell | Install location |
|---|---|---|
| `helixpack.bash` | Bash | `/usr/share/bash-completion/completions/helixpack` |
| `_helixpack` | Zsh | a directory in `fpath`, named `_helixpack` |
| `helixpack.fish` | Fish | `~/.config/fish/completions/helixpack.fish` |

All three complete the six commands and their options, including `extract` selectors and output
flags. The `compress` completion includes `-t` and `--threads` for deterministic compression with 1
to 256 threads and byte-identical output across thread counts.
