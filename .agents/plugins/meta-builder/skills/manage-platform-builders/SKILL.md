---
name: manage-platform-builders
description: Design, inspect, upgrade, and audit the 4 Tier-2 Platform Plugin Builders (Antigravity, Codex, OpenCode v2, and Claude Code) inside plugin-agent/<platform>/. Activate when maintaining or testing platform builders from the root workspace.
---

# Manage Tier-2 Platform Plugin Builders

Use this skill when operating at the root `/home/surya/Workspace/projects/plugin-agent/` workspace to inspect, maintain, upgrade, or verify any of the four Tier-2 Platform Plugin Builders.

## 2-Tier Architecture Contract

1. **Tier 1 (`.agents/plugins/meta-builder/`)**: Maintains the Tier-2 Builders.
2. **Tier 2 (`<platform>/`)**:
   - **Antigravity**: Builder at `antigravity/.agents/plugins/agy-builder/` -> generates Antigravity plugins into `antigravity/<plugin-name>/`.
   - **ChatGPT / Codex**: Builder at `codex/.agents/plugins/codex-plugin-builder/` -> generates Codex/ChatGPT plugins into `codex/<plugin-name>/`.
   - **OpenCode v2**: Builder at `opencode/.opencode/plugins/opencode-plugin-builder/` (`+ .opencode/builder/`) -> generates OpenCode plugins into `opencode/<plugin-name>/`.
   - **Claude Code**: Builder at `claude-code/.claude/builders/claude-plugin-builder/` -> generates Claude Code plugins into `claude-code/<plugin-name>/`.

## Workflow

1. **Inspect Current Builder State**:
   - Call MCP tool `list_platform_builders` (or `python3 .agents/plugins/meta-builder/scripts/audit_builders.py --list --json`).
2. **Modify or Upgrade a Tier-2 Builder**:
   - Keep each platform's native manifest, SDK, and hook contract independent—never force one uniform manifest across platforms.
   - Ensure `scaffold_plugin.py` defaults `--target-dir` to `<platform>/<plugin-name>/` while protecting the Builder's own hidden directory (`.agents/`, `.codex/`, `.opencode/`, `.claude/`, `.claude-plugin/`, `tests/`) and sibling platform folders.
3. **Audit & Run Tests**:
   - Call MCP tool `audit_platform_builder` with `platform="all"` (or run `python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict --json`).
   - Verify all unit tests and native CLI validators (`agy plugin validate --strict --json`) pass with zero findings.
