---
name: build-opencode-plugin
description: Design, scaffold, and build custom OpenCode v2 plugins (@opencode/plugin Plugin.define, TUI, RPC, GUI, SDK, and .opencode/ skills, commands, agents). Activate when the user asks to create or update an OpenCode plugin.
---

# Build OpenCode v2 Plugin

Use this skill to design, scaffold, and implement custom **OpenCode v2** plugins and `.opencode/` extensions cleanly into a user-specified external directory.

## Local Knowledge Base & Tools

Read local docs under `.opencode/builder/knowledge/` before searching externally:
- `.opencode/builder/knowledge/references/server-plugin-spec.md` — `Plugin.define`, `ctx.tool`, `ctx.permission`, `ctx.shell`, `ctx.storage`, `ctx.event`.
- `.opencode/builder/knowledge/references/tui-gui-rpc-spec.md` — `@opencode/plugin/tui`, `@opencode/plugin/rpc` (`Rpc.define`), `./gui-experimental`, `package.json` `exports`.
- `.opencode/builder/knowledge/references/sdk-embedding-spec.md` — `@opencode-ai/sdk` / `@opencode/sdk` (`createOpencode`, session prompting).
- `.opencode/builder/knowledge/references/project-customizations-spec.md` — `opencode.json`, `.opencode/{plugins,skills,commands,agents}`.
- `.opencode/builder/knowledge/references/v1-to-v2-and-host-notes.md` — v1 (`@opencode-ai/plugin`) vs v2 (`@opencode/plugin`) & empirical `opencode v2.4.5` constraints.

## Workflow

1. **Choose Architecture & Output Directory:**
   - **NPM / Standalone Multi-Part Plugin (`server-plugin-ts` or `fullstack-tui-rpc-plugin`):** Best for reusable tools, TUI widgets, typed RPC contracts, or distribution via npm / `opencode.json` `"plugins"`.
   - **Project-Local `.opencode/` Bundle (`local-opencode-bundle`):** Best for repo-scoped plugins + skills + slash commands + custom subagents.
   - Default output to `/home/surya/Workspace/projects/plugin-agent/opencode/<plugin-name>` unless the user requests another path.

2. **Scaffold:**
   - Use `opencode_builder_scaffold` (or `python3 .opencode/builder/scripts/scaffold_plugin.py --template <tpl> --name <name>`).

3. **Author v2 Code & Config:**
   - Use `Plugin.define({ id, async setup(ctx) { ... } })` from `@opencode/plugin`.
   - Declare subpath `exports` (`.`, `./tui`, `./rpc`, `./gui-experimental`) in `package.json` matching real source files.
   - In `opencode.json`, set `"$schema": "https://opencode.ai/config.json"` and use v2 `"plugins": [...]`.
   - Guard headless runs by explicitly denying `*.env*` in `permission.read` instead of leaving default `ask` behavior.

4. **Validate Strictly:**
   - Use `opencode_builder_validate` (or `python3 .opencode/builder/scripts/validate_plugin.py <target-dir> --strict --json`) and fix all errors/warnings.
