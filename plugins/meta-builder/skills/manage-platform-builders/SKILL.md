---
name: manage-platform-builders
description: Discover canonical plugin sources, build and check target packages, and inspect or audit the four platform builders in plugin-agent.
---

# Manage platform builders

Use this skill with a trusted checkout of `plugin-agent`. Start the MCP client with `PLUGIN_AGENT_WORKSPACE` set to the absolute checkout path. If configuring the server manually, pass `--workspace /absolute/path/to/plugin-agent` after the script path. The root Antigravity compatibility entry point already supplies its checkout path.

## Build and check packages

1. Use `catalog` to discover plugin sources, declared targets, and prerequisites.
2. For a new shared source, use `init` with `plugin`, one or more `targets`, and optional `display_name`. Edit the generated source manifest and starter skill.
3. For a platform-specific template, discover its name with `list_platform_builders`, then call `scaffold_native` with `plugin`, `target`, and `template`.
4. Run `check` and `build` with the source name as `plugin` and one declared profile as `target`.
5. Repeat for the other supported profiles affected by the change. Read the reports for validation results. Set `replace` to `true` to rebuild an existing generated package.

From the checkout root, the same operations are available through the CLI.

```sh
python3 tools/plugin_builder.py --workspace "$PWD" catalog
python3 tools/plugin_builder.py --workspace "$PWD" build meta-builder --target codex-local
python3 tools/plugin_builder.py --workspace "$PWD" check meta-builder --target codex-local
```

## Maintain the platform builders

Use `list_platform_builders` to inspect existing templates and app plugins. The platform builders live in their native workspace locations.

| Platform | Builder path |
| --- | --- |
| Antigravity | `antigravity/.agents/plugins/agy-builder/` |
| Codex | `codex/.agents/plugins/codex-plugin-builder/` |
| OpenCode | `opencode/.opencode/plugins/opencode-plugin-builder/` and `opencode/.opencode/builder/` |
| Claude Code | `claude-code/.claude/builders/claude-plugin-builder/` |

Each native builder scaffolds its own applications into `<platform>/<plugin-name>/`. Keep the platform's manifest, SDK, and hook contract when editing its builder. After changing a platform builder, run `audit_platform_builder` for that platform or run the strict audit for all four builders from the checkout root.

```sh
python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict --json
```
