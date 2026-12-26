# Manage Target Platforms & Platform Builders

Use this skill when adding a new target platform to an existing plugin or maintaining the native platform builders in `plugin-agent`.

## 1. Add a Target Platform to an Existing Plugin

Use the `add_target` MCP tool or CLI to add a platform profile to `plugin-source.json` (works in both monorepo and standalone repos):

```sh
pa add-target <plugin-id-or-standalone-path> \
  --target <antigravity|codex-local|chatgpt-web|opencode|claude-code|cursor> \
  --capability skills
```

Then:

1. Create `variants/<target>/` if the target needs `append.md`, `frontmatter.json`, or native files.
2. Update `components[].platforms` in `plugin-source.json` for every component supported on the new target.
3. Validate and build the new target:

```sh
pa validate-contract <plugin-id-or-standalone-path>
pa check --strict <plugin-id> --target <target>
pa build <plugin-id> --target <target>
```

## 2. Maintain the Four Native Platform Builders

Use `list_platform_builders` to inspect existing templates and native app plugins. The platform builders live in their native workspace locations:

| Platform | Builder path |
| --- | --- |
| Antigravity | `platforms/antigravity/.agents/plugins/agy-builder/` |
| Codex | `platforms/codex/.agents/plugins/codex-plugin-builder/` |
| OpenCode | `platforms/opencode/.opencode/plugins/opencode-plugin-builder/` and `platforms/opencode/.opencode/builder/` |
| Claude Code | `platforms/claude-code/.claude/builders/claude-plugin-builder/` |

Each native builder scaffolds its own applications into `platforms/<platform>/<plugin-name>/`. Keep the platform's manifest, SDK, and hook contract when editing its builder. After changing any platform builder, run `audit_platform_builder` or:

```sh
pa audit-builders --strict --json
```

## Registry changes

Read `spec/platforms/README.md` before adding an adapter. Use an existing spec with the same transport and fill every field required by `schema.json`. Distinguish the package ID from the runtime target ID. Check the manifest path and version, skill destination, local and remote MCP shapes, merge keys and capability flags. Avoid claiming support until the host has loaded the package.

Run `pa spec validate <file>`, rebuild `pa`, then run `pa spec validate` and `pa spec list`. Exercise a fresh package and a project with existing settings. Preserve sibling config entries and disabled servers. Check that a second preview is clean. Add a regression test for each host-specific rule. Update the platform documentation and compatibility renderer if the format changes.
