# Antigravity Plugin Manifest & Discovery Specification

> **Official Sources:**
> - `https://antigravity.google/docs/build-plugins/`
> - `https://antigravity.google/schemas/v1/plugin.json`
> - Verified local runtime: `agy` CLI `1.5.25` (`agy plugin validate --strict --json`)

---

## 1. Directory Layout

```text
<plugin-root>/
├── plugin.json             # Required (or .antigravity-plugin/plugin.json for multi-editor repos)
├── README.md               # User-facing documentation (not injected into agent context)
├── mcp_config.json         # Optional: Stdio or Streamable HTTP MCP servers
├── hooks.json              # Optional: Must sit at plugin root (NOT hooks/hooks.json)
├── assets/
│   └── logo.svg            # Optional: Square icon >= 128x128 (.svg/.png/.jpg/.jpeg/.webp)
├── rules/
│   └── AGENTS.md           # Optional: Consolidated always-on plugin rule (< 24,000 bytes)
├── skills/
│   └── <skill-name>/
│       └── SKILL.md        # Optional: Progressive-disclosure skills
├── agents/
│   └── <agent-name>.md     # Optional: Custom subagents
└── sidecars/
    └── <sidecar-id>/
        └── sidecar.json    # Optional: Managed background / Aux Pane UI sidecars
```

---

## 2. `plugin.json` (v1 Schema, JSONC Supported)

`plugin.json` supports JSON with comments and trailing commas (JSONC), and enforces **`additionalProperties: false`** at the top level: unknown top-level keys are silently dropped by the loader and flagged as warnings by `agy plugin validate --strict`.

| Field | Type | Required | Rules & Constraints |
| :--- | :--- | :--- | :--- |
| `$schema` | `string` | Recommended | `"https://antigravity.google/schemas/v1/plugin.json"` |
| `name` | `string` | Recommended | Global unique key. Lowercase kebab-case (`^[a-z0-9]+(-[a-z0-9]+)*$`). Defaults to directory name if omitted. |
| `displayName` | `string` | Optional | Human-readable title shown in UI/Marketplace. Must NOT start with `"Antigravity"`, `"Gemini"`, `"Claude"`, or `"Cursor"`, and should avoid redundant `"Plugin"`/`"MCP"` suffixes. |
| `version` | `string` | Optional | Semantic version (e.g., `"1.0.0"`). |
| `description` | `string` | Recommended | 1–2 sentences describing what the plugin does and who it is for (indexed by Marketplace search). |
| `logo` | `string` | Optional | Relative path inside plugin ending in `.png`, `.svg`, `.jpg`, `.jpeg`, or `.webp`. URLs and absolute paths are silently rejected. |
| `suggestedPrompts` | `string[]` | Optional | Up to 3 starter prompts for plugin cards/details (items beyond 3 are ignored; empty strings are skipped). |
| `author` | `string \| object` | Optional | String name or `{"name": "...", "url": "https://..."}`. |
| `homepage` | `string` | Optional | `https://` URL. |
| `repository` | `string \| object` | Optional | `https://` URL or `{"type": "git", "url": "https://..."}`. |
| `disabled` | `boolean` | Optional | Ships plugin disabled by default (`config.json` user choice takes precedence). |

---

## 3. Project-Local & Global Discovery

- **Project-Local Discovery:** Place plugins under `.agents/plugins/<name>/` or register an arbitrary project subfolder via `.agents/plugins.json`:
  ```json
  {
    "entries": [
      { "path": "plugins" }
    ]
  }
  ```
- **Global Discovery:** `~/.gemini/config/plugins/<name>/` (or `~/.gemini/config/plugins.json`).
- **UI Deep Links:** Always link to installed plugins via `[<name>](customization://<dir>)` keyed by install **directory name** (`dir`), never `plugin.json`'s `name`, and never `plugin://`.
- **CLI Validation:** Always verify with `agy plugin validate <path> --strict --json`.
