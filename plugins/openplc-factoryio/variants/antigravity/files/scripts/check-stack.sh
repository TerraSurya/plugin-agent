#!/bin/sh
set -eu

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
PLUGIN_ROOT="$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd)"
USER_NAME="${USER:-$(id -un 2>/dev/null || echo user)}"

if [ -f "${HOME}/.config/openplc-factoryio/config.env" ]; then
  set -a
  # shellcheck disable=SC1091
  . "${HOME}/.config/openplc-factoryio/config.env"
  set +a
fi

RUNTIME_HOST="${OPENPLC_RUNTIME_HOST:-127.0.0.1}"
RUNTIME_PORT="${OPENPLC_RUNTIME_PORT:-8443}"
WEB_API_URL="${FACTORYIO_WEB_API_URL:-http://127.0.0.1:7410}"

echo "=== OpenPLC & Factory I/O Stack Diagnostics ==="

# 1. Node & MCP build
NODE_PATH=""
for candidate in \
  "$(command -v node 2>/dev/null || true)" \
  "${HOME}/.local/share/fnm/aliases/default/bin/node" \
  "${HOME}/.nvm/current/bin/node" \
  "/usr/bin/node"
do
  if [ -n "$candidate" ] && [ -x "$candidate" ]; then
    NODE_PATH="$candidate"
    break
  fi
done
echo "[node] ${NODE_PATH:-MISSING}"
if [ -f "${PLUGIN_ROOT}/mcp-server/dist/index.js" ]; then
  echo "[mcp_build] READY (${PLUGIN_ROOT}/mcp-server/dist/index.js)"
else
  echo "[mcp_build] MISSING (run: cd ${PLUGIN_ROOT}/mcp-server && npm install && npm run build)"
fi

# 2. OpenPLC Editor CLI
CLI_BIN="${OPENPLC_CLI_BIN:-${HOME}/.local/bin/openplc-cli}"
if [ -x "$CLI_BIN" ]; then
  echo "[openplc_cli] READY ($CLI_BIN)"
else
  echo "[openplc_cli] MISSING ($CLI_BIN)"
fi

# 3. OpenPLC Runtime v4 (:8443 & :502)
if command -v curl >/dev/null 2>&1 && curl -sk --max-time 2 "https://${RUNTIME_HOST}:${RUNTIME_PORT}/api/get-users-info" >/dev/null 2>&1; then
  echo "[openplc_runtime_https] REACHABLE (https://${RUNTIME_HOST}:${RUNTIME_PORT})"
else
  echo "[openplc_runtime_https] UNREACHABLE (https://${RUNTIME_HOST}:${RUNTIME_PORT})"
fi

modbus_reachable() {
  if command -v python3 >/dev/null 2>&1; then
    python3 -c 'import socket, sys; s = socket.create_connection((sys.argv[1], 502), 2); s.close()' "$RUNTIME_HOST" >/dev/null 2>&1
  elif [ -n "$NODE_PATH" ]; then
    "$NODE_PATH" -e 'const net=require("net"),s=net.createConnection({host:process.argv[1],port:502,timeout:2000});s.on("connect",()=>{s.destroy();process.exit(0)});s.on("timeout",()=>{s.destroy();process.exit(1)});s.on("error",()=>process.exit(1));' "$RUNTIME_HOST" >/dev/null 2>&1
  elif command -v nc >/dev/null 2>&1; then
    case "$RUNTIME_HOST" in
      -*) return 1 ;;
    esac
    nc -z -w 2 "$RUNTIME_HOST" 502 >/dev/null 2>&1
  else
    return 1
  fi
}

if modbus_reachable; then
  echo "[openplc_runtime_modbus] REACHABLE (${RUNTIME_HOST}:502)"
else
  echo "[openplc_runtime_modbus] UNREACHABLE (${RUNTIME_HOST}:502)"
fi

if [ -n "${OPENPLC_USER:-}" ] && [ -n "${OPENPLC_PASSWORD:-}" ]; then
  echo "[openplc_credentials] CONFIGURED (OPENPLC_USER=${OPENPLC_USER})"
else
  echo "[openplc_credentials] NOT SET (copy config.env.example -> ~/.config/openplc-factoryio/config.env)"
fi

# 4. Factory I/O launcher, scenes & Web API
FIO_BIN="${FACTORYIO_BIN:-${HOME}/Workspace/tools/factory-io/run-factory-io.sh}"
[ -x "$FIO_BIN" ] || FIO_BIN="${HOME}/.local/bin/factoryio"
if [ -x "$FIO_BIN" ]; then
  echo "[factoryio_bin] READY ($FIO_BIN)"
else
  echo "[factoryio_bin] MISSING ($FIO_BIN)"
fi

FIO_DIR="${FACTORYIO_DIR:-${HOME}/Workspace/tools/factory-io/app/Factory IO}"
if [ -d "${FIO_DIR}/Scenes" ]; then
  echo "[factoryio_scenes] READY (${FIO_DIR}/Scenes)"
else
  echo "[factoryio_scenes] MISSING (${FIO_DIR}/Scenes)"
fi

if pgrep -f 'Factory IO\.exe' >/dev/null 2>&1; then
  echo "[factoryio_process] RUNNING"
else
  echo "[factoryio_process] STOPPED"
fi

if command -v curl >/dev/null 2>&1 && curl -fsS --max-time 2 "${WEB_API_URL}/api/tags" >/dev/null 2>&1; then
  echo "[factoryio_web_api] REACHABLE (${WEB_API_URL})"
else
  echo "[factoryio_web_api] UNREACHABLE (${WEB_API_URL})"
fi

# 5. Screenshot backends
SHOT_BACKENDS=""
for tool in maim import grim xdotool; do
  if command -v "$tool" >/dev/null 2>&1; then
    SHOT_BACKENDS="${SHOT_BACKENDS} ${tool}"
  fi
done
echo "[screenshot_tools]${SHOT_BACKENDS:- NONE}"
echo "[display_session] XDG_SESSION_TYPE=${XDG_SESSION_TYPE:-unknown} DISPLAY=${DISPLAY:-unset} WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-unset}"
