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
