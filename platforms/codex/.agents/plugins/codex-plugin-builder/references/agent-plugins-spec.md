# OpenAI Agent Plugins Specification (`plugin.json`)

> **Official Sources:**
> - `https://developers.openai.com/plugins/concepts/plugins`
> - `https://developers.openai.com/plugins/build/plugins`
> - Schema: `https://agent-plugins.org/schemas/1.0.0/plugin.schema.json`

## 1. Directory Layout

```text
my-plugin/
├── plugin.json           # Root manifest
├── mcp.json              # Optional MCP server map
├── skills/               # Optional Agent Skills
│   └── <skill-name>/
│       └── SKILL.md
└── README.md
```

## 2. Core `plugin.json` Fields

- `$schema`: `"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json"`
- `name` (required): Lowercase kebab-case (`^[a-z0-9]+(-[a-z0-9]+)*$`), max 64 chars.
- `version` (required): Strict semantic version (e.g. `"1.0.0"`).
- `description` (required): Concise summary of plugin behavior.
- `author` (optional): `{"name": "..."}`.
- A root Agent Plugins manifest discovers `skills/` and `mcp.json` automatically.
- `extensions` (optional): Platform-specific blocks such as `extensions["com.openai"]`.

The Codex compatibility format uses `.codex-plugin/plugin.json` and declares its `skills` directory and `mcpServers` file there when those components are present.
