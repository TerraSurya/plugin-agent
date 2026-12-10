# OpenCode v2 Plugin Workspace (`plugin-agent/opencode`)

This workspace is the **OpenCode v2 Plugin Workspace**:
- **Internal Plugin Builder:** `.opencode/plugins/opencode-plugin-builder/` + `.opencode/builder/{knowledge,scripts}/`
- **Generated / Managed OpenCode Plugins:** `<plugin-name>/` directly inside this `opencode/` directory.

## Operating Rules
1. **In-Workspace Plugin Output:** Create OpenCode v2 plugins directly inside `/home/surya/Workspace/projects/plugin-agent/opencode/<plugin-name>/` unless the user asks for another path. Never overwrite `.opencode/` or sibling platform folders.
2. **Use Local Knowledge Base First:** Consult `.opencode/builder/knowledge/references/*.md` and `.opencode/builder/knowledge/schemas/*.json` before external web lookups.
3. **Target OpenCode v2 APIs:** Use `@opencode/plugin` (`Plugin.define({ id, setup })`), `@opencode/plugin/tui`, `@opencode/plugin/rpc`, and `opencode.json` `"plugins"`.
4. **Always Validate:** Run `python3 .opencode/builder/scripts/validate_plugin.py <target> --strict --json` (or `opencode_builder_validate`) before concluding any plugin task.
