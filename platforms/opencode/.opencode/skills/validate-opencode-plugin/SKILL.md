---
name: validate-opencode-plugin
description: Validate an OpenCode v2 workspace bundle or native SDK plugin, including its applicable loader configuration, package entrypoints, permissions, and skill frontmatter.
---

# Validate OpenCode v2 Plugin

1. Identify the package type using the [OpenCode project integration reference](../../builder/knowledge/references/project-customizations-spec.md).
2. For shared-source packages, run `pa check <id> --target opencode --strict` from the repository root (or add `--native` in a trusted checkout). For standalone packages, use `opencode_builder_validate` or run `python3 .opencode/builder/scripts/validate_plugin.py <target-dir> --strict --json` from `platforms/opencode/`.
3. Check the components present in the package.
   - For a workspace bundle, check skill and optional command or agent frontmatter. If MCP is configured, verify the `mcp.servers` entries and their connection in OpenCode when the prerequisites are available.
   - For a native SDK package, check applicable entrypoints, module type, dependencies, and that declared exports resolve. Check `Plugin.define` or `Rpc.define` where implemented and flag the v1 dependency `@opencode-ai/plugin` or singular `plugin` config key.
   - For a headless config, check the explicit read-deny rule for `*.env*`. Use the v2 `permissions` array for new workspace bundles. The validator also recognizes the legacy `permission.read` map in compatibility packages.
4. Fix reported issues and rerun until `ok: true`. Record static validation and OpenCode runtime checks separately.
