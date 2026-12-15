# Meta Builder workspace rules

The root Antigravity entry point uses the canonical Meta Builder in `plugins/meta-builder/`. Edit that source when changing the shared skill, MCP server, or target profiles.

For new Plugin Agent packages, set the visible title to `PA - App Name - Plugin Name`. Use the app or product family for the middle part, such as `ArtCraft` in `PA - ArtCraft - WordCraft`. Pass the app and plugin label to Meta Builder when creating the package. Keep existing package IDs and MCP server keys when renaming a visible label.

The platform builders live in their native workspaces.

- Antigravity uses `antigravity/.agents/plugins/agy-builder/`.
- Codex uses `codex/.agents/plugins/codex-plugin-builder/`.
- OpenCode uses `opencode/.opencode/plugins/opencode-plugin-builder/` and `opencode/.opencode/builder/`.
- Claude Code uses `claude-code/.claude/builders/claude-plugin-builder/`.

App plugins scaffolded by those builders belong in `<platform>/<plugin-name>/`. After changing a platform builder, run its `audit_platform_builder` MCP tool or run `python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict` from the checkout root.
