# Antigravity Skills, Agents, and Rules Specification

## 1. Skills (`skills/<skill-name>/SKILL.md`)

Conforms to the open Agent Skills standard (`https://agentskills.io/`). Loaded via progressive disclosure (only `name` and `description` are injected initially; full markdown is read when activated).

### Required Frontmatter
```yaml
---
name: my-skill-name
description: >-
  Third-person summary of what this skill does and exact trigger conditions.
---
```
- `name` (required): Lowercase hyphenated (`^[a-z0-9]+(-[a-z0-9]+)*$`), max 64 chars, **must match** the parent folder name `<skill-name>`.
- `description` (required): Non-empty string, max 1024 chars.
- Optional subdirectories inside `skills/<skill-name>/`: `scripts/`, `references/`, `examples/`, `resources/`.

---

## 2. Subagents (`agents/<agent-name>.md`)

Markdown file with YAML frontmatter defining a custom subagent and its system prompt body.

### Recommended Frontmatter
```yaml
---
name: my-auditor
description: Audits repository compliance and runs validation suites.
subagent: true
mainAgent: false
tools:
  - read_file
  - edit_file
  - write_file
  - run_command
  - manage_task
  - search_web
---
```
- `name`: Lowercase kebab-case; avoid built-in collisions (`self`, `browser`, `research`, `deepagent`, `review-agent`).
- `description`: Required.
- `subagent: true` and `mainAgent: false`: Ensures the agent runs strictly as an invokable subagent.
- `tools`: Explicitly declare Antigravity native tool names (`read_file`, `edit_file`, `write_file`, `run_command`, `manage_task`, `search_web`). Omitting `tools` restricts the subagent to a small read-only default set.

---

## 3. Rules (`rules/AGENTS.md`)

- **Consolidated File:** Place plugin rules in `rules/AGENTS.md` (preferred over multiple rule files).
- **Format:** Plain markdown **without frontmatter** for plugin `rules/AGENTS.md`; always active while the plugin is enabled.
- **Size & Budget Limits:**
  - Per-file cap: **`24,000` bytes** (`24 KB`). Exceeding this triggers line-boundary truncation.
  - Aggregate rules budget across user/workspace/non-builtin plugins: **`20,000` tokens** (`defaultRulesBudget`). Over-budget rules degrade to file path pointers instead of full inline text.
