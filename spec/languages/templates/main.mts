import { readFileSync } from "node:fs";
import { createInterface } from "node:readline";

const methods = new Map<string, object>([
  ["initialize", {
    protocolVersion: "2025-03-26",
    capabilities: { tools: {} },
    serverInfo: { name: "starter", version: "0.1.0" },
  }],
  ["ping", {}],
  ["tools/list", { tools: [] }],
]);

switch (process.argv[2]) {
  case "cli":
    console.log("starter");
    break;
  case "hook": {
    const event = JSON.parse(readFileSync(0, "utf8"));
    if (!event || typeof event !== "object" || Array.isArray(event)) process.exit(1);
    console.log('{"continue":true}');
    break;
  }
  case "mcp":
    createInterface({ input: process.stdin }).on("line", (line: string) => {
      const request = JSON.parse(line);
      if (!("id" in request)) return;
      const result = methods.get(request.method);
      const error = { code: -32601, message: "Method not found" };
      console.log(JSON.stringify({
        jsonrpc: "2.0", id: request.id, ...(result ? { result } : { error }),
      }));
    });
    break;
  default:
    throw new Error("expected cli, hook or mcp");
}
