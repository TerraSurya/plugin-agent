---
name: validate-claude-plugin
description: Validate a Claude Code plugin directory for .claude-plugin/ layout hygiene, path traversal, SKILL.md limits, plugin-subagent security rules, hooks schema, and MCP/LSP configs.
---

# Validate Claude Code Plugin

Use this skill to audit any custom or existing Claude Code plugin directory.

## Validation Steps

1. Call MCP tool `validate_plugin` (`strict=true`), OR run:
   `python3 .claude/builders/claude-plugin-builder/scripts/validate_plugin.py <target-dir> --strict --json`
2. If the `claude` binary is installed locally, the validator also delegates to `claude plugin validate <target-dir>`.
3. Review findings across:
   - `.claude-plugin/` layout rule (no `skills/`, `agents/`, `hooks/`, `commands/` nested inside `.claude-plugin/`).
   - Manifest `name` (kebab-case), `version`, `userConfig`, and component path traversal (`..`).
   - `skills/*/SKILL.md` (`name` <= 64 chars matching directory, `description` <= 1024 chars).
   - `agents/*.md` (`name`, `description`, warning on ignored `hooks`/`mcpServers`/`permissionMode` in plugin subagents).
   - `hooks/hooks.json` valid event names and handler types (`command`, `http`, `mcp_tool`, `prompt`, `agent`).
   - `.mcp.json` and `.lsp.json` structure.
4. Fix all findings and re-run until `ok: true`.
