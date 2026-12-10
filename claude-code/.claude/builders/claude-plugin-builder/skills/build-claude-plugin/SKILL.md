---
name: build-claude-plugin
description: Design, scaffold, implement, and modify custom Claude Code plugins (.claude-plugin/plugin.json, skills/, agents/, hooks/hooks.json, .mcp.json, .lsp.json, userConfig). Activate when the user asks to create or update a Claude Code plugin.
---

# Build Claude Code Plugin

Use this skill to build **Claude Code** plugins conforming to `code.claude.com/docs/en/plugins*`.

## Local Knowledge Base & Tools

Consult bundled references and schemas first:
- `references/plugin-manifest-spec.md` — `.claude-plugin/plugin.json`, `userConfig`, `${CLAUDE_PLUGIN_ROOT}`, `${CLAUDE_PLUGIN_DATA}`, `marketplace.json`.
- `references/skills-and-commands-spec.md` — `skills/<name>/SKILL.md` frontmatter (`allowed-tools`, `agentskills.io`).
- `references/subagents-spec.md` — `agents/*.md` frontmatter, `isolation: worktree`, plugin-subagent security restrictions.
- `references/hooks-spec.md` — `hooks/hooks.json` events (`SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Stop`, `StopFailure`, `SessionEnd`) and handler types (`command`, `http`, `mcp_tool`, `prompt`, `agent`).
- `references/mcp-and-lsp-spec.md` — `.mcp.json` and `.lsp.json` / `lspServers`.

## Workflow

1. **Clarify Capabilities & Target Path:**
   - Confirm components needed (`skills`, `agents`, `hooks`, `.mcp.json`, `.lsp.json`, `userConfig`).
   - Default the target directory to `/home/surya/Workspace/projects/plugin-agent/claude-code/<plugin-name>` unless the user requests another path.

2. **Scaffold from Template:**
   - Call MCP tool `scaffold_plugin` (or run `python3 .claude/builders/claude-plugin-builder/scripts/scaffold_plugin.py --template <tpl> --name <name>`).

3. **Author Components Cleanly:**
   - Place ONLY `plugin.json` inside `.claude-plugin/`. Put `skills/`, `agents/`, `hooks/hooks.json`, `.mcp.json`, and `.lsp.json` at the plugin root.
   - Use `${CLAUDE_PLUGIN_ROOT}` for bundled scripts/binaries and `${CLAUDE_PLUGIN_DATA}` for persistent state across updates.
   - Keep plugin-scoped `agents/*.md` free of ignored `hooks`, `mcpServers`, and `permissionMode` fields.

4. **Validate Strictly:**
   - Call MCP tool `validate_plugin` (or run `python3 .claude/builders/claude-plugin-builder/scripts/validate_plugin.py <target-dir> --strict --json`).
   - Mention how to test locally via `claude --plugin-dir <target-dir>` or `.claude/settings.json`.
