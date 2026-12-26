#!/usr/bin/env python3
"""Minimal MCP App (SEP-1865 ui://) Stdio MCP server stub."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

APP_URI = "ui://{{PLUGIN_NAME}}/app.html"


def send(msg: dict) -> None:
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--data-dir", default=".")
    args, _ = parser.parse_known_args()
    Path(args.data_dir).mkdir(parents=True, exist_ok=True)
    html_path = Path(__file__).resolve().parent.parent / "ui" / "app.html"

    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        req = json.loads(line)
        req_id = req.get("id")
        method = req.get("method", "")
        if method == "initialize":
            send(
                {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "protocolVersion": "2025-03-26",
                        "capabilities": {
                            "tools": {"listChanged": False},
                            "resources": {"listChanged": False},
                        },
                        "serverInfo": {"name": "{{PLUGIN_NAME}}", "version": "0.1.0"},
                    },
                }
            )
        elif method == "ping" and req_id is not None:
            send({"jsonrpc": "2.0", "id": req_id, "result": {}})
        elif method == "tools/list" and req_id is not None:
            send(
                {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "tools": [
                            {
                                "name": "open_view",
                                "description": "Open the {{DISPLAY_NAME}} MCP App UI.",
                                "inputSchema": {"type": "object", "properties": {}},
                                "_meta": {
                                    "ui": {"resourceUri": APP_URI},
                                    "com.google.antigravity/ui": {
                                        "entrypoints": [
                                            {"type": "aux_pane", "title": "{{DISPLAY_NAME}}"}
                                        ]
                                    },
                                },
                            }
                        ]
                    },
                }
            )
        elif method == "tools/call" and req_id is not None:
            send(
                {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "content": [{"type": "text", "text": "Rendered {{DISPLAY_NAME}} view."}],
                        "structuredContent": {"plugin": "{{PLUGIN_NAME}}", "ready": True},
                        "isError": False,
                    },
                }
            )
        elif method == "resources/list" and req_id is not None:
            send(
                {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "resources": [
                            {
                                "uri": APP_URI,
                                "name": "{{DISPLAY_NAME}} App",
                                "mimeType": "text/html;profile=mcp-app",
                            }
                        ]
                    },
                }
            )
        elif method == "resources/read" and req_id is not None:
            send(
                {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "contents": [
                            {
                                "uri": APP_URI,
                                "mimeType": "text/html;profile=mcp-app",
                                "text": html_path.read_text(encoding="utf-8"),
                            }
                        ]
                    },
                }
            )
        elif req_id is not None:
            send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32601, "message": f"Method not found: {method}"}})


if __name__ == "__main__":
    main()
