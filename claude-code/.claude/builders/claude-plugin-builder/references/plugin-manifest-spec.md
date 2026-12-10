# Claude Code Plugin Manifest & Environment Specification

> **Official Sources:**
> - `https://code.claude.com/docs/en/plugins`
> - `https://code.claude.com/docs/en/plugins-reference`

## 1. Strict Directory Layout

```text
my-plugin/
├── .claude-plugin/
│   └── plugin.json       # ONLY plugin.json goes inside .claude-plugin/
├── skills/               # At plugin root (NOT inside .claude-plugin/)
├── commands/             # At plugin root (legacy slash commands)
├── agents/               # At plugin root (custom subagents)
├── hooks/
│   └── hooks.json        # At plugin root
├── .mcp.json             # At plugin root
├── .lsp.json             # At plugin root (optional LSP servers)
└── README.md
```

## 2. `.claude-plugin/plugin.json` Fields

- `name` (required): Lowercase kebab-case (`^[a-z0-9]+(-[a-z0-9]+)*$`).
- `displayName`, `version` (semver), `description`, `author` (`name`, `email`, `url`), `homepage`, `repository`, `license`, `keywords`.
- Component path overrides (relative paths starting with `./`, never `..`): `skills`, `commands`, `agents`, `hooks`, `mcpServers`, `lspServers`, `outputStyles`.
- `userConfig`: Declares user-prompted variables/secrets upon install or enable.

## 3. Portable Runtime Variables

- `${CLAUDE_PLUGIN_ROOT}`: Active installation directory of the plugin (read-only/versioned).
- `${CLAUDE_PLUGIN_DATA}`: Persistent per-plugin state directory (`~/.claude/plugins/data/{id}/`) that survives updates.

## 4. Scopes & Local Testing

- Test locally without installation: `claude --plugin-dir /path/to/plugin`
- Project-local settings: `.claude/settings.json` (`extraKnownMarketplaces` + `enabledPlugins`) and `.claude-plugin/marketplace.json`.
- CLI validator: `claude plugin validate <path>`
