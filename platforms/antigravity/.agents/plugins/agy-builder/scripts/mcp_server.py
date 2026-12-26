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
        "description": "Scaffold a new Antigravity plugin from a template into platforms/antigravity/<name> (or an optional custom target_dir).",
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


TOOLS_BY_NAME: dict[str, dict[str, Any]] = {tool["name"]: tool["inputSchema"] for tool in TOOLS}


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


def _is_safe_file(path: Path, base_dir: Path) -> bool:
    return (
        not path.is_symlink()
        and path.is_file()
        and path.resolve().is_relative_to(base_dir.resolve())
    )


def _list_resources() -> list[dict[str, str]]:
    resources: list[dict[str, str]] = []
    for path in sorted(REFERENCES_DIR.glob("*.md")):
        if _is_safe_file(path, REFERENCES_DIR):
            resources.append(
                {
                    "uri": f"antigravity-builder://specs/{path.stem}",
                    "name": path.name,
                    "mimeType": "text/markdown",
                }
            )
    for path in sorted(SCHEMAS_DIR.glob("*.json")):
        if _is_safe_file(path, SCHEMAS_DIR):
            resources.append(
                {
                    "uri": f"antigravity-builder://schemas/{path.name}",
                    "name": path.name,
                    "mimeType": "application/schema+json",
                }
            )
    return resources


def _read_resource(uri: str) -> dict[str, Any]:
    for resource in _list_resources():
        if resource["uri"] == uri:
            directory = REFERENCES_DIR if resource["mimeType"] == "text/markdown" else SCHEMAS_DIR
            target = directory / resource["name"]
            if _is_safe_file(target, directory):
                return {
                    "contents": [
                        {
                            "uri": uri,
                            "mimeType": resource["mimeType"],
                            "text": target.read_text(encoding="utf-8"),
                        }
                    ]
                }
    raise ValueError(f"Resource not found: {uri}")


def _validate_arguments(tool_name: str, args: dict[str, Any]) -> None:
    schema = TOOLS_BY_NAME.get(tool_name)
    if schema is None:
        raise ValueError(f"Unknown tool: {tool_name}")
    props = schema.get("properties", {})
    for req_key in schema.get("required", ()):
        if req_key not in args:
            raise ValueError(f"Missing required argument '{req_key}' for {tool_name}.")
    if schema.get("additionalProperties") is False:
        unknown = sorted(set(args.keys()) - set(props.keys()))
        if unknown:
            raise ValueError(f"Unexpected argument(s) for {tool_name}: {', '.join(unknown)}.")
    for key, value in args.items():
        spec = props.get(key)
        if not isinstance(spec, dict):
            continue
        expected = spec.get("type")
        if expected == "string" and not isinstance(value, str):
            raise ValueError(f"Argument '{key}' for {tool_name} must be a string.")
        if expected == "boolean" and not isinstance(value, bool):
            raise ValueError(f"Argument '{key}' for {tool_name} must be a boolean.")
        if "enum" in spec and value not in spec["enum"]:
            raise ValueError(f"Invalid value '{value}' for argument '{key}' in {tool_name}.")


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


def _is_valid_req_id(value: Any) -> bool:
    return isinstance(value, str) or (isinstance(value, int) and not isinstance(value, bool))


def _handle_line(raw: str) -> dict[str, Any] | None:
    try:
        req = json.loads(raw)
    except json.JSONDecodeError as exc:
        return {"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": f"Parse error: {exc}"}}

    if not isinstance(req, dict):
        return {"jsonrpc": "2.0", "id": None, "error": {"code": -32600, "message": "Invalid request"}}
    has_id = "id" in req
    req_id = req.get("id")
    if has_id and not _is_valid_req_id(req_id):
        return {"jsonrpc": "2.0", "id": None, "error": {"code": -32600, "message": "Invalid request id"}}
    if req.get("jsonrpc") != "2.0" or not isinstance(req.get("method"), str):
        return {"jsonrpc": "2.0", "id": req_id if has_id else None, "error": {"code": -32600, "message": "Invalid request"}}
    method = req["method"]
    if method.startswith("notifications/"):
        if has_id:
            return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32600, "message": "Notifications must not include an id."}}
        return None
    if not has_id:
        return None
    if "params" in req and not isinstance(req["params"], (dict, list)):
        return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32600, "message": "Invalid params container."}}
    params = req.get("params")

    try:
        if method == "initialize":
            if params is not None and not isinstance(params, dict):
                return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": "initialize params must be an object."}}
            result: Any = {
                "protocolVersion": "2025-03-26",
                "capabilities": {"tools": {"listChanged": False}, "resources": {"listChanged": False}},
                "serverInfo": {"name": "antigravity-plugin-builder", "version": "1.0.0"},
            }
        elif method == "ping":
            if params is not None and not isinstance(params, dict):
                return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": "ping params must be an object."}}
            result = {}
        elif method == "tools/list":
            if params is not None and not isinstance(params, dict):
                return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": "tools/list params must be an object."}}
            result = {"tools": TOOLS}
        elif method == "tools/call":
            if not isinstance(params, dict) or not isinstance(params.get("name"), str) or not params["name"]:
                return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": "tools/call requires a string tool name."}}
            arguments = params.get("arguments", {})
            if not isinstance(arguments, dict):
                return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": "Tool arguments must be an object."}}
            try:
                _validate_arguments(params["name"], arguments)
            except ValueError as exc:
                return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": str(exc)}}
            result = _call_tool(params["name"], arguments)
        elif method == "resources/list":
            if params is not None and not isinstance(params, dict):
                return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": "resources/list params must be an object."}}
            result = {"resources": _list_resources()}
        elif method == "resources/read":
            if not isinstance(params, dict) or not isinstance(params.get("uri"), str) or not params["uri"]:
                return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": "resources/read requires a string uri."}}
            result = _read_resource(params["uri"])
        else:
            return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32601, "message": f"Method not found: {method}"}}
    except (ValueError, OSError) as exc:
        if method == "tools/call":
            return {"jsonrpc": "2.0", "id": req_id, "result": {"content": [{"type": "text", "text": str(exc)}], "isError": True}}
        return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": str(exc)}}
    except Exception as exc:
        return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32603, "message": f"Internal error: {exc}"}}
    return {"jsonrpc": "2.0", "id": req_id, "result": result}


def main() -> int:
    for line in sys.stdin:
        raw = line.strip()
        if not raw:
            continue
        response = _handle_line(raw)
        if response is not None:
            _send(response)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
