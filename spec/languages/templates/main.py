"""Run with cli, hook or mcp. Reserve stdout for protocol messages."""
import json
import sys


def reply(request):
    if "id" not in request:
        return
    envelope = {"jsonrpc": "2.0", "id": request["id"]}
    methods = {
        "initialize": {
            "protocolVersion": "2025-03-26",
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "starter", "version": "0.1.0"},
        },
        "ping": {},
        "tools/list": {"tools": []},
    }
    if request["method"] in methods:
        envelope["result"] = methods[request["method"]]
    else:
        envelope["error"] = {"code": -32601, "message": "Method not found"}
    print(json.dumps(envelope), flush=True)


if __name__ == "__main__":
    match sys.argv[1]:
        case "cli":
            print("starter")
        case "hook":
            if not isinstance(json.load(sys.stdin), dict):
                raise SystemExit(1)
            print('{"continue":true}')
        case "mcp":
            for line in sys.stdin:
                reply(json.loads(line))
        case _:
            raise SystemExit("expected cli, hook or mcp")
