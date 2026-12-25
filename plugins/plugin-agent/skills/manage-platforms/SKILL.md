---
name: manage-platforms
description: Add new target platform profiles to existing plugins and inspect, maintain, or audit the four native platform builders.
---

# Manage Target Platforms & Platform Builders

Use this skill when adding a new target platform to an existing plugin or maintaining the native platform builders in `plugin-agent`.

## 1. Add a Target Platform to an Existing Plugin

Use the `add_target` MCP tool or CLI to add a platform profile to `plugin-source.json` (works in both monorepo and standalone repos):

```sh
python3 tools/plugin_builder.py add-target <plugin-id-or-standalone-path> \
  --target <antigravity|codex-local|chatgpt-web|opencode|claude-code|cursor> \
  --capability skills
```

Then:

1. Create `variants/<target>/` if the target needs `append.md`, `frontmatter.json`, or native files.
2. Update `components[].platforms` in `plugin-source.json` for every component supported on the new target.
3. Validate and build the new target:

```sh
python3 tools/plugin_builder.py validate-contract <plugin-id-or-standalone-path>
python3 tools/plugin_builder.py check <plugin-id> --target <target>
python3 tools/plugin_builder.py build <plugin-id> --target <target>
```

## 2. Maintain the Four Native Platform Builders

Use `list_platform_builders` to inspect existing templates and native app plugins. The platform builders live in their native workspace locations:

| Platform | Builder path |
| --- | --- |
| Antigravity | `antigravity/.agents/plugins/agy-builder/` |
| Codex | `codex/.agents/plugins/codex-plugin-builder/` |
| OpenCode | `opencode/.opencode/plugins/opencode-plugin-builder/` and `opencode/.opencode/builder/` |
| Claude Code | `claude-code/.claude/builders/claude-plugin-builder/` |

Each native builder scaffolds its own applications into `<platform>/<plugin-name>/`. Keep the platform's manifest, SDK, and hook contract when editing its builder. After changing any platform builder, run `audit_platform_builder` or:

```sh
python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict --json
```
