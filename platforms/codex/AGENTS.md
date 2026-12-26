# OpenAI Codex & ChatGPT Plugin Workspace (`plugin-agent/platforms/codex`)

This directory is the **Codex & ChatGPT Plugin Workspace**:
- **Internal Plugin Builder:** `.agents/plugins/codex-plugin-builder/`
- **Native templates:** Use a local staging directory for experiments. The builder stays in this workspace.

## Operating Rules
1. **Plugin destination:** Follow [plugin placement](../../docs/plugin-placement.md) before creating or importing a plugin. Keep application sources in their owning repository. Never overwrite the internal builder or sibling platform workspaces.
2. **Consult Local Knowledge Base First:** Read `.agents/plugins/codex-plugin-builder/references/*.md` and `.agents/plugins/codex-plugin-builder/schemas/*.json` before performing web lookups.
3. **Target Surface Awareness:** Always clarify whether the user targets **both ChatGPT + Codex** (portable Agent Plugin: skills and optional remote Streamable HTTP MCP) or **Codex Local/Desktop only** (Stdio MCP and local hooks permitted). For adaptations, map the user workflow and runtime dependencies before choosing the target.
4. **Strict Validation:** Run `.agents/plugins/codex-plugin-builder/scripts/validate_plugin.py <target> --strict --surface <all|chatgpt|codex-local> --json` on every generated or modified plugin.
