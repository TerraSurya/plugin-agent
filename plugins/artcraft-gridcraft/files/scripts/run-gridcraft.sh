#!/bin/sh
set -eu

if [ "$#" -ne 2 ]; then
    printf '%s\n' 'GridCraft requires a read folder and a write folder.' >&2
    exit 2
fi

for directory in "$@"; do
    case "$directory" in
        /*) test -d "$directory" && continue ;;
    esac
    printf '%s\n' 'GridCraft folders must be existing absolute directories.' >&2
    exit 2
done

if ! command -v bwrap >/dev/null 2>&1; then
    printf '%s\n' 'GridCraft requires Bubblewrap (bwrap) to confine file access.' >&2
    exit 1
fi
if ! gridcraft=$(command -v gridcraft-cli); then
    printf '%s\n' 'GridCraft requires gridcraft-cli on PATH.' >&2
    exit 1
fi
gridcraft=$(realpath -- "$gridcraft")

exec bwrap \
    --unshare-all --die-with-parent --clearenv \
    --ro-bind /usr /usr --ro-bind-try /lib /lib --ro-bind-try /lib64 /lib64 \
    --ro-bind-try /etc/fonts /etc/fonts --dev /dev --tmpfs /tmp \
    --ro-bind "$gridcraft" /gridcraft-cli \
    --ro-bind "$1" /input --bind "$2" /output \
    --setenv HOME /tmp --setenv PATH /usr/bin \
    --chdir /input -- /gridcraft-cli mcp
