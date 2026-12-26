#!/bin/sh
set -eu
case "$1" in
  cli) printf '%s\n' starter ;;
  hook|mcp) exec jq --unbuffered -c --arg mode "$1" -f "$(dirname "$0")/protocol.jq" ;;
  *) exit 2 ;;
esac
