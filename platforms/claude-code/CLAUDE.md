# Claude Code Plugin Workspace (`plugin-agent/platforms/claude-code`)

This directory is the **Claude Code Plugin Workspace**:
- **Internal Plugin Builder:** `.claude/builders/claude-plugin-builder/`
- **Native templates:** Use a local staging directory for experiments. The builder stays in this workspace.

## Operating Rules
1. **Plugin destination:** Follow [plugin placement](../../docs/plugin-placement.md) before creating or importing a plugin. Keep application sources in their owning repository. Never overwrite the internal builder or sibling platform workspaces.
2. **Use Bundled Knowledge Base First:** Consult `.claude/builders/claude-plugin-builder/references/*.md` and `.claude/builders/claude-plugin-builder/schemas/*.json` before performing web searches.
3. **Strict `.claude-plugin/` Hygiene:** Only `plugin.json` belongs inside `.claude-plugin/`. All `skills/`, `commands/`, `agents/`, `hooks/`, `.mcp.json`, and `.lsp.json` belong at the plugin root.
4. **Always Validate:** Run `.claude/builders/claude-plugin-builder/scripts/validate_plugin.py <target> --strict --json` (and `claude plugin validate <target>` if `claude` CLI is installed) before reporting completion.
