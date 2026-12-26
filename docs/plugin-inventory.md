# Inspect native plugin registrations

Use the development build of `pa` on Linux. Put the trusted host CLI on PATH and run the query from the directory whose context you want to inspect. Use `pa catalog` for packages in a source checkout.

```sh
pa plugins capabilities
pa plugins list --target codex
pa plugins list --target antigravity --json
pa plugins list --target claude-code --available --json
```

`capabilities` runs without a host installation. It reports adapter support. A `native-only` operation exists in the tested host CLI and remains unavailable through `pa`. A dash means unsupported.

| Host CLI tested | Inventory | Available offers | Install | Enable / disable | Update | Remove | Rollback |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Codex 0.174.0 (`codex`) | Yes | Yes | Native only | — | — | Native only | — |
| Antigravity 1.6.4 (`agy`) | Yes | — | Native only | Native only | — | Native only | — |
| Claude Code 2.1.358 (`claude`) | Yes | Yes | Native only | Native only | Native only | Native only | — |
| OpenCode and Cursor | — | — | — | — | — | — | — |

The target is `codex` for an installed host and `codex-local` when building a package. The ChatGPT web bundle has no local CLI adapter.

## Read the results

- `list` runs only the selected host's `plugin list --json` command. Add `--available` to request marketplace offers. The host can consult remote services and maintain its own caches. Use a trusted profile and working directory. The command does not install, enable, adopt or remove plugins. Project injection still uses `pa inject`.
- `installed` contains registrations, including disabled entries and any built-ins the host reports. `available` contains separate offers, or `null` when omitted. An offer alone does not prove installation. An enabled registration does not prove that a signed-in chat invoked the plugin.
- `source` identifies the marketplace or native source label. Missing metadata appears as `null` in JSON and `unknown` in text. Codex and Antigravity can omit scope. Do not infer user scope from the current directory. No registration is owned by this discovery feature, so `managed` is false.
- Repeated full IDs are flagged as `duplicate` on every matching registration. Check each scope before acting. Claude Code can list another project's registration. Its `project_enabled` flag describes the current project when supplied. No precedence is chosen automatically.

A missing executable, failed command, unsupported query, invalid response, timeout (30 seconds) or oversized response (8 MiB) returns a nonzero exit status. With `--json`, read the error from stderr. Raw host stderr, installation paths, MCP configurations and credentials are excluded from the report.

## Preview a global installation

Use the Linux development build. In Cockpit, open **Plugins → Global preview**, choose the platform, enter the plugin ID and select a source. Click **Preview**. You can do this without registering a project. Switching platforms or editing an input clears the last result.

The CLI requires `--scope global`, `--dry-run` and exactly one source. For example, replace the marketplace names and paths below with your own.

```sh
pa install plugin-agent --target codex --scope global --dry-run --marketplace plugin-agent
pa install plugin-agent --target claude-code --scope global --dry-run --marketplace team
pa install plugin-agent --target antigravity --scope global --dry-run --package ./dist/plugins/antigravity/plugin-agent
```

Both clients use the same planner. The preview shows the affected user profile, source, package path, ID, version, content fingerprint, proposed command and potential access through scripts, hooks, skills and MCP servers. These notices describe detected components. Review the plugin and its publisher before granting access. The report includes local paths, so redact them before sharing it.

| Host | Profile | Source |
| --- | --- | --- |
| Codex | `CODEX_HOME` or `~/.codex` | Select a registered marketplace by name. |
| Claude Code | `CLAUDE_CONFIG_DIR` or `~/.claude` | Prefer a registered marketplace and an explicit user-scope install. |
| Antigravity | `~/.gemini/config` | Select an unpacked Antigravity plugin directory. |

### Claude Code without a marketplace

Choose **Local setup** or pass `--package ./dist/plugins/claude-code/plugin-agent` in place of `--marketplace team`. If the plugin is already offered, select the registered marketplace. Otherwise, review the proposed copy under the profile's `plugin-agent/marketplaces/pa-<id>` directory and the user-scope marketplace registration. That step requires separate approval. The proposed destination must be unused. After registration, refresh inventory and preview the install separately.

### Read the plan

Add `--json` to receive the structured plan. A `preview` is a snapshot. A `marketplace-approval-required` result proposes only marketplace setup. Neither status creates files, registers a marketplace or installs anything. A `blocked` result has no commands and exits with failure. Discovery failures also exit with failure. The native list commands can update host caches.

A matching registration, even a disabled or unmanaged one, stops the preview. Check `pa plugins list`, choose the intended scope, resolve conflicts in the host and preview again. No scope is automatically selected to replace another. Project injection and private overlays stay separate.

Only locally inspectable marketplace entries with relative package paths are supported. Missing or ambiguous sources, mismatched identities, symlinks and special files block the plan. Inspection is limited to 4,096 entries, 64 MiB of file contents and 1 MiB per manifest. The revision hashes relative filenames and file contents. It is independent of the release tag and does not establish publisher trust. Recheck inventory and package contents before any future installation.
