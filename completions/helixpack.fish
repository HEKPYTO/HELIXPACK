complete -c helixpack -f -n '__fish_use_subcommand' -a compress -d 'Create an archive'
complete -c helixpack -f -n '__fish_use_subcommand' -a decompress -d 'Verify and restore original bytes'
complete -c helixpack -f -n '__fish_use_subcommand' -a test -d 'Verify checksums, digest, and record index'
complete -c helixpack -f -n '__fish_use_subcommand' -a info -d 'Print archive metadata'
complete -c helixpack -f -n '__fish_use_subcommand' -a list -d 'List records'
complete -c helixpack -f -n '__fish_use_subcommand' -a extract -d 'Extract one record'

complete -c helixpack -f -n '__fish_seen_subcommand_from compress' -s t -l threads -r -d 'Thread count (1 to 256, deterministic output)'
complete -c helixpack -f -n '__fish_seen_subcommand_from compress' -s o -l output -r -F -d 'Output file'

complete -c helixpack -f -n '__fish_seen_subcommand_from decompress' -s o -l output -r -F -d 'Output file'

complete -c helixpack -f -n '__fish_seen_subcommand_from info' -l json -d 'Machine-readable JSON output'

complete -c helixpack -f -n '__fish_seen_subcommand_from extract' -l record -r -d 'Record name'
complete -c helixpack -f -n '__fish_seen_subcommand_from extract' -l ordinal -r -d 'Zero-based record ordinal'
complete -c helixpack -f -n '__fish_seen_subcommand_from extract' -s o -l output -r -F -d 'Output file'
complete -c helixpack -f -n '__fish_seen_subcommand_from extract' -l stdout -d 'Write record to standard output'

complete -c helixpack -n '__fish_seen_subcommand_from compress decompress test info list extract' -F
