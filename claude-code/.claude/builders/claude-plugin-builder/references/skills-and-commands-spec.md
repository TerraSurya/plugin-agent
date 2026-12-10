# Claude Code Skills & Commands Specification

> **Official Source:** `https://code.claude.com/docs/en/skills` and `https://agentskills.io/`

## `skills/<skill-name>/SKILL.md`

```yaml
---
name: pdf-processing
description: Extract PDF text and merge files. Use when handling PDFs.
license: Apache-2.0
compatibility: Requires Python 3.10+
allowed-tools: Read, Grep, Bash
metadata:
  author: team
  version: "1.0"
---
```

### Constraints
- `name` (required): Max 64 chars, lowercase alphanumeric + hyphens, must match directory name `<skill-name>`.
- `description` (required): Max 1024 chars.
- `allowed-tools` (optional): Comma-separated or YAML list of pre-approved Claude Code tools (`Read`, `Write`, `Edit`, `MultiEdit`, `Glob`, `Grep`, `Bash`, `WebSearch`, `WebFetch`).
- Legacy `commands/*.md` remain supported, though `skills/<name>/SKILL.md` is preferred for new plugins.
