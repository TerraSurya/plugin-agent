#!/usr/bin/env python3
"""Zero-dependency JSON-RPC 2.0 Stdio MCP server for the Antigravity Plugin Builder."""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

SCRIPTS_DIR = Path(__file__).resolve().parent
PLUGIN_ROOT = SCRIPTS_DIR.parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

from scaffold_plugin import list_templates, scaffold_plugin  # noqa: E402
from validate_plugin import validate_plugin  # noqa: E402

REFERENCES_DIR = PLUGIN_ROOT / "references"
SCHEMAS_DIR = PLUGIN_ROOT / "schemas"

TOOLS: list[dict[str, Any]] = [
    {
        "name": "list_templates",
        "description": "List available Antigravity plugin templates.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
        "annotations": {"readOnlyHint": True, "idempotentHint": True},
    },
    {
        "name": "get_spec_reference",
        "description": "Read a curated Antigravity specification or JSON schema from the local knowledge base.",
        "inputSchema": {
            "type": "object",
            "required": ["topic"],
            "properties": {
                "topic": {
                    "type": "string",
                    "enum": [
                        "plugin-spec",
                        "components-spec",
                        "hooks-and-mcp-spec",
                        "sidecars-spec",
                        "plugin.schema",
                        "hooks.schema",
                        "mcp_config.schema",
                        "sidecar.schema",
                    ],
                }
            },
            "additionalProperties": False,
        },
        "annotations": {"readOnlyHint": True, "idempotentHint": True},
    },
    {
        "name": "scaffold_plugin",
        "description": "Scaffold a new Antigravity plugin from a template into antigravity/<name> (or an optional custom target_dir).",
        "inputSchema": {
            "type": "object",
            "required": ["template", "name"],
            "properties": {
                "template": {"type": "string"},
                "name": {"type": "string"},
                "target_dir": {"type": "string"},
                "display_name": {"type": "string"},
                "force": {"type": "boolean"},
            },
            "additionalProperties": False,
        },
        "annotations": {"destructiveHint": False},
    },
    {
        "name": "validate_plugin",
        "description": "Validate an Antigravity plugin directory against v1 schema, component rules, and agy CLI.",
        "inputSchema": {
            "type": "object",
            "required": ["target_dir"],
            "properties": {
                "target_dir": {"type": "string"},
                "strict": {"type": "boolean"},
                "run_cli": {"type": "boolean"},
            },
            "additionalProperties": False,
        },
        "annotations": {"readOnlyHint": True, "idempotentHint": True},
    },
]


def _resolve_topic(topic: str) -> Path:
    mapping = {
        "plugin-spec": REFERENCES_DIR / "plugin-spec.md",
        "components-spec": REFERENCES_DIR / "components-spec.md",
        "hooks-and-mcp-spec": REFERENCES_DIR / "hooks-and-mcp-spec.md",
        "sidecars-spec": REFERENCES_DIR / "sidecars-spec.md",
        "plugin.schema": SCHEMAS_DIR / "plugin.schema.json",
        "hooks.schema": SCHEMAS_DIR / "hooks.schema.json",
        "mcp_config.schema": SCHEMAS_DIR / "mcp_config.schema.json",
        "sidecar.schema": SCHEMAS_DIR / "sidecar.schema.json",
    }
    if topic not in mapping:
        raise ValueError(f"Unknown topic '{topic}'.")
    return mapping[topic]


def _list_resources() -> list[dict[str, str]]:
    resources: list[dict[str, str]] = []
    for path in sorted(REFERENCES_DIR.glob("*.md")):
        resources.append(
            {
                "uri": f"antigravity-builder://specs/{path.stem}",
                "name": path.name,
                "mimeType": "text/markdown",
            }
        )
    for path in sorted(SCHEMAS_DIR.glob("*.json")):
        resources.append(
            {
                "uri": f"antigravity-builder://schemas/{path.name}",
                "name": path.name,
                "mimeType": "application/schema+json",
            }
        )
    return resources


def _read_resource(uri: str) -> dict[str, Any]:
    if uri.startswith("antigravity-builder://specs/"):
        stem = uri.removeprefix("antigravity-builder://specs/")
        target = REFERENCES_DIR / f"{stem}.md"
        if target.is_file():
            return {"contents": [{"uri": uri, "mimeType": "text/markdown", "text": target.read_text(encoding="utf-8")}]}
    if uri.startswith("antigravity-builder://schemas/"):
        name = uri.removeprefix("antigravity-builder://schemas/")
        target = SCHEMAS_DIR / name
        if target.is_file():
            return {"contents": [{"uri": uri, "mimeType": "application/schema+json", "text": target.read_text(encoding="utf-8")}]}
    raise ValueError(f"Resource not found: {uri}")


def _call_tool(name: str, args: dict[str, Any]) -> dict[str, Any]:
    if name == "list_templates":
        payload = {"templates": list_templates()}
    elif name == "get_spec_reference":
        path = _resolve_topic(str(args["topic"]))
        payload = {"topic": args["topic"], "path": str(path), "content": path.read_text(encoding="utf-8")}
    elif name == "scaffold_plugin":
        payload = scaffold_plugin(
            template=str(args["template"]),
            name=str(args["name"]),
            target_dir=args.get("target_dir"),
            display_name=args.get("display_name"),
            force=bool(args.get("force", False)),
        )
    elif name == "validate_plugin":
        payload = validate_plugin(
            target_dir=str(args["target_dir"]),
            strict=bool(args.get("strict", True)),
            run_cli=bool(args.get("run_cli", True)),
        )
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
                    "capabilities": {"tools": {"listChanged": False}, "resources": {"listChanged": False}},
                    "serverInfo": {"name": "antigravity-plugin-builder", "version": "1.0.0"},
                }
            elif method == "ping":
                result = {}
            elif method == "tools/list":
                result = {"tools": TOOLS}
            elif method == "tools/call":
                result = _call_tool(str(params.get("name", "")), dict(params.get("arguments") or {}))
            elif method == "resources/list":
                result = {"resources": _list_resources()}
            elif method == "resources/read":
                result = _read_resource(str(params.get("uri", "")))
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
