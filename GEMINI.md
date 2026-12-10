# Plugin-Agent — 2-Tier Master Meta-Builder Workspace

This root directory (`/home/surya/Workspace/projects/plugin-agent`) hosts the **Tier-1 Master Meta-Builder** (`.agents/plugins/meta-builder`).

## Operating Hierarchy

1. **Tier 1 — Master Meta-Builder (`.agents/plugins/meta-builder/`)**:
   - Maintains, upgrades, and audits the four native Tier-2 Platform Plugin Builders inside `antigravity/`, `codex/`, `opencode/`, and `claude-code/`.
2. **Tier 2 — Platform Workspaces & In-Folder App Plugins (`<platform>/`)**:
   - Each platform folder stores its Builder cleanly inside its native hidden config directory:
     - `antigravity/.agents/plugins/agy-builder/`
     - `codex/.agents/plugins/codex-plugin-builder/`
     - `opencode/.opencode/plugins/opencode-plugin-builder/` (`+ .opencode/builder/`)
     - `claude-code/.claude/builders/claude-plugin-builder/`
   - Plugins built *for* an application live directly inside that platform's folder: `plugin-agent/<platform>/<plugin-name>/` (e.g. `antigravity/orchestra-platform/`, `antigravity/colab-cli/`).
