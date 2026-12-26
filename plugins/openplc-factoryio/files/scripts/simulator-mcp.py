#!/usr/bin/env python3
"""Expose the existing OpenPLC MCP's simulator inspection operations."""

from __future__ import annotations

import json
from pathlib import Path
import subprocess
import sys

TOOLS = {
    "factoryio_control": (("status",), (), "Read simulator process and Web API status."),
    "factoryio_tags": (("list", "read"), ("nameFilter", "items"), "List or read simulator tags."),
    "openplc_project": (("summary", "list_pous"), ("projectPath",), "Read project metadata or list POUs."),
}
METHODS = (
    "initialize", "ping", "tools/list", "tools/call", "resources/list", "resources/read",
    "resources/templates/list", "prompts/list", "notifications/initialized", "notifications/cancelled",
)


def send(message: dict) -> None:
    print(json.dumps(message), flush=True)


def restrict_tools(result: dict) -> None:
    tools = []
    for tool in result["tools"]:
        if tool["name"] not in TOOLS:
            continue
        actions, fields, description = TOOLS[tool["name"]]
        schema = tool["inputSchema"]
        schema["properties"] = {
            name: field for name, field in schema["properties"].items() if name in (*fields, "action")
        }
        schema["properties"]["action"]["enum"] = list(actions)
        tool["description"] = description
        tool["annotations"] = {"readOnlyHint": True, "destructiveHint": False}
        tools.append(tool)
    result["tools"] = tools


def tool_call_allowed(request: dict) -> bool:
    params = request.get("params", {})
    if not isinstance(params, dict):
        return False
    name = params.get("name")
    arguments = params.get("arguments")
    if not isinstance(name, str) or name not in TOOLS or not isinstance(arguments, dict):
        return False
    actions, fields, _ = TOOLS[name]
    allowed_keys = {*fields, "action"}
    return arguments.get("action") in actions and arguments.keys() <= allowed_keys


def main() -> int:
    launcher = Path(__file__).resolve().with_name("run-mcp.sh")
    with subprocess.Popen(
        ["sh", str(launcher)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
    ) as server:
        try:
            for line in sys.stdin:
                try:
                    request = json.loads(line)
                except json.JSONDecodeError:
                    send({"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": "Invalid JSON."}})
                    continue
                valid_id = (
                    request["id"]
                    if isinstance(request, dict) and "id" in request and type(request["id"]) in (str, int)
                    else None
                )
                if (
                    not isinstance(request, dict)
                    or not request.keys() <= {"jsonrpc", "id", "method", "params"}
                    or request.get("jsonrpc") != "2.0"
                    or not isinstance(request.get("method"), str)
                    or ("id" in request and type(request["id"]) not in (str, int))
                ):
                    send({"jsonrpc": "2.0", "id": valid_id, "error": {"code": -32600, "message": "Invalid request."}})
                    continue
                if "params" in request and not isinstance(request["params"], dict):
                    send({"jsonrpc": "2.0", "id": valid_id, "error": {
                        "code": -32602, "message": "Request params must be an object.",
                    }})
                    continue
                params = request.get("params", {})
                if "_meta" in params and not isinstance(params["_meta"], dict):
                    send({"jsonrpc": "2.0", "id": request.get("id"), "error": {
                        "code": -32600, "message": "Request metadata must be an object.",
                    }})
                    continue
                params.pop("_meta", None)
                method = request.get("method")
                if method not in METHODS:
                    if "id" in request:
                        send({"jsonrpc": "2.0", "id": request["id"], "error": {
                            "code": -32601, "message": "Method not supported.",
                        }})
                    continue
                if ("id" in request) == method.startswith("notifications/"):
                    if "id" in request:
                        send({"jsonrpc": "2.0", "id": request["id"], "error": {
                            "code": -32600, "message": "Notifications do not take a request ID.",
                        }})
                    continue
                if method == "tools/call" and not tool_call_allowed(request):
                    if "id" in request:
                        send({"jsonrpc": "2.0", "id": request["id"], "result": {
                            "isError": True,
                            "content": [{"type": "text", "text": "Only simulator inspection actions are available."}],
                        }})
                    continue
                try:
                    outgoing = json.dumps(request, allow_nan=False)
                except ValueError:
                    send({"jsonrpc": "2.0", "id": request.get("id"), "error": {
                        "code": -32600, "message": "Request contains a non-finite number.",
                    }})
                    continue
                server.stdin.write(outgoing + "\n")
                server.stdin.flush()
                if "id" not in request:
                    continue
                for raw in server.stdout:
                    try:
                        response = json.loads(raw)
                    except json.JSONDecodeError:
                        send({"jsonrpc": "2.0", "id": request["id"], "error": {
                            "code": -32603, "message": "Upstream MCP server emitted invalid JSON.",
                        }})
                        break
                    if not isinstance(response, dict):
                        send({"jsonrpc": "2.0", "id": request["id"], "error": {
                            "code": -32603, "message": "Upstream MCP server emitted a non-object JSON frame.",
                        }})
                        break
                    resp_id = response.get("id")
                    if resp_id == request["id"] and type(resp_id) is type(request["id"]):
                        result = response.get("result")
                        if method == "tools/list" and isinstance(result, dict) and isinstance(result.get("tools"), list):
                            restrict_tools(result)
                        send(response)
                        break
                    send(response)
                else:
                    return server.wait()
            server.stdin.close()
            return server.wait()
        finally:
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait(timeout=5)


if __name__ == "__main__":
    raise SystemExit(main())
