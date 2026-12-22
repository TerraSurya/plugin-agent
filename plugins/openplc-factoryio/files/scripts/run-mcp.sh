#!/bin/sh
set -eu

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
PLUGIN_ROOT="$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd -P)"
PLUGIN_DATA="${1:-${PLUGIN_DATA:-}}"
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/openplc-factoryio"

source_root=${OPENPLC_FACTORYIO_SOURCE:-}
if [ -z "$source_root" ] && [ -n "$PLUGIN_DATA" ] && [ -r "$PLUGIN_DATA/source-path" ]; then
  IFS= read -r source_root < "$PLUGIN_DATA/source-path" || [ -n "$source_root" ]
fi
if [ -z "$source_root" ] && [ ! -f "$PLUGIN_ROOT/mcp-server/dist/index.js" ] && [ -r "$CONFIG_DIR/codex-source" ]; then
  IFS= read -r source_root < "$CONFIG_DIR/codex-source" || [ -n "$source_root" ]
fi

source_root=${source_root:-$PLUGIN_ROOT}
case "$source_root" in
  /*) ;;
  *)
    printf '%s\n' 'OpenPLC MCP: OPENPLC_FACTORYIO_SOURCE must name an absolute trusted plugin directory.' >&2
    exit 1
    ;;
esac

server_dir="$source_root/mcp-server"
if [ -f "$source_root/files/mcp-server/package.json" ]; then
  server_dir="$source_root/files/mcp-server"
elif [ ! -d "$server_dir" ] && [ -f "$source_root/package.json" ]; then
  server_dir="$source_root"
fi
if [ ! -f "$server_dir/dist/index.js" ]; then
  printf 'OpenPLC MCP: clone & build https://github.com/setyanoegraha/openplc-factoryio-mcp locally, then set OPENPLC_FACTORYIO_SOURCE to that directory (checked %s/dist/index.js).\n' "$server_dir" >&2
  exit 1
fi

load_env_file() {
  env_file="$1"
  if [ -f "$env_file" ]; then
    set -a
    # shellcheck disable=SC1090
    . "$env_file"
    set +a
  fi
}

# Load user-level then plugin-data config.env overrides if present
load_env_file "${HOME}/.config/openplc-factoryio/config.env"
if [ "$CONFIG_DIR" != "${HOME}/.config/openplc-factoryio" ]; then
  load_env_file "$CONFIG_DIR/config.env"
fi
if [ -n "$PLUGIN_DATA" ]; then
  load_env_file "${PLUGIN_DATA}/config.env"
fi

# Resolve Node.js binary across PATH and common fnm/nvm locations
resolve_node() {
  if command -v node >/dev/null 2>&1; then
    command -v node
    return 0
  fi
  for candidate in \
    "${HOME}/.local/share/fnm/aliases/default/bin/node" \
    "${HOME}/.nvm/current/bin/node" \
    "/usr/local/bin/node" \
    "/usr/bin/node"
  do
    if [ -x "$candidate" ]; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

NODE_BIN="$(resolve_node || true)"
if [ -z "$NODE_BIN" ]; then
  echo "openplc-factoryio MCP error: Node.js binary not found on PATH or standard fnm/nvm paths." >&2
  exit 1
fi

USER_NAME="${USER:-$(id -un 2>/dev/null || echo user)}"

if [ -z "${OPENPLC_WORKSPACE_ROOT:-}" ]; then
  if [ -d "${HOME}/Workspace" ]; then
    export OPENPLC_WORKSPACE_ROOT="${HOME}/Workspace"
  elif [ -d "${HOME}/Projects" ]; then
    export OPENPLC_WORKSPACE_ROOT="${HOME}/Projects"
  fi
fi

if [ -z "${OPENPLC_CLI_BIN:-}" ] && [ -x "${HOME}/.local/bin/openplc-cli" ]; then
  export OPENPLC_CLI_BIN="${HOME}/.local/bin/openplc-cli"
fi

if [ -z "${OPENPLC_USER_DATA:-}" ] && [ -d "${HOME}/.config/open-plc-editor" ]; then
  export OPENPLC_USER_DATA="${HOME}/.config/open-plc-editor"
fi

if [ -z "${FACTORYIO_BIN:-}" ]; then
  if [ -x "${HOME}/Workspace/tools/factory-io/run-factory-io.sh" ]; then
    export FACTORYIO_BIN="${HOME}/Workspace/tools/factory-io/run-factory-io.sh"
  elif [ -x "${HOME}/.local/bin/factoryio" ]; then
    export FACTORYIO_BIN="${HOME}/.local/bin/factoryio"
  fi
fi

if [ -z "${FACTORYIO_DIR:-}" ]; then
  if [ -d "${HOME}/Workspace/tools/factory-io/app/Factory IO" ]; then
    export FACTORYIO_DIR="${HOME}/Workspace/tools/factory-io/app/Factory IO"
  elif [ -d "${HOME}/Applications/Factory IO" ]; then
    export FACTORYIO_DIR="${HOME}/Applications/Factory IO"
  fi
fi

if [ -z "${FACTORYIO_PREFIX_DOCS:-}" ]; then
  if [ -d "${HOME}/Workspace/tools/factory-io/pfx/drive_c/users/${USER_NAME}/Documents/Factory IO" ]; then
    export FACTORYIO_PREFIX_DOCS="${HOME}/Workspace/tools/factory-io/pfx/drive_c/users/${USER_NAME}/Documents/Factory IO"
  elif [ -d "${HOME}/Documents/Factory IO" ]; then
    export FACTORYIO_PREFIX_DOCS="${HOME}/Documents/Factory IO"
  fi
fi

exec "$NODE_BIN" "$server_dir/dist/index.js"
