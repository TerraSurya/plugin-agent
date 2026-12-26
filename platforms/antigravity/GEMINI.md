# Google Antigravity Workspace (`plugin-agent/platforms/antigravity`)

This directory is the **Google Antigravity Plugin Workspace**:
- **Internal Plugin Builder:** `.agents/plugins/agy-builder/`
- **Generated / Managed Antigravity Plugins:** `<plugin-name>/` directly inside this `platforms/antigravity/` directory (e.g. `orchestra-platform/`, `colab-cli/`).

## Core Operating Rules
1. **In-Workspace Plugin Output:** Create and maintain Antigravity plugins directly inside `<repo-root>/platforms/antigravity/<plugin-name>/` unless the user explicitly asks for a different path. Never overwrite `.agents/plugins/agy-builder/` or sibling platform folders (`platforms/codex/`, `platforms/opencode/`, `platforms/claude-code/`).
2. **Use Local Knowledge Base First:** Consult the bundled specifications, JSON schemas, templates, and examples inside `.agents/plugins/agy-builder/` (`references/`, `schemas/`, `templates/`, `examples/`) before doing external web searches.
3. **Validate Strictly:** Every created or modified Antigravity plugin must pass both `.agents/plugins/agy-builder/scripts/validate_plugin.py --strict` and `agy plugin validate <target> --strict --json` before reporting completion.
4. **Register Local Plugins:** When adding a new plugin folder inside `platforms/antigravity/`, include its relative path in `.agents/plugins.json` if project-local activation is desired.
