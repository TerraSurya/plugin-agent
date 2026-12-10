---
name: validate-opencode-plugin
description: Validate an OpenCode v2 plugin package or .opencode/ workspace bundle against package.json exports, @opencode/plugin v2 APIs, opencode.json schema, and frontmatter rules.
---

# Validate OpenCode v2 Plugin

Use this skill to audit any OpenCode plugin package or `.opencode/` configuration bundle.

## Checks Performed

1. Call `opencode_builder_validate` (or run `python3 .opencode/builder/scripts/validate_plugin.py <target-dir> --strict --json`):
   - Verifies `package.json` (`"type": "module"`, `@opencode/plugin` dependency, subpath `exports` targets exist on disk).
   - Flags deprecated v1 `@opencode-ai/plugin` usage or legacy `opencode.json` `"plugin"` singular key.
   - Verifies `Plugin.define({ id, setup })` in server/TUI entrypoints and `Rpc.define({ id, methods })` in RPC entrypoints.
   - Checks `opencode.json` `$schema` and warns when `permission.read` omits explicit `*.env*` deny protections (which cause interactive `ask` hangs in headless `opencode run`).
   - Validates `.opencode/skills/*/SKILL.md`, `.opencode/commands/*.md`, and `.opencode/agents/*.md` frontmatter.
2. Remediate all reported findings and re-run until `ok: true`.
