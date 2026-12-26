---
name: build-opencode-plugin
description: Build an OpenCode v2 workspace bundle with skills and MCP, or scaffold a native SDK plugin with server, TUI, RPC, or GUI entrypoints.
---

# Build OpenCode v2 Plugin

Use this skill to build OpenCode v2 workspace bundles and native SDK plugins.

## Local Knowledge Base & Tools

Read local docs under `.opencode/builder/knowledge/` before searching externally:
- `.opencode/builder/knowledge/references/server-plugin-spec.md` — `Plugin.define`, `ctx.tool`, `ctx.permission`, `ctx.shell`, `ctx.storage`, `ctx.event`.
- `.opencode/builder/knowledge/references/tui-gui-rpc-spec.md` — `@opencode/plugin/tui`, `@opencode/plugin/rpc` (`Rpc.define`), `./gui-experimental`, `package.json` `exports`.
- `.opencode/builder/knowledge/references/sdk-embedding-spec.md` — `@opencode-ai/sdk` / `@opencode/sdk` (`createOpencode`, session prompting).
- [OpenCode project integration](../../builder/knowledge/references/project-customizations-spec.md) covers loader paths, skills, MCP, permissions, and instructions.
- `.opencode/builder/knowledge/references/v1-to-v2-and-host-notes.md` — v1 (`@opencode-ai/plugin`) vs v2 (`@opencode/plugin`) & empirical `opencode v2.4.5` constraints.

## Workflow

1. Choose the delivery path.
   - Edit `plugins/<id>/` in the owning repository (`plugin-agent` for the authoring plugin, `plugin-agent-catalog` for applications) and keep OpenCode-specific changes in `variants/opencode/`. Run `pa build <id> --target opencode`.
   - For a standalone project bundle, use the `local-opencode-bundle` template. Put project skills under `.opencode/skills/` and configure MCP through `mcp.servers` as needed.
   - For custom SDK behavior, choose `server-plugin-ts` or `fullstack-tui-rpc-plugin` based on the surfaces the user needs. Use `Plugin.define` for server features and export only implemented package entrypoints. Use the config's `plugins` list to register native packages when needed.
2. For standalone scaffolding, use `opencode_builder_scaffold` or run `python3 .opencode/builder/scripts/scaffold_plugin.py --template <tpl> --name <name>` from `platforms/opencode/`. The default destination is `platforms/opencode/<name>/` in the current checkout.
3. Add enforceable v2 controls to `permissions`. Use an explicit deny rule for `read` of `*.env*` in generated headless bundles. Keep guidance for the agent in `AGENTS.md` or the skill.
4. Run `pa check <id> --target opencode` from the repository root for shared-source packages. For standalone packages, use `opencode_builder_validate` or run `python3 .opencode/builder/scripts/validate_plugin.py <target-dir> --strict --json` from `platforms/opencode/`.
