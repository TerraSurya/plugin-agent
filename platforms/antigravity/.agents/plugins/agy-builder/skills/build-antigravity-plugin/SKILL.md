---
name: build-antigravity-plugin
description: Design, scaffold, implement, and modify custom Google Antigravity plugins (skills, agents, rules, hooks.json, mcp_config.json, MCP Apps ui://, and sidecars) using bundled specs, schemas, templates, and tools. Activate when the user asks to create or update an Antigravity plugin.
---

# Build Google Antigravity Plugin

Use this skill to design, scaffold, and build custom **Google Antigravity** plugins inside `plugin-agent/platforms/antigravity/<plugin-name>/` (or an explicit directory chosen by the user).

## Local Knowledge Base & Tools

Consult local files inside this plugin before doing any external research:
- **Specs:**
  - [plugin-spec.md](../../references/plugin-spec.md) — `plugin.json` v1 rules, `plugins.json`, naming, and `customization://<dir>` links.
  - [components-spec.md](../../references/components-spec.md) — `SKILL.md`, `agents/*.md`, and `rules/AGENTS.md` rules and budgets.
  - [hooks-and-mcp-spec.md](../../references/hooks-and-mcp-spec.md) — `hooks.json` contracts, `mcp_config.json`, `variables`, and MCP Apps `ui://`.
  - [sidecars-spec.md](../../references/sidecars-spec.md) — `sidecars/<id>/sidecar.json` aux pane and daemon patterns.
- **Schemas:** `schemas/{plugin,hooks,mcp_config,sidecar}.schema.json`
- **Templates:** `templates/{minimal-skill,full-bundle,mcp-app-plugin,ui-sidecar-plugin}`
- **Example:** `examples/example-release-notes-plugin/`
- **Tools (via MCP `builder` server or CLI):** `list_templates`, `get_spec_reference`, `scaffold_plugin`, `validate_plugin`.

## Workflow

1. **Clarify Scope & Target Output Directory:**
   - Confirm what capabilities the plugin needs (skills only, rules, custom subagents, lifecycle hooks, stdio/Streamable-HTTP MCP server, interactive MCP App UI, or managed UI sidecar).
   - Default the target directory to `<repo-root>/platforms/antigravity/<plugin-name>` unless the user requests another path. Never overwrite `.agents/plugins/agy-builder` or sibling platform folders (`platforms/codex/`, `platforms/opencode/`, `platforms/claude-code/`).

2. **Select Architecture & Template:**
   - Keep one coherent purpose per plugin.
   - Choose the closest template via `list_templates` (or `python3 scripts/scaffold_plugin.py --list-templates`).
   - Decide on a lowercase kebab-case `name` (matching the target directory name where possible) and compliant `displayName` (must not start with `Antigravity`, `Gemini`, `Claude`, or `Cursor`).

3. **Scaffold into Target Directory:**
   - Call MCP tool `scaffold_plugin` with `template` and `name` (defaults `target_dir` to `platforms/antigravity/<name>`), or run `python3 .agents/plugins/agy-builder/scripts/scaffold_plugin.py --template <tpl> --name <name>`.
   - Remove unused optional directories so only active components ship.

4. **Author Components Following v1 Rules:**
   - **`plugin.json`:** Include `"$schema": "https://antigravity.google/schemas/v1/plugin.json"`, `name`, `displayName`, `version`, `description`, optional relative `logo`, and up to 3 `suggestedPrompts`. Never add undocumented top-level keys.
   - **`skills/<skill>/SKILL.md`:** Include `name` (must match folder name) and descriptive third-person trigger `description`. Use `references/` and `scripts/` inside the skill folder for heavy material.
   - **`agents/<agent>.md`:** Set `subagent: true`, `mainAgent: false`, and explicit native `tools`.
   - **`rules/AGENTS.md`:** Plain markdown (no frontmatter), strictly `< 24,000` bytes.
   - **`hooks.json`:** Place at plugin root; use `"type": "command"` with `./` relative paths; handle camelCase JSON stdin/stdout contracts.
   - **`mcp_config.json`:** Use `${PLUGIN_ROOT}` and `${PLUGIN_DATA}`; keep server names short (`<plugin>_<server>_<tool>` < 64 chars); use Streamable HTTP (`url`) or Stdio (`command`/`args`), never legacy SSE.
   - **`sidecars/<id>/sidecar.json`:** Follow verified fields in `references/sidecars-spec.md`.

5. **Validate Strictly & Hand Back:**
   - Call MCP tool `validate_plugin` (or `python3 scripts/validate_plugin.py <target-dir> --strict --json`) AND `agy plugin validate <target-dir> --strict --json`.
   - Fix every error and warning until both report zero findings.
   - Explain to the user how to install/link the plugin (`~/.gemini/config/plugins/<name>` or `.agents/plugins.json`) and remind them to manage it via `[<name>](customization://<dir>)`.
