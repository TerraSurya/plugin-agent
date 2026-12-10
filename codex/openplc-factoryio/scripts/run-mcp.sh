#!/bin/sh
set -eu

source_root=${OPENPLC_FACTORYIO_SOURCE:-}
if [ -z "$source_root" ]; then
    source_file="${XDG_CONFIG_HOME:-$HOME/.config}/openplc-factoryio/codex-source"
    if [ -n "${PLUGIN_DATA:-}" ] && [ -r "$PLUGIN_DATA/source-path" ]; then
        source_file="$PLUGIN_DATA/source-path"
    fi
    if [ -r "$source_file" ]; then
        IFS= read -r source_root < "$source_file" || [ -n "$source_root" ]
    fi
fi
if [ -z "$source_root" ]; then
    script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
    case "$script_dir" in
        */codex/openplc-factoryio/scripts)
            source_root="${script_dir%/codex/openplc-factoryio/scripts}/antigravity/openplc-factoryio"
            ;;
    esac
fi

case "$source_root" in
    /*) ;;
    *)
        printf '%s\n' 'OpenPLC MCP: configure the absolute trusted source in codex-source or OPENPLC_FACTORYIO_SOURCE.' >&2
        exit 1
        ;;
esac

if [ ! -f "$source_root/scripts/run-mcp.sh" ]; then
    printf 'OpenPLC MCP: no source launcher at %s/scripts/run-mcp.sh.\n' "$source_root" >&2
    exit 1
fi

if [ ! -f "$source_root/mcp-server/dist/index.js" ]; then
    printf 'OpenPLC MCP: build the source server first with npm ci and npm run build in %s/mcp-server.\n' "$source_root" >&2
    exit 1
fi

exec sh "$source_root/scripts/run-mcp.sh" "$@"
