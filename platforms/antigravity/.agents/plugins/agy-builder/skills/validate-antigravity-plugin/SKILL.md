---
name: validate-antigravity-plugin
description: Validate and audit a Google Antigravity plugin against schemas/v1/plugin.json, component contracts, byte limits, and agy plugin validate --strict --json. Activate when the user asks to check, debug, or certify an Antigravity plugin.
---

# Validate Google Antigravity Plugin

Use this skill to audit any custom or existing Antigravity plugin directory for strict compatibility.

## Validation Pipeline

1. **Run Bundled Strict Validator:**
   - Call MCP tool `validate_plugin` with `strict=true`, OR run:
     `python3 scripts/validate_plugin.py <target-dir> --strict --json`
   - Checks:
     - `plugin.json` (or `.antigravity-plugin/plugin.json`) JSONC syntax, required/allowed keys (`additionalProperties: false`), kebab-case `name`, `displayName` prefix/suffix rules, `logo` extension & relative path existence, `suggestedPrompts` count (<= 3).
     - `skills/*/SKILL.md` YAML frontmatter (`name` matches folder, non-empty `description`).
     - `agents/*.md` YAML frontmatter (`name`, `description`, `subagent`, `mainAgent`, native tool names).
     - `rules/AGENTS.md` (and any `rules/*.md`) per-file size `< 24,000` bytes.
     - `hooks.json` located at plugin root (detects misplaced `hooks/hooks.json`), valid event names, grouped vs flat structure, `"type": "command"`.
     - `mcp_config.json` valid `mcpServers` map, no legacy `/sse` transport URLs, valid `variables` declarations for `${VAR}` placeholders, short server keys.
     - `sidecars/*/sidecar.json` valid required fields and UI entrypoint enum checks.

2. **Run Official Antigravity CLI Validator:**
   - Execute:
     `agy plugin validate <target-dir> --strict --json`
   - Confirm `"findings": []` and exit code `0`.

3. **Report & Remediate:**
   - Present findings categorized as **Errors** (loader skips plugin/component), **Warnings** (ignored fields or Marketplace rejections), and **Notes**.
   - Provide exact file-level patches for any non-compliant item and re-run both validators after fixing.
