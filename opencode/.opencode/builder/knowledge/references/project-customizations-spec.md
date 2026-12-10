# OpenCode Project Customizations (`.opencode/` & `opencode.json`)

## 1. Discovery Order (Highest Precedence Last / Merged)
1. Global config (`~/.config/opencode/opencode.json`)
2. Project config (`./opencode.json` or `./opencode.jsonc`)
3. Global plugins (`~/.config/opencode/plugins/`)
4. Project plugins (`./.opencode/plugins/`)

## 2. `.opencode/` Components

- **Local Dependencies (`.opencode/package.json`):** OpenCode's embedded Bun runtime installs dependencies declared in `.opencode/package.json` (e.g., `"@opencode/plugin": "latest"`).
- **Plugins (`.opencode/plugins/<name>/index.ts`):** Auto-loaded local `Plugin.define` plugins.
- **Skills (`.opencode/skills/<name>/SKILL.md`):** YAML frontmatter with `name` (kebab-case matching directory) and `description`.
- **Commands (`.opencode/commands/<name>.md`):** Custom slash commands (`description`, optional `agent`, `model`, body with `$ARGUMENTS`). Nested paths like `team/review.md` map to `/team/review`.
- **Agents (`.opencode/agents/<name>.md`):** YAML frontmatter (`description`, `mode: subagent`, optional `model`, `permissions`) + system prompt body.

## 3. `opencode.json` Configuration
```json
{
  "$schema": "https://opencode.ai/config.json",
  "plugins": [
    "opencode-my-plugin"
  ]
}
```
