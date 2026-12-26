# Antigravity Hooks, MCP Config, and MCP Apps Specification

## 1. Lifecycle Hooks (`hooks.json`)

> **Critical Placement Rule:** Native plugins (using `plugin.json`) **must** place `hooks.json` directly at `<plugin-root>/hooks.json`. A `hooks/hooks.json` subpath is NOT auto-staged for native plugins.

### Format & Supported Events
Top-level keys are named hook groups (`enabled` defaults to `true`):

| Event | Structure | Matcher | Purpose |
| :--- | :--- | :--- | :--- |
| `SessionStart` | Flat handler array | Ignored | Inject startup `injectSteps` |
| `PreToolUse` | Grouped (`matcher` + `hooks[]`) | Tool regex (e.g. `run_command\|edit_file`) | Gate (`allow`/`deny`/`ask`/`force_ask`) or `overwrite` args |
| `PostToolUse` | Grouped (`matcher` + `hooks[]`) | Tool regex | Audit or `overwriteResult` |
| `PreInvocation` | Flat handler array | Ignored | Inject steps or `"terminationBehavior": "terminate"` |
| `PostInvocation` | Flat handler array | Ignored | Inspect outputs or `"force_continue"` / `"terminate"` |
| `Stop` | Flat handler array | Ignored | Check `continuationActive` & return `"decision": "continue"` if needed |

### Handler Rules
- Only `"type": "command"` is currently supported (no HTTP/prompt hooks in Antigravity).
- `command` runs via `sh -c` (Unix) or `cmd /c` (Windows) with working directory set to the folder containing `hooks.json`.
- `timeout` (int, seconds, default `30`).
- Env vars provided to plugin command hooks: `PLUGIN_ROOT`, `PLUGIN_DATA`.
- Stdin/Stdout JSON payloads strictly use **camelCase** (`conversationId`, `hookEventName`, `toolCall`, `stepIdx`, `injectSteps`, `terminationBehavior`, `overwriteResult`).

---

## 2. MCP Servers (`mcp_config.json`)

```json
{
  "mcpServers": {
    "short_key": {
      "command": "python3",
      "args": ["${PLUGIN_ROOT}/scripts/server.py", "--data", "${PLUGIN_DATA}"],
      "env": { "MODE": "prod" },
      "variables": [
        {
          "name": "API_TOKEN",
          "title": "API Token",
          "description": "Bearer token for upstream API"
        }
      ]
    }
  }
}
```

### Rules & Constraints
- **Transports:**
  - **Stdio:** `command` (required), `args`, `env`, `cwd` (must be absolute if specified).
  - **Streamable HTTP:** `url` (required; legacy `serverUrl` accepted), optional `headers`, `variables`, `disabled`.
  - **Legacy HTTP+SSE (`/sse`, MCP 2024-11-05) is NOT supported.** Wrap SSE-only servers via `npx -y mcp-remote <url>` over Stdio.
- **Variables:** Plugin MCP configs do **not** expand arbitrary OS env vars for `${X}`. Only `${PLUGIN_ROOT}`, `${PLUGIN_DATA}`, and variables explicitly listed in the server's `variables` array are substituted (if `variables` is non-empty, the plugin ships disabled until the user fills them in on the plugin settings page).
- **Namespacing & Length:** Antigravity namespaces tools as `<plugin-name>_<server-key>_<tool-name>`. Keep `<server-key>` and `<tool-name>` concise so combined names stay under 64 characters.

---

## 3. Interactive MCP Apps (`ui://`, SEP-1865 + Antigravity Extensions)

- Declare a resource with a `ui://...` URI and MIME type `text/html;profile=mcp-app` (single self-contained HTML bundle, <= 10 MiB).
- Point tool `_meta` at `{"ui": {"resourceUri": "ui://my-app/view.html"}}`.
- Optional Antigravity entrypoints on tools with `resourceUri`:
  `"com.google.antigravity/ui": {"entrypoints": [{"type": "aux_pane", "title": "..."}, {"type": "global", "title": "..."}]}`
  (tools attached to entrypoints are invoked with `{}` so all parameters must be optional).
- Use `@modelcontextprotocol/ext-apps` on the frontend (`app.connect()`, `ontoolinput`, `ontoolresult`, `onhostcontextchanged`), persist state eagerly via `"visibility": ["app"]` tools (Antigravity does not send `ui/resource-teardown`), and obey strict CSP (`default-src 'none'`, open external domains only via `_meta.ui.csp`).
