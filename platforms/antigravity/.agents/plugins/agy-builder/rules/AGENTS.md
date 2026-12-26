# Antigravity Plugin Builder Guardrails

Follow these non-negotiable platform rules whenever designing, editing, or validating a Google Antigravity plugin:

1. **Manifest (`plugin.json`):**
   - Place `plugin.json` at the plugin root (or `.antigravity-plugin/plugin.json` only when targeting cross-editor repositories).
   - Set `"$schema": "https://antigravity.google/schemas/v1/plugin.json"`.
   - Top-level `plugin.json` rejects unknown keys (`additionalProperties: false` — unknown fields are silently discarded by the runtime and flagged by `--strict`). Allowed keys: `$schema`, `name`, `displayName`, `version`, `description`, `author`, `homepage`, `repository`, `logo`, `suggestedPrompts`, `disabled`.
   - `name` must be lowercase kebab-case (`^[a-z0-9]+(-[a-z0-9]+)*$`).
   - For a Plugin Agent package, use `PA - App Name - Plugin Name` for `displayName`. Prefer the shared `scaffold-native` command with `--app-name` and `--display-name` when creating it. Preserve the manifest `name` and MCP server keys when updating an existing label.
   - `displayName` must not begin with `"Antigravity"`, `"Gemini"`, `"Claude"`, or `"Cursor"`, and should avoid redundant suffixes like `"Plugin"` or `"MCP"`.
   - `suggestedPrompts`: recommend at most 3 non-empty strings.
   - `logo`: relative path ending in `.png`, `.svg`, `.jpg`, `.jpeg`, or `.webp` (never URLs or absolute paths).

2. **Component Placement & Limits:**
   - **Skills (`skills/<skill-name>/SKILL.md`):** YAML frontmatter requires `name` (matching directory name, lowercase kebab-case) and non-empty `description`.
   - **Agents (`agents/<agent-name>.md`):** YAML frontmatter requires `name`, `description`, `subagent: true`, `mainAgent: false`, and explicit native `tools` (e.g., `[read_file, edit_file, write_file, run_command, manage_task, search_web]`).
   - **Rules (`rules/AGENTS.md`):** Consolidate plugin rules into `rules/AGENTS.md` (plain markdown without frontmatter, strictly under `24,000` bytes).
   - **Hooks (`hooks.json`):** Native plugins MUST place `hooks.json` directly at the plugin root (`<plugin>/hooks.json`), NEVER `hooks/hooks.json`. Only `"type": "command"` is supported; `PreToolUse`/`PostToolUse` use `{matcher, hooks[]}`, while `SessionStart`/`PreInvocation`/`PostInvocation`/`Stop` are flat lists. Payloads use camelCase.
   - **MCP (`mcp_config.json`):** Only Stdio (`command`, `args`, `env`, `cwd`) and Streamable HTTP (`url`, `headers`, `variables`, `disabled`) are supported; legacy HTTP+SSE is unsupported. Use `${PLUGIN_ROOT}` and `${PLUGIN_DATA}`. Keep server keys short so `<plugin>_<server>_<tool>` fits under 64 chars.
   - **Sidecars (`sidecars/<id>/sidecar.json`):** Keep sidecar declarations strictly in `sidecars/<id>/sidecar.json` (never add an unsupported top-level `sidecars` key in `plugin.json`).

3. **Output Placement & Validation:**
   - Place Antigravity app plugins in `plugin-agent/platforms/antigravity/<plugin-name>/` (or a user-specified target path), keeping `.agents/plugins/agy-builder/` untouched as the Builder's internal source.
   - Always run both `validate_plugin.py --strict` and `agy plugin validate <target> --strict --json` before concluding.
   - Link installed plugins in user replies using `[<name>](customization://<dir>)` (keyed on install directory name, never `plugin://`).
