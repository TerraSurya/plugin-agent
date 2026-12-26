---
name: validate-codex-plugin
description: Validate an OpenAI Codex or ChatGPT package for manifest, skills, MCP transport, target surface, and marketplace compatibility. Use after a scaffold or plugin update.
---

# Validate a ChatGPT or Codex plugin

1. Call `validate_plugin` with the plugin or marketplace path, `strict=true`, and the target surface (`all`, `chatgpt`, or `codex-local`). From `platforms/codex/` use `python3 .agents/plugins/codex-plugin-builder/scripts/validate_plugin.py <target-dir> --strict --surface all --json` if MCP is unavailable.
2. Fix each finding. Agent Plugins discover root `plugin.json`, `skills/`, and optional `mcp.json`. Codex compatibility manifests can declare a skills path and `.mcp.json` in `.codex-plugin/plugin.json`. For portable targets, check that remote MCP uses HTTPS and that the workflow can run without stdio, a local executor, or local hooks.
3. Verify package discovery, authentication, and workflow behavior in the intended client. An `ok: true` report covers files and structure. Report live checks separately.
