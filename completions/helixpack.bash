_helixpack() {
    local cur prev command flags
    cur="${COMP_WORDS[COMP_CWORD]}"
    prev="${COMP_WORDS[COMP_CWORD - 1]}"
    if [ "$COMP_CWORD" -eq 1 ]; then
        COMPREPLY=( $(compgen -W "compress decompress test info list extract --help --version" -- "$cur") )
        return 0
    fi
    command="${COMP_WORDS[1]}"
    if [ "$prev" = "--record" ] || [ "$prev" = "--ordinal" ] || [ "$prev" = "-t" ] || [ "$prev" = "--threads" ]; then
        COMPREPLY=()
        return 0
    fi
    if [ "$prev" = "-o" ] || [ "$prev" = "--output" ]; then
        COMPREPLY=( $(compgen -f -- "$cur") )
        return 0
    fi
    if [[ "$cur" != -* ]]; then
        COMPREPLY=( $(compgen -f -- "$cur") )
        return 0
    fi
    case "$command" in
        compress)
            flags="-t --threads -o --output --help"
            ;;
        decompress)
            flags="-o --output --help"
            ;;
        test|list)
            flags="--help"
            ;;
        info)
            flags="--json --help"
            ;;
        extract)
            flags="--record --ordinal -o --output --stdout --help"
            ;;
        *)
            flags=""
            ;;
    esac
    COMPREPLY=( $(compgen -W "$flags" -- "$cur") )
}
complete -F _helixpack helixpack
