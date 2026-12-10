#!/usr/bin/env python3
"""Zero-dependency JSON-RPC 2.0 Stdio MCP server for the Tier-1 Master Meta-Builder."""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

SCRIPTS_DIR = Path(__file__).resolve().parent
PLUGIN_ROOT = SCRIPTS_DIR.parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

from audit_builders import audit_platform_builder, list_platform_builders  # noqa: E402

TOOLS: list[dict[str, Any]] = [
    {
        "name": "list_platform_builders",
        "description": "List all 4 Tier-2 Platform Plugin Builders, their hidden builder paths, templates, and app plugins in each workspace.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
        "annotations": {"readOnlyHint": True, "idempotentHint": True},
    },
    {
        "name": "audit_platform_builder",
        "description": "Validate and run unit test suites for one or all Tier-2 Platform Plugin Builders.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "platform": {
                    "type": "string",
                    "enum": ["all", "antigravity", "codex", "opencode", "claude-code"],
                },
                "strict": {"type": "boolean"},
                "run_tests": {"type": "boolean"},
            },
            "additionalProperties": False,
        },
        "annotations": {"readOnlyHint": True, "idempotentHint": True},
    },
    {
        "name": "get_architecture_guide",
        "description": "Read the 2-Tier Master Meta-Builder -> Platform Builders -> In-Folder App Plugins architecture specification.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
        "annotations": {"readOnlyHint": True, "idempotentHint": True},
    },
]


def _call_tool(name: str, args: dict[str, Any]) -> dict[str, Any]:
    if name == "list_platform_builders":
        payload: Any = {"builders": list_platform_builders()}
    elif name == "audit_platform_builder":
        payload = audit_platform_builder(
            platform=str(args.get("platform", "all")),
            strict=bool(args.get("strict", True)),
            run_tests=bool(args.get("run_tests", True)),
        )
    elif name == "get_architecture_guide":
        guide = (PLUGIN_ROOT / "skills" / "manage-platform-builders" / "SKILL.md").read_text(encoding="utf-8")
        payload = {"guide": guide}
    else:
        raise ValueError(f"Unknown tool: {name}")

    return {
        "content": [{"type": "text", "text": json.dumps(payload, indent=2)}],
        "structuredContent": payload,
        "isError": False,
    }


def _send(msg: dict[str, Any]) -> None:
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


def main() -> int:
    for line in sys.stdin:
        raw = line.strip()
        if not raw:
            continue
        try:
            req = json.loads(raw)
        except json.JSONDecodeError as exc:
            _send({"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": f"Parse error: {exc}"}})
            continue

        req_id = req.get("id")
        method = req.get("method", "")
        params = req.get("params") or {}

        if req_id is None and method.startswith("notifications/"):
            continue

        try:
            if method == "initialize":
                result: Any = {
                    "protocolVersion": "2025-03-26",
                    "capabilities": {"tools": {"listChanged": False}},
                    "serverInfo": {"name": "meta-builder", "version": "1.0.0"},
                }
            elif method == "ping":
                result = {}
            elif method == "tools/list":
                result = {"tools": TOOLS}
            elif method == "tools/call":
                result = _call_tool(str(params.get("name", "")), dict(params.get("arguments") or {}))
            else:
                _send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32601, "message": f"Method not found: {method}"}})
                continue
            if req_id is not None:
                _send({"jsonrpc": "2.0", "id": req_id, "result": result})
        except Exception as exc:
            if req_id is not None:
                if method == "tools/call":
                    _send(
                        {
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": {"content": [{"type": "text", "text": str(exc)}], "isError": True},
                        }
                    )
                else:
                    _send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": str(exc)}})
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
