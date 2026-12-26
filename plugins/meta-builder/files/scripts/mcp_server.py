#!/usr/bin/env python3
"""Expose the plugin-agent checkout's build and audit commands over stdio MCP."""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

PLUGIN_ROOT = Path(__file__).resolve().parents[1]
WORKSPACE_ENV = "PLUGIN_AGENT_WORKSPACE"
AUDIT_SCRIPT = ".agents/plugins/meta-builder/scripts/audit_builders.py"
BUILD_SCRIPT = "tools/plugin_builder.py"

# Installed packages carry only the public enums and need no workspace for discovery.
_profile = Path(__file__).with_name("authoring-targets.json")
if PLUGIN_ROOT.name != "files" or _profile.is_file():
    AUTHORING_TARGETS = json.loads(_profile.read_text(encoding="utf-8"))
else:
    # Direct launch from the canonical source tree.
    sys.path.insert(0, str(PLUGIN_ROOT.parents[2] / "tools"))
    from plugin_builder import AUTHORING_TARGETS

PLATFORMS = AUTHORING_TARGETS["platforms"]
TARGETS = AUTHORING_TARGETS["targets"]


def _tool(
    name: str,
    description: str,
    *,
    properties: dict[str, Any] | None = None,
    required: tuple[str, ...] = (),
    read_only: bool = True,
) -> dict[str, Any]:
    schema: dict[str, Any] = {
        "type": "object",
        "properties": properties or {},
        "additionalProperties": False,
    }
    if required:
        schema["required"] = list(required)
    return {
        "name": name,
        "description": description,
        "inputSchema": schema,
        "annotations": {"readOnlyHint": read_only, "idempotentHint": read_only},
    }


PROFILE_PROPERTIES = {
    "plugin": {"type": "string", "description": "Canonical plugin source name."},
    "target": {"type": "string", "enum": list(TARGETS)},
}
NAMING_PROPERTIES = {
    "app_name": {"type": "string", "description": "App or product family. Defaults to Plugin Agent."},
    "display_name": {"type": "string", "description": "Plugin label or full PA - App Name - Plugin Name."},
}
TOOLS = [
    _tool(
        "list_platform_builders",
        "List the four platform builders, their templates, and the app plugins in each workspace.",
    ),
    _tool(
        "audit_platform_builder",
        "Validate and run unit tests for one or all four platform builders.",
        properties={
            "platform": {"type": "string", "enum": list(PLATFORMS)},
            "strict": {"type": "boolean"},
            "run_tests": {"type": "boolean"},
        },
    ),
    _tool("get_architecture_guide", "Read the plugin source, build, and platform architecture guide."),
    _tool("catalog", "List shared and native plugin packages and their target profiles."),
    _tool(
        "init",
        "Create a canonical plugin source with a starter skill in the configured workspace.",
        properties={
            "plugin": PROFILE_PROPERTIES["plugin"],
            **NAMING_PROPERTIES,
            "targets": {"type": "array", "items": PROFILE_PROPERTIES["target"],
                        "minItems": 1, "uniqueItems": True},
        },
        required=("plugin", "targets"),
        read_only=False,
    ),
    _tool(
        "scaffold_native",
        "Create a platform-native project from an existing template.",
        properties={
            "plugin": PROFILE_PROPERTIES["plugin"],
            "target": {"type": "string", "enum": AUTHORING_TARGETS["scaffold"]},
            "template": {"type": "string"},
            **NAMING_PROPERTIES,
        },
        required=("plugin", "target", "template"),
        read_only=False,
    ),
    _tool(
        "build",
        "Build one canonical plugin for the selected target in the configured workspace.",
        properties={
            **PROFILE_PROPERTIES,
            "replace": {"type": "boolean", "description": "Replace existing generated output for this profile."},
        },
        required=("plugin", "target"),
        read_only=False,
    ),
    _tool(
        "check",
        "Validate one canonical plugin for the selected target.",
        properties=PROFILE_PROPERTIES,
        required=("plugin", "target"),
    ),
]
TOOL_SCHEMAS = {tool["name"]: tool["inputSchema"] for tool in TOOLS}


def _validate_arguments(name: str, arguments: dict[str, Any]) -> None:
    schema = TOOL_SCHEMAS.get(name)
    if schema is None:
        raise ValueError(f"Unknown tool: {name}")
    for key in schema.get("required", ()):
        if key not in arguments:
            raise ValueError(f"Missing argument for {name}: {key}")
    for key, value in arguments.items():
        prop = schema["properties"].get(key)
        if prop is None:
            raise ValueError(f"Unknown argument for {name}: {key}")
        if prop["type"] == "array":
            if (not isinstance(value, list) or not value
                    or any(not isinstance(item, str) or item not in TARGETS for item in value)
                    or len(value) != len(set(value))):
                raise ValueError(f"Invalid argument for {name}: {key}")
            continue
        expected_type = str if prop["type"] == "string" else bool
        if not isinstance(value, expected_type) or ("enum" in prop and value not in prop["enum"]):
            raise ValueError(f"Invalid argument for {name}: {key}")


def _run_workspace_command(
    configured_workspace: Path | None,
    script_name: str,
    arguments: list[str],
) -> tuple[dict[str, Any], int]:
    if configured_workspace is None or not configured_workspace.is_absolute():
        raise ValueError(
            f"Set {WORKSPACE_ENV} or pass --workspace at server launch "
            "or configure plugin-agent/workspace with the absolute path to your trusted checkout."
        )
    workspace = configured_workspace.resolve()
    script = (workspace / script_name).resolve()
    if not script.is_relative_to(workspace) or not script.is_file():
        raise ValueError(f"Configured plugin-agent workspace is missing {script_name}: {workspace}")

    command = [sys.executable, "-B", str(script)]
    if script_name == BUILD_SCRIPT:
        command.extend(("--workspace", str(workspace)))
    proc = subprocess.run(
        [*command, *arguments],
        cwd=workspace,
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    try:
        payload = json.loads(proc.stdout)
    except json.JSONDecodeError as exc:
        details = proc.stderr.strip() or proc.stdout.strip()
        raise ValueError(f"{script_name} did not return JSON. {details}".rstrip()) from exc
    if not isinstance(payload, dict):
        raise ValueError(f"{script_name} did not return a JSON object.")
    return payload, proc.returncode


def _architecture_guide() -> str:
    root = PLUGIN_ROOT
    if root.name == "files" and (root.parent / "plugin-source.json").is_file():
        root = root.parent
    skill_path = "skills/manage-platform-builders/SKILL.md"
    guide = root / skill_path
    if not guide.is_file():
        guide = root / ".opencode" / skill_path
    return guide.read_text(encoding="utf-8")


def _call_tool(name: str, args: dict[str, Any], workspace: Path | None) -> dict[str, Any]:
    _validate_arguments(name, args)
    is_error = False
    if name == "list_platform_builders":
        payload, status = _run_workspace_command(workspace, AUDIT_SCRIPT, ["--list", "--json"])
        is_error = status != 0
    elif name == "audit_platform_builder":
        flags = ["--platform", args.get("platform", "all"), "--json"]
        if args.get("strict", True):
            flags.append("--strict")
        if not args.get("run_tests", True):
            flags.append("--no-tests")
        payload, status = _run_workspace_command(workspace, AUDIT_SCRIPT, flags)
        is_error = status != 0
    elif name == "get_architecture_guide":
        payload = {"guide": _architecture_guide()}
    else:
        flags = [name]
        if name == "init":
            for target in args["targets"]:
                flags.extend(("--target", target))
        elif name == "scaffold_native":
            flags = ["scaffold-native", "--target", args["target"], f'--template={args["template"]}']
        if name in ("init", "scaffold_native"):
            for key, flag in (("app_name", "--app-name"), ("display_name", "--display-name")):
                if key in args:
                    flags.append(f"{flag}={args[key]}")
            flags.extend(("--", args["plugin"]))
        elif name in ("build", "check"):
            plugin = args["plugin"]
            if not re.fullmatch(r"[a-z0-9]+(?:-[a-z0-9]+)*", plugin):
                raise ValueError("plugin must be a lowercase kebab-case name.")
            flags.extend((plugin, "--target", args["target"]))
            if args.get("replace", False):
                flags.append("--replace")
        payload, status = _run_workspace_command(workspace, BUILD_SCRIPT, flags)
        is_error = status != 0

    return {
        "content": [{"type": "text", "text": json.dumps(payload, indent=2)}],
        "structuredContent": payload,
        "isError": is_error,
    }


def _send(msg: dict[str, Any]) -> None:
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


def _is_valid_req_id(value: Any) -> bool:
    return (isinstance(value, str)) or (isinstance(value, int) and not isinstance(value, bool))


def _handle_line(line: str, workspace: Path | None) -> dict[str, Any] | None:
    try:
        req = json.loads(line)
    except json.JSONDecodeError as exc:
        return {"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": f"Parse error: {exc}"}}

    if not isinstance(req, dict):
        return {"jsonrpc": "2.0", "id": None, "error": {"code": -32600, "message": "Invalid request"}}
    has_id = "id" in req
    req_id = req.get("id")
    if has_id and not _is_valid_req_id(req_id):
        return {"jsonrpc": "2.0", "id": None, "error": {"code": -32600, "message": "Invalid request id"}}
    if req.get("jsonrpc") != "2.0" or not isinstance(req.get("method"), str):
        err_id = req_id if has_id else None
        return {"jsonrpc": "2.0", "id": err_id, "error": {"code": -32600, "message": "Invalid request"}}
    method = req["method"]
    if not has_id:
        return None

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
            params = req.get("params")
            if not isinstance(params, dict) or not isinstance(params.get("name"), str):
                return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": "tools/call requires a tool name."}}
            arguments = params.get("arguments", {})
            if not isinstance(arguments, dict):
                return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": "Tool arguments must be an object."}}
            try:
                _validate_arguments(params["name"], arguments)
            except ValueError as exc:
                return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": str(exc)}}
            result = _call_tool(params["name"], arguments, workspace)
        else:
            return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32601, "message": f"Method not found: {method}"}}
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        if method != "tools/call":
            return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32602, "message": str(exc)}}
        result = {"content": [{"type": "text", "text": str(exc)}], "isError": True}
    except Exception as exc:
        return {"jsonrpc": "2.0", "id": req_id, "error": {"code": -32603, "message": f"Internal error: {exc}"}}
    return {"jsonrpc": "2.0", "id": req_id, "result": result}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--workspace",
        type=Path,
        default=os.environ.get(WORKSPACE_ENV),
        help=f"Absolute path to a trusted plugin-agent checkout (or set {WORKSPACE_ENV}).",
    )
    workspace = parser.parse_args().workspace
    if workspace is None:
        plugin_data = os.environ.get("PLUGIN_DATA")
        config_home = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")
        candidates = [Path(plugin_data) / "workspace"] if plugin_data else []
        candidates.append(config_home / "plugin-agent/workspace")
        for candidate in candidates:
            if candidate.is_file():
                value = candidate.read_text(encoding="utf-8").strip()
                if value:
                    workspace = Path(value)
                    break

    for line in sys.stdin:
        if not line.strip():
            continue
        response = _handle_line(line, workspace)
        if response is not None:
            _send(response)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
