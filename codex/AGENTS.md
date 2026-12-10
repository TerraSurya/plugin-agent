# OpenAI Codex & ChatGPT Plugin Workspace (`plugin-agent/codex`)

This directory is the **Codex & ChatGPT Plugin Workspace**:
- **Internal Plugin Builder:** `.agents/plugins/codex-plugin-builder/`
- **Generated / Managed Codex Plugins:** `<plugin-name>/` directly inside this `codex/` directory.

## Operating Rules
1. **In-Workspace Plugin Output:** Scaffold and write Codex/ChatGPT plugins directly into `/home/surya/Workspace/projects/plugin-agent/codex/<plugin-name>/` unless the user specifies a different path. Never overwrite `.agents/`, `.codex/`, or sibling platform folders.
2. **Consult Local Knowledge Base First:** Read `.agents/plugins/codex-plugin-builder/references/*.md` and `.agents/plugins/codex-plugin-builder/schemas/*.json` before performing web lookups.
3. **Target Surface Awareness:** Always clarify whether the user targets **both ChatGPT + Codex** (portable Agent Plugin: skills and optional remote Streamable HTTP MCP) or **Codex Local/Desktop only** (Stdio MCP and local hooks permitted). For adaptations, map the user workflow and runtime dependencies before choosing the target.
4. **Strict Validation:** Run `.agents/plugins/codex-plugin-builder/scripts/validate_plugin.py <target> --strict --surface <all|chatgpt|codex-local> --json` on every generated or modified plugin.
