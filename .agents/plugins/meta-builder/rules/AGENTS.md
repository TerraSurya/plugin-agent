# Master Meta-Builder Rules (`plugin-agent` Root)

This repository uses a **2-Tier Plugin Builder Architecture**:

1. **Tier 1 — Master Meta-Builder (`.agents/plugins/meta-builder/`)**:
   - Runs in Google Antigravity when opened at the root `/home/surya/Workspace/projects/plugin-agent/`.
   - Designs, audits, updates, and tests the four **Tier-2 Platform Plugin Builders** (`antigravity/`, `codex/`, `opencode/`, `claude-code/`).
2. **Tier 2 — Platform Workspaces & Native Builders (`<platform>/`)**:
   - Each platform folder (`antigravity/`, `codex/`, `opencode/`, `claude-code/`) contains its own native Plugin Builder stored inside that platform's hidden config directory:
     - `antigravity/.agents/plugins/agy-builder/`
     - `codex/.agents/plugins/codex-plugin-builder/`
     - `opencode/.opencode/plugins/opencode-plugin-builder/` + `opencode/.opencode/builder/`
     - `claude-code/.claude/builders/claude-plugin-builder/`
   - **App Plugin Placement Rule**: Custom plugins built *for* a target platform belong directly inside that platform's workspace folder (`plugin-agent/<platform>/<plugin-name>/`), cleanly separated from the Builder's hidden internal source directory.
   - Always run `audit_builders.py --strict` (or MCP tool `audit_platform_builder`) after updating any Tier-2 Builder.
