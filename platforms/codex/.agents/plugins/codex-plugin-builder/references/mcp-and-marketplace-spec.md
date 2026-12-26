# MCP Servers and Local Marketplaces

## Package MCP tools

An Agent Plugins package discovers its root `mcp.json` alongside `plugin.json`. For a portable remote integration, declare the actual HTTPS endpoint and server authentication. This example uses the public OpenAI documentation MCP.

```json
{
  "$schema": "https://agent-plugins.org/schemas/1.0.0/mcp.schema.json",
  "mcpServers": {
    "openai_docs": {
      "type": "streamable-http",
      "url": "https://developers.openai.com/mcp",
      "extensions": {
        "com.openai": {
          "auth": { "type": "none" }
        }
      }
    }
  }
}
```

Use `oauth` or `mixed` only when the server actually supports that flow. See the official packaging guide for the authorization and registration metadata required at submission. A skill-only plugin omits the MCP file.

For Codex local, a stdio entry declares `type: "stdio"`, `command`, and `args`. Reference bundled scripts from `${PLUGIN_ROOT}` in `args` or set `cwd` to that value. Set `extensions.com.openai.requires_local_executor` in the manifest when the plugin requires local execution.

For a Codex compatibility package, keep `.codex-plugin/plugin.json` and declare `"mcpServers": "./.mcp.json"` there.

## Register a local marketplace

`.agents/plugins/marketplace.json` holds the catalog. A local entry uses `source.source: "local"` and a `./`-prefixed `source.path` relative to the marketplace root. Authentication policies are `ON_INSTALL` and `ON_USE`.

```bash
codex plugin marketplace add ./platforms/codex
codex plugin add codex-plugin-builder@codex-local-builder
```

Codex loads an installed copy from its plugin cache. Use the plugin root for bundled dependencies and the project checkout for output. For project-local development, `platforms/codex/.codex/config.toml` also exposes the builder MCP when Codex is opened from `platforms/codex/`.

[OpenAI plugin packaging](https://developers.openai.com/plugins/build/plugins)
