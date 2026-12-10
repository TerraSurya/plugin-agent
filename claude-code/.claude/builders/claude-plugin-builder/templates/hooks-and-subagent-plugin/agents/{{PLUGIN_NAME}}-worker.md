---
name: {{PLUGIN_NAME}}-worker
description: Isolated worktree subagent for {{DISPLAY_NAME}} analysis and verification.
tools:
  - Read
  - Glob
  - Grep
  - Bash
isolation: worktree
maxTurns: 25
---

Analyze the requested scope and report verified findings concisely.
