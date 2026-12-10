# OpenAI & Agent Skills Specification (`SKILL.md`)

> **Official Sources:**
> - `https://developers.openai.com/plugins/build/skills`
> - `https://agentskills.io/`

## Structure

```text
skills/<skill-name>/
├── SKILL.md       # Required
├── references/    # Optional progressive-disclosure docs
├── scripts/       # Optional helper scripts
└── assets/        # Optional templates/assets
```

## Frontmatter Constraints

- `name` (required): Lowercase alphanumeric + hyphens (`^[a-z0-9]+(-[a-z0-9]+)*$`), max 64 chars, must match directory `<skill-name>`.
- `description` (required): Max 1024 chars. Clearly state **what** the skill does and **when** the model should trigger it.
- Optional standard `agentskills.io` fields: `license`, `compatibility`, `metadata`.

## Design Principle (MCP vs Skills)
- **MCP Server:** Performs authenticated API calls, live data fetching, and controlled execution.
- **Skill (`SKILL.md`):** Teaches the model the step-by-step workflow, sequencing of MCP tool calls, edge-case handling, and output formatting.
