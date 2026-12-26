# OpenCode v2 project integration

## Workspace bundles

The shared Meta Builder generates OpenCode workspaces with `.opencode/skills/<id>/SKILL.md` and `opencode.json`. Keep skill IDs stable and match the repository's `name` to the directory. Give each skill a description that helps the agent choose it. Keep supporting files inside the skill directory and link them from the skill. [Skills](https://opencode.ai/docs/skills/)

Use `mcp.servers.<id>` in `opencode.json` for MCP. Set `disabled: true` to keep a server disconnected. Generated servers default to `disabled: false`. A local server uses `type: "local"` and a `command` argument array. A remote server uses `type: "remote"` and a `url`. The Factory I/O package controls its read-only surface in the MCP server. [MCP servers](https://opencode.ai/docs/mcp-servers/)

Project-local commands and agents use `.opencode/commands/` and `.opencode/agents/` when the project needs them. [Commands](https://opencode.ai/docs/commands/) · [Agents](https://opencode.ai/docs/agents/)

### Migrating existing projects

Back up the config before following the [OpenCode v2 migration guide](https://opencode.ai/docs/migrate-v1). Move each direct `mcp.<id>` entry under `mcp.servers`, invert `enabled` to `disabled`, and convert the `permission` map to ordered `permissions` rules. Preserve deny rules and review conflicts before enabling a server. Check the result with `opencode debug config` and `opencode mcp list`. If the first query returns an empty list during startup, retry after the background service has initialized.

Plugin Agent accepts legacy MCP source entries for import. Sync stops before patching a legacy target, including an existing `.opencode/opencode.json`. For v2 targets the adapter merges only the selected server keys. It leaves project permissions, sibling servers and unrelated settings under user control.

## SDK plugins

Use `@opencode/plugin` and `Plugin.define` for native server behavior. Declare only the entrypoints implemented by the package. The server entry can use `.` or `./server`, and optional surfaces use `./tui`, `./gui-experimental`, or `./rpc`. TUI-only registrations use `cli.json(c)`. [Build plugins](https://opencode.ai/docs/build/plugins/) · [Plugins](https://opencode.ai/docs/plugins/)

Register packages in `opencode.json(c)` under `plugins`. For a local registration, point to a directory relative to that config file. The loader also discovers direct `.ts` or `.js` files and immediate plugin packages under `.opencode/plugins/` and the equivalent global config directory. A repository-root `plugins/` directory requires explicit registration. In this repo that directory holds canonical build inputs. [Plugin discovery](https://opencode.ai/docs/plugins/#discover)

## Instructions, permissions, and references

- Put project authoring guidance in `AGENTS.md`. The optional `instructions` array can load additional instruction files. [Instructions](https://opencode.ai/docs/instructions/)
- Use `permissions` in `opencode.json(c)` to control tool actions. Each rule has `action`, `resource`, and `effect`. The last matching rule wins. The legacy `permission` map is a migration format. [Permissions](https://opencode.ai/docs/permissions/)
- Link bundled documentation directly from `SKILL.md`. Use the native `references` config when the client needs to attach an external directory or Git repository by alias. [References](https://opencode.ai/docs/references/)

This v2 example denies the same environment file pattern used in the generated OpenCode workspaces.

```json
{
  "$schema": "https://opencode.ai/config.json",
  "permissions": [
    { "action": "read", "resource": "*.env*", "effect": "deny" }
  ]
}
```
