# Claude Code Subagents Specification (`agents/*.md`)

> **Official Source:** `https://code.claude.com/docs/en/sub-agents`

## Frontmatter Fields

```yaml
---
name: safe-refactor
description: Refactors code in an isolated worktree and runs tests.
model: sonnet
effort: medium
tools:
  - Read
  - Write
  - Edit
  - Glob
  - Grep
  - Bash
disallowedTools:
  - WebSearch
isolation: worktree
background: true
maxTurns: 30
---
```

## Critical Plugin Security Rule

For security reasons, **plugin-scoped subagents** (`agents/*.md` shipped inside a plugin) ignore inline `hooks`, `mcpServers`, and `permissionMode` frontmatter properties. Declare plugin-wide hooks in `hooks/hooks.json` and plugin MCP servers in `.mcp.json` instead.
