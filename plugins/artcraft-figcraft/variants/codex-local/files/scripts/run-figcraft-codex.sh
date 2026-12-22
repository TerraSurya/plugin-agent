#!/bin/sh
set -eu

default_agents_dir="${HOME:-}/Documents/ArtCraft/Agents"
if [ -n "${ARTCRAFT_READ_ROOT:-}" ]; then
    read_root=$ARTCRAFT_READ_ROOT
elif [ -n "${FIGCRAFT_READ_ROOT:-}" ]; then
    read_root=$FIGCRAFT_READ_ROOT
elif [ -n "${HOME:-}" ] && [ -d "$default_agents_dir" ]; then
    read_root=$default_agents_dir
else
    read_root=$PWD
fi

if [ -n "${ARTCRAFT_WRITE_ROOT:-}" ]; then
    write_root=$ARTCRAFT_WRITE_ROOT
elif [ -n "${FIGCRAFT_WRITE_ROOT:-}" ]; then
    write_root=$FIGCRAFT_WRITE_ROOT
elif [ -n "${HOME:-}" ] && [ -d "$default_agents_dir" ]; then
    write_root=$default_agents_dir
else
    write_root=$PWD
fi

for directory in "$read_root" "$write_root"; do
    case "$directory" in
        /*) test -d "$directory" && continue ;;
    esac
    printf '%s\n' "FigCraft folders must be existing absolute directories: $directory" >&2
    exit 2
done

if ! command -v figcraft-cli >/dev/null 2>&1; then
    printf '%s\n' 'FigCraft requires figcraft-cli on PATH.' >&2
    exit 1
fi

exec figcraft-cli mcp --when-closed headless \
    --automation-read-root "$read_root" \
    --automation-write-root "$write_root"
