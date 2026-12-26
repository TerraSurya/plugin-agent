# Meta Builder workspace rules

The root Antigravity entry point uses the canonical Plugin Agent package in `plugins/plugin-agent/`. Edit that source when changing the shared skill, MCP server, or target profiles.

For new Plugin Agent packages, set the visible title to `PA - App Name - Plugin Name`. Use the app or product family for the middle part, such as `ArtCraft` in `PA - ArtCraft - WordCraft`. Pass the app and plugin label to `pa init` when creating the package. Keep existing package IDs and MCP server keys when renaming a visible label.

The platform builders live in their native workspaces.

- Antigravity uses `platforms/antigravity/.agents/plugins/agy-builder/`.
- Codex uses `platforms/codex/.agents/plugins/codex-plugin-builder/`.
- OpenCode uses `platforms/opencode/.opencode/plugins/opencode-plugin-builder/` and `platforms/opencode/.opencode/builder/`.
- Claude Code uses `platforms/claude-code/.claude/builders/claude-plugin-builder/`.

Choose a [source repository](../../docs/plugin-placement.md) before scaffolding or importing a plugin. Treat builder output under `platforms/` as local staging. Commit application code to its owning repository. After changing a platform builder, run its `audit_platform_builder` MCP tool or run `pa audit-builders --strict` from the checkout root.
