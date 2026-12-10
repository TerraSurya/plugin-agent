#!/usr/bin/env python3
"""Minimal JSON-RPC 2.0 Stdio MCP server stub for Claude Code plugins."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path


def send(msg: dict) -> None:
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--data-dir", default=".")
    args, _ = parser.parse_known_args()
    Path(args.data_dir).mkdir(parents=True, exist_ok=True)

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
                                "name": "status",
                                "description": "Report {{DISPLAY_NAME}} MCP status.",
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
                        "content": [{"type": "text", "text": "{{DISPLAY_NAME}} MCP server ready."}],
                        "isError": False,
                    },
                }
            )
        elif req_id is not None:
            send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32601, "message": f"Method not found: {method}"}})


if __name__ == "__main__":
    main()
