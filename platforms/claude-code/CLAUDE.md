# Claude Code Plugin Workspace (`plugin-agent/platforms/claude-code`)

This directory is the **Claude Code Plugin Workspace**:
- **Internal Plugin Builder:** `.claude/builders/claude-plugin-builder/`
- **Generated / Managed Claude Code Plugins:** `<plugin-name>/` directly inside this `platforms/claude-code/` directory.

## Operating Rules
1. **In-Workspace Plugin Output:** Create Claude Code plugins directly inside `<repo-root>/platforms/claude-code/<plugin-name>/` unless the user specifies another path. Never overwrite `.claude/`, `.claude-plugin/`, or sibling platform folders.
2. **Use Bundled Knowledge Base First:** Consult `.claude/builders/claude-plugin-builder/references/*.md` and `.claude/builders/claude-plugin-builder/schemas/*.json` before performing web searches.
3. **Strict `.claude-plugin/` Hygiene:** Only `plugin.json` belongs inside `.claude-plugin/`. All `skills/`, `commands/`, `agents/`, `hooks/`, `.mcp.json`, and `.lsp.json` belong at the plugin root.
4. **Always Validate:** Run `.claude/builders/claude-plugin-builder/scripts/validate_plugin.py <target> --strict --json` (and `claude plugin validate <target>` if `claude` CLI is installed) before reporting completion.
