#!/usr/bin/env python3
"""Zero-dependency JSON-RPC 2.0 Stdio MCP server for the Codex / ChatGPT Plugin Builder."""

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
        "description": "List available Codex and ChatGPT Agent Plugin templates.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
        "annotations": {"readOnlyHint": True, "idempotentHint": True},
    },
    {
        "name": "get_spec_reference",
        "description": "Read curated OpenAI Agent Plugins / Codex specifications or JSON schemas locally.",
        "inputSchema": {
            "type": "object",
            "required": ["topic"],
            "properties": {
                "topic": {
                    "type": "string",
                    "enum": [
                        "agent-plugins-spec",
                        "openai-extensions-spec",
                        "skills-spec",
                        "mcp-and-marketplace-spec",
                        "compatibility-matrix",
                        "agent-plugin.schema",
                        "mcp.schema",
                        "marketplace.schema",
                        "skill-frontmatter.schema",
                    ],
                }
            },
            "additionalProperties": False,
        },
        "annotations": {"readOnlyHint": True, "idempotentHint": True},
    },
    {
        "name": "scaffold_plugin",
        "description": "Scaffold a plugin from a template. Run from source for the codex/<name> default or pass an absolute target_dir when installed.",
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
        "annotations": {"destructiveHint": True},
    },
    {
        "name": "validate_plugin",
        "description": "Validate a Codex/ChatGPT plugin or marketplace directory for schema and surface compatibility.",
        "inputSchema": {
            "type": "object",
            "required": ["target_dir"],
            "properties": {
                "target_dir": {"type": "string"},
                "strict": {"type": "boolean"},
                "surface": {"type": "string", "enum": ["all", "chatgpt", "codex-local"]},
            },
            "additionalProperties": False,
        },
        "annotations": {"readOnlyHint": True, "idempotentHint": True},
    },
]


def _resolve_topic(topic: str) -> Path:
    mapping = {
        "agent-plugins-spec": REFERENCES_DIR / "agent-plugins-spec.md",
        "openai-extensions-spec": REFERENCES_DIR / "openai-extensions-spec.md",
        "skills-spec": REFERENCES_DIR / "skills-spec.md",
        "mcp-and-marketplace-spec": REFERENCES_DIR / "mcp-and-marketplace-spec.md",
        "compatibility-matrix": REFERENCES_DIR / "compatibility-matrix.md",
        "agent-plugin.schema": SCHEMAS_DIR / "agent-plugin.schema.json",
        "mcp.schema": SCHEMAS_DIR / "mcp.schema.json",
        "marketplace.schema": SCHEMAS_DIR / "marketplace.schema.json",
        "skill-frontmatter.schema": SCHEMAS_DIR / "skill-frontmatter.schema.json",
    }
    if topic not in mapping:
        raise ValueError(f"Unknown topic '{topic}'.")
    return mapping[topic]


def _list_resources() -> list[dict[str, str]]:
    res: list[dict[str, str]] = []
    for path in sorted(REFERENCES_DIR.glob("*.md")):
        res.append({"uri": f"codex-builder://specs/{path.stem}", "name": path.name, "mimeType": "text/markdown"})
    for path in sorted(SCHEMAS_DIR.glob("*.json")):
        res.append({"uri": f"codex-builder://schemas/{path.name}", "name": path.name, "mimeType": "application/schema+json"})
    return res


def _read_resource(uri: str) -> dict[str, Any]:
    for resource in _list_resources():
        if resource["uri"] == uri:
            directory = REFERENCES_DIR if resource["mimeType"] == "text/markdown" else SCHEMAS_DIR
            target = directory / resource["name"]
            return {"contents": [{
                "uri": uri, "mimeType": resource["mimeType"], "text": target.read_text(encoding="utf-8"),
            }]}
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
            surface=str(args.get("surface", "all")),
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
                    "serverInfo": {"name": "codex-plugin-builder", "version": "1.0.0"},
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
                    _send({"jsonrpc": "2.0", "id": req_id, "result": {"content": [{"type": "text", "text": str(exc)}], "isError": True}})
                else:
                    _send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": str(exc)}})
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
