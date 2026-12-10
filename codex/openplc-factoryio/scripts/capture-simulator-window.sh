#!/bin/sh
set -eu

if [ -z "${DISPLAY:-}" ] || ! command -v xdotool >/dev/null 2>&1; then
    printf '%s\n' 'Factory I/O screenshot requires an X11 or XWayland display and xdotool.' >&2
    exit 1
fi

window=$(xdotool search --onlyvisible --name '^Factory I/O( |$)' 2>/dev/null || true)
case "$window" in
    ''|*[!0-9]*)
        printf '%s\n' 'Factory I/O screenshot requires exactly one visible simulator window.' >&2
        exit 1
        ;;
esac

pid=$(xdotool getwindowpid "$window" 2>/dev/null || true)
case "$pid" in
    ''|*[!0-9]*)
        printf '%s\n' 'Factory I/O screenshot could not determine the simulator window owner.' >&2
        exit 1
        ;;
esac

if ! pgrep -f 'Factory IO\.exe' | grep -Fxq "$pid"; then
    printf '%s\n' 'Factory I/O screenshot window owner is not a simulator process.' >&2
    exit 1
fi

if ! command -v import >/dev/null 2>&1; then
    printf '%s\n' 'Factory I/O screenshot requires ImageMagick import.' >&2
    exit 1
fi
exec import -window "$window" png:-
