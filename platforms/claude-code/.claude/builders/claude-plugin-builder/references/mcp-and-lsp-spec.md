# Claude Code MCP & LSP Servers Specification

> **Official Source:** `https://code.claude.com/docs/en/mcp` and `https://code.claude.com/docs/en/plugins-reference`

## 1. `.mcp.json`
```json
{
  "mcpServers": {
    "validator": {
      "type": "stdio",
      "command": "python3",
      "args": ["${CLAUDE_PLUGIN_ROOT}/scripts/server.py", "--data", "${CLAUDE_PLUGIN_DATA}"]
    }
  }
}
```
- Supports `stdio` (`command`, `args`, `env`) and HTTP (`type: "http"`, `url`, `headers`).
- Always use `${CLAUDE_PLUGIN_ROOT}` for bundled scripts and `${CLAUDE_PLUGIN_DATA}` for persistent state.

## 2. `.lsp.json` (`lspServers`)
Register Language Server Protocol servers bundled with or configured by the plugin via `.lsp.json` at the plugin root (or `lspServers` in `.claude-plugin/plugin.json`) to provide diagnostics and code navigation. Verify exact language-server binary requirements with `compatibility` notes in `README.md`.
