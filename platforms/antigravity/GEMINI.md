# Google Antigravity Workspace (`plugin-agent/platforms/antigravity`)

This directory is the **Google Antigravity Plugin Workspace**:
- **Internal Plugin Builder:** `.agents/plugins/agy-builder/`
- **Native templates:** Use a local staging directory for experiments. The builder stays in this workspace.

## Core Operating Rules
1. **Plugin destination:** Follow [plugin placement](../../docs/plugin-placement.md) before creating or importing a plugin. Keep application sources in their owning repository. Never overwrite the internal builder or sibling platform workspaces.
2. **Use Local Knowledge Base First:** Consult the bundled specifications, JSON schemas, templates, and examples inside `.agents/plugins/agy-builder/` (`references/`, `schemas/`, `templates/`, `examples/`) before doing external web searches.
3. **Validate Strictly:** Every created or modified Antigravity plugin must pass both `.agents/plugins/agy-builder/scripts/validate_plugin.py --strict` and `agy plugin validate <target> --strict --json` before reporting completion.
4. **Register Local Plugins:** When adding a new plugin folder inside `platforms/antigravity/`, include its relative path in `.agents/plugins.json` if project-local activation is desired.
