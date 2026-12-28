# Global plugin verification on Linux

Use this check when changing host versions, switching profiles or testing a new build. The [capability matrix](plugin-inventory.md) lists the operations available through `pa`. See [scope and migration](plugin-inventory.md#choose-a-scope-or-migrate-an-existing-setup) before changing a shared project.

## Verify a global installation

Use a disposable user profile with no real credentials, two unrelated Git projects and a second clean profile. Set `HOME`, the XDG directories, `CODEX_HOME` and `CLAUDE_CONFIG_DIR` consistently for each profile. Keep the package and marketplace outside the projects. Put the trusted host executables and `pa` on PATH.

1. Save a file inventory and hashes for both projects, including hidden files. Record unrelated settings, test credential hashes and existing marketplaces. Run `pa plugins list --target HOST --json` in both projects. Replace `HOST` with `codex`, `antigravity` or `claude-code`.
2. From the first project, [preview and apply](plugin-inventory.md#preview-a-global-installation) a clean install. If Claude Code needs a local marketplace, check that registration alone leaves the plugin absent. Preview and confirm the install separately.
3. In a new process in the second project, expect one enabled, managed registration at the reviewed version. Repeat the same install preview. Expect `already-managed` and an empty command list. In the clean profile, expect the plugin to be absent.
4. Check invocation independently. For the authoring plugin, call the read-only `list_platform_builders` tool from a client that supports it. Record which client made the call. A direct MCP test checks the command in the installed manifest. Automatic selection by a signed-in chat requires separate evidence.
5. Exercise only the [supported lifecycle operations](plugin-inventory.md#manage-a-user-plugin). Check the state from the other project after each change. Roll back each change before testing the next one if you need the undo point. After removal, confirm the registration is absent and shared marketplaces remain.
6. Compare both project inventories and hashes, unrelated settings and dummy credentials with the baseline. Keep host output, local paths and credentials out of public reports.

## Results for the authoring plugin

Tested the Linux x86_64 build at [8ff1c95](https://github.com/TerraSurya/plugin-agent/commit/8ff1c958eec6bbd986f95d2e4f31c7df91ce5794) with `plugin-agent` 0.3.0. Each host passed clean installation, repeat planning, removal, restoration of an enabled plugin and rollback of a fresh installation. Neither project changed. The checks preserved unrelated settings, dummy credential hashes and existing marketplaces.

| Host | Additional lifecycle checks | Invocation evidence |
| --- | --- | --- |
| Codex 0.174.0 | Update preview refused as unsupported. | The local app-server exposed 13 tools on `mcp`. An explicit `mcpServer/tool/call` returned the builder list from both projects. The tool disappeared after removal. |
| Antigravity 1.6.4 | Disable, enable and toggle rollback passed. Update preview refused as unsupported. | The installed manifest's stdio command returned the builder list. `agy mcp list` showed no configured servers in the test profile. Native routing remains unverified. |
| Claude Code 2.1.358 | Disable, enable and toggle rollback passed. A temporary marketplace offered 0.3.1, then restored the exact 0.3.0 payload for rollback. | The installed manifest's stdio command returned the builder list. Claude Code listed the plugin server but withheld its health check in the untrusted test folder. |

The version change used a local test fixture. No release was published. These checks used no signed-in chat sessions.

### Failure and recovery checks

| Test | Observed result | Safe next step |
| --- | --- | --- |
| Add a Claude Code project registration after reviewing a user removal | Apply refused the duplicate. Both registrations and the ownership record remained intact. | Resolve the scope conflict in the host and request a new preview. |
| Move an Antigravity source or remove read access after preview | Enable failed and the plugin stayed disabled. | Restore access to the reviewed source and preview again. |
| Return a failure after a successful native Antigravity install | The next preview offered recovery with no command. Confirmation established ownership with one native install in total. | Inspect the host and [finish the pending operation](plugin-inventory.md#rollback-and-interruptions). |
| Request Claude Code version rollback while the source still offers the newer payload | Rollback stopped until the recorded original was available. | Restore the exact payload through the source owner. Avoid changing a shared marketplace for a private rollback. |

## OpenCode workspace or SDK package

To verify [OpenCode inventory](plugin-inventory.md#inspect-opencode-configuration) on Linux, use a disposable profile and two unrelated projects. Declare the same trusted package ID and version in the user configuration and the first project's `opencode.json`. Leave the second project empty.

1. Run `pa plugins list --target opencode --json` in the first project. Expect two entries for that ID with scopes `user` and `project`, both marked `duplicate: true`.
2. Repeat in the second project. Expect only the `user` entry for that ID with `duplicate: false`. Repeat there with a clean profile and confirm the ID is absent.
3. Check loading separately according to the package format.

- For project skills and MCP, use the generated [OpenCode workspace](../platforms/opencode/README.md). Check `opencode debug config` and `opencode mcp list` from the project.
- For native server hooks, build a separate [SDK package](https://opencode.ai/docs/build/plugins/) with a server entry point. Follow [OpenCode's registration guide](https://opencode.ai/docs/plugins/) and check `opencode plugin list` after the server finishes loading.

On OpenCode 2.6.7, a local package using `@opencode/plugin` 2.6.7 exported `Plugin.define` from its root entry point. Its setup hook recorded a test marker in both projects. The first list could be empty during startup. Querying the same running server again showed the local SDK plugin.

The generated workspace connected `mcp` when opened as a project. In a separate test, `debug config` showed both the SDK and workspace directories in the user profile's `plugins` array. Only the SDK plugin appeared in the loaded list, and the workspace MCP server was absent. Registering the bundle directory as an SDK plugin does not install its project components.
