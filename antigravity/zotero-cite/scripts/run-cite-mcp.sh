#!/bin/sh
set -eu

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
PLUGIN_ROOT="$(CDPATH= cd -- "${SCRIPT_DIR}/.." && pwd)"
PLUGIN_DATA="${1:-${HOME}/.local/share/zotero-cite}"
mkdir -p "${PLUGIN_DATA}"
export ZOTERO_CITE_DATA_DIR="${PLUGIN_DATA}"

# Load ~/.env safely if present and ZOTERO_API_KEY is not already injected by auth.json
if [ -z "${ZOTERO_API_KEY:-}" ] && [ -f "${HOME}/.env" ]; then
  val="$(grep -E '^ZOTERO_API_KEY=' "${HOME}/.env" 2>/dev/null | tail -n 1 | cut -d= -f2- || true)"
  if [ -n "${val}" ]; then
    export ZOTERO_API_KEY="${val}"
  fi
fi

UV_PY="${HOME}/.local/share/uv/tools/zotero-mcp-server/bin/python"
if [ -x "${UV_PY}" ]; then
  exec "${UV_PY}" "${PLUGIN_ROOT}/server/zotero_cite_mcp.py"
fi

if command -v uv >/dev/null 2>&1; then
  exec uv run --with fastmcp python3 "${PLUGIN_ROOT}/server/zotero_cite_mcp.py"
fi

exec python3 "${PLUGIN_ROOT}/server/zotero_cite_mcp.py"
