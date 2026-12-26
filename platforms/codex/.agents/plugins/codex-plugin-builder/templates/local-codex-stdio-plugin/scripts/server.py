#!/usr/bin/env python3
"""Minimal JSON-RPC 2.0 Stdio MCP server stub for local Codex plugins."""

import json
import sys


def send(msg: dict) -> None:
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


def main() -> None:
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
                        "capabilities": {"tools": {"listChanged": False}},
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
                                "name": "health",
                                "description": "Check local {{DISPLAY_NAME}} MCP status.",
                                "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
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
                        "content": [{"type": "text", "text": "{{DISPLAY_NAME}} local MCP server is healthy."}],
                        "isError": False,
                    },
                }
            )
        elif req_id is not None:
            send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32601, "message": f"Method not found: {method}"}})


if __name__ == "__main__":
    main()
