#!/bin/sh
set -eu

PLUGIN_DATA="${1:-${HOME}/.local/share/zotero-cite}"
mkdir -p "${PLUGIN_DATA}"

# Load ~/.env safely if present and ZOTERO_API_KEY is not already injected
if [ -z "${ZOTERO_API_KEY:-}" ] && [ -f "${HOME}/.env" ]; then
  val="$(grep -E '^ZOTERO_API_KEY=' "${HOME}/.env" 2>/dev/null | tail -n 1 | cut -d= -f2- || true)"
  if [ -n "${val}" ]; then
    export ZOTERO_API_KEY="${val}"
  fi
fi

# Auto-detect whether Zotero Desktop Local API (localhost:23119) or SQLite is present;
# otherwise use Web API mode when ZOTERO_API_KEY is configured.
if [ -z "${ZOTERO_LOCAL:-}" ]; then
  if [ -f "${HOME}/Zotero/zotero.sqlite" ]; then
    export ZOTERO_LOCAL="true"
  elif [ -n "${ZOTERO_API_KEY:-}" ]; then
    export ZOTERO_LOCAL="false"
    # Auto-resolve ZOTERO_LIBRARY_ID via /keys/current if not explicitly set
    if [ -z "${ZOTERO_LIBRARY_ID:-}" ] && command -v python3 >/dev/null 2>&1; then
      uid="$(python3 -c '
import json, os, urllib.request
k = os.environ.get("ZOTERO_API_KEY", "")
req = urllib.request.Request("https://api.zotero.org/keys/current", headers={"Zotero-API-Key": k, "Zotero-API-Version": "3"})
try:
    with urllib.request.urlopen(req, timeout=4) as r:
        print(json.loads(r.read().decode()).get("userID", ""))
except Exception:
    pass
' 2>/dev/null || true)"
      if [ -n "${uid}" ]; then
        export ZOTERO_LIBRARY_ID="${uid}"
        export ZOTERO_LIBRARY_TYPE="${ZOTERO_LIBRARY_TYPE:-user}"
      fi
    fi
  else
    export ZOTERO_LOCAL="true"
  fi
fi

if [ -x "${HOME}/.local/bin/zotero-mcp" ]; then
  exec "${HOME}/.local/bin/zotero-mcp" serve
fi

if command -v zotero-mcp >/dev/null 2>&1; then
  exec zotero-mcp serve
fi

if command -v uvx >/dev/null 2>&1; then
  exec uvx --from zotero-mcp-server zotero-mcp serve
fi

echo "zotero-mcp binary not found; install via: uv tool install zotero-mcp-server" >&2
exit 1
