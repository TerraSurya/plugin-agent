# Inspect native plugin registrations

Use `pa` v0.7.0 or later on Linux for Codex, Antigravity and Claude Code. OpenCode inventory requires [v0.8.0](releases/v0.8.0.md) or later. Put the trusted host CLI on PATH and run the query from the directory whose context you want to inspect. Use `pa catalog` for packages in a source checkout.

```sh
pa plugins capabilities
pa plugins list --target codex
pa plugins list --target antigravity --json
pa plugins list --target claude-code --available --json
pa plugins list --target opencode --json
```

`capabilities` runs without a host installation. It reports adapter support. Use the host CLI for operations marked `native`. A dash means unsupported.

| Host CLI tested | Inventory | Available offers | Install | Enable / disable | Update | Remove | Rollback |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Codex 0.174.0 (`codex`) | Yes | Yes | Yes | — | — | Yes | Install / removal |
| Antigravity 1.6.4 (`agy`) | Yes | — | Yes | Yes | — | Yes | Install / removal / toggle |
| Claude Code 2.1.358 (`claude`) | Yes | Yes | Yes | Yes | Yes | Yes | Install / removal / toggle / version |
| OpenCode 2.6.7 (`opencode`) | Yes | — | native | — | native | native | — |
| Cursor | — | — | — | — | — | — | — |

The target is `codex` for an installed host and `codex-local` when building a package. The ChatGPT web bundle has no local CLI adapter.

## Inspect OpenCode configuration

On Linux, `pa plugins list --target opencode --json` reads `opencode debug config --standalone`. It reports package declarations from `plugins` or the legacy `plugin` key. A declaration in the user's OpenCode config directory (`$XDG_CONFIG_HOME/opencode`, normally `~/.config/opencode`) has scope `user`. Other document paths are classified as `project`. A missing path yields `unknown`.

Read `installed` as configured entries. The adapter reports `enabled: null` and `managed: false`. Check [what OpenCode actually loads](global-plugin-verification.md#opencode-workspace-or-sdk-package) separately. Omit `--available`. OpenCode has no marketplace listing in `pa`, so that flag returns an error even for a valid configuration. Use OpenCode itself for changes. Cockpit and `pa` cannot adopt or modify these registrations.

Starting with [v0.8.1](releases/v0.8.1.md), **Plugins → Manage → Global Platform → OpenCode → List installed** shows the same read-only inventory as the CLI. Launch Cockpit from the directory you want to inspect. Selecting a project in the sidebar does not change that directory. Both interfaces preserve package version ranges such as `@team/tool@^1.2.3`, omit local paths, URLs and plugin options, and report malformed plugin lists as errors.

## Choose a scope or migrate an existing setup

| Goal | Destination in [Cockpit](cockpit-guide.md#choose-a-plugin-scope) | Where changes go |
| --- | --- | --- |
| Inspect OpenCode declarations | Global Platform → OpenCode → List installed | Read-only. Use OpenCode for changes. |
| Use the plugin across projects in one host profile | Global Platform | The selected user's native registration and Plugin Agent records |
| Share staged components through version control | Project | Project files reviewed in Sync & Diff |
| Keep staged components local to one checkout | Local Overlay | Project files with local Git exclusions |

Global registration changes and the migration steps below apply to one Codex, Antigravity or Claude Code profile. Start the CLI, Cockpit and the host with the same profile settings. Check the profile path in the preview, especially if you launch Cockpit from a desktop menu. A different OS user or a second configuration directory has independent registrations and ownership records. Follow the [two-project check](global-plugin-verification.md#verify-a-global-installation) before relying on a registration across projects.

1. Inspect the native inventory from each affected project. Check the ID, source, scope and enabled state. For a single existing user install, [adopt it](#existing-installations-and-recovery) from the matching source if you want Plugin Agent to manage it. Leave unrelated plugins and shared marketplaces in place.
2. If the host reports conflicting registrations, choose the scope to keep. Resolve the other registration in the host, then refresh inventory. A project registration cannot be adopted as a user install.
3. Review staged components separately. Global installation leaves injected files and project locks in place. Before retiring an overlapping project component, check for team dependencies, back up local edits and verify the global plugin from a second project. Unstage only the intended component and inspect Sync & Diff before applying. If a source is missing, restore it or review a replacement first.
4. If you need to revert, review [rollback](#rollback-and-interruptions) for the last managed change. Restore project selections through project sync. A global rollback cannot restore project files or undo a manual host change.

## Read the results

- For Codex, Antigravity and Claude Code, `list` runs the selected host's `plugin list --json` command. Add `--available` on Codex or Claude Code to request marketplace offers. The host can consult remote services and maintain its own caches. Use a trusted profile and working directory. The command does not install, enable, adopt or remove plugins. Project injection still uses `pa inject`.
- `installed` contains registrations, including disabled entries and any built-ins the host reports. `available` contains separate offers, or `null` when omitted. An offer alone does not prove installation. An enabled registration does not prove that a signed-in chat invoked the plugin.
- `source` identifies the marketplace or native source label. Missing metadata appears as `null` in JSON and `unknown` in text. Codex and Antigravity can omit scope. Do not infer user scope from the current directory. A `managed` entry has a verified record in this profile and a matching native registration and cached payload. Disabled plugins can still be managed.
- Repeated full IDs are flagged as `duplicate` on every matching registration. Check each scope before acting. Claude Code can list another project's registration. Its `project_enabled` flag describes the current project when supplied. No precedence is chosen automatically.

A missing executable, failed command, unsupported query, invalid response, timeout (30 seconds) or oversized response (8 MiB) returns a nonzero exit status. With `--json`, read the error from stderr. Raw host stderr, installation paths, MCP configurations and credentials are excluded from the report.

## Preview a global installation

For [OpenCode](#inspect-opencode-configuration), only **List installed** is available. To preview an installation on Linux, open Cockpit and select **Plugins → Manage → Global Platform**. Choose Codex, Antigravity or Claude Code, enter the plugin ID and select a source. Click **Preview**. You can do this without registering a project. Switching platforms or editing an input clears the last result.

Start with `--scope global`, `--dry-run` and exactly one source. For example, replace the marketplace names and paths below with your own.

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

An unmanaged registration, even a disabled one, blocks a new installation. Check `pa plugins list`, choose the intended scope, resolve conflicts in the host and preview again. No scope is automatically selected to replace another. Project injection and private overlays stay separate.

Only locally inspectable marketplace entries with relative package paths are supported. Missing or ambiguous sources, mismatched identities, symlinks and special files block the plan. Inspection is limited to 4,096 entries, 64 MiB of file contents and 1 MiB per manifest. The revision hashes relative filenames, file contents and executable flags. It is independent of the release tag and does not establish publisher trust.

## Apply a reviewed plan

Use a trusted working directory, profile and host executable on an absolute PATH. Keep the package and marketplace stable while applying. Review the proposed access, source, user profile and action. To approve that single action, repeat the command with `--apply` and the displayed plan ID in place of `--dry-run`. This example assumes that the `plugin-agent` marketplace is already registered.

```sh
pa install plugin-agent --target codex --scope global --marketplace plugin-agent --dry-run
# Replace PLAN_ID with the value you reviewed.
pa install plugin-agent --target codex --scope global --marketplace plugin-agent --apply PLAN_ID
pa plugins list --target codex
```

Both clients regenerate the plan under a profile lock. A changed plan requires another review. It passes native arguments directly to the selected host, then checks the registration in another process and compares the installed cache with the reviewed revision. A successful command alone is insufficient. Confirm from another directory with `pa plugins list`. This verifies registration only. Signed-in invocation is a separate check. In [Cockpit](cockpit-guide.md#choose-a-plugin-scope), review the same plan and use the confirmation button beneath it.

For Claude Code local setup, the first approval copies the package into the user profile and registers `pa-<id>`. Review the installation with `--marketplace pa-<id> --dry-run` and approve its own ID. Both native commands use `--scope user`. For Antigravity, keep the same unpacked package path when applying. None of these operations requires a project or changes `pa inject`.

### Existing installations and recovery

- **Repeat** the preview with the same source. An exact managed match reports `already-managed` with no native change. A changed version or payload needs separate resolution.
- **Adopt** a single unmanaged user registration by adding `--adopt` to both preview and confirmation. Verify the ID, version, source, installed payload and enabled state. Adoption only records ownership. Resolve duplicates or project registrations in the native host first.
- **Recover** by inspecting the native list and repeating the original preview after an interruption. If the change landed, confirm the recovery plan to finish recording it without another install. If the host shows no change and the destination is clear, review the retry. For interrupted marketplace setup, repeat the package preview before installing. A conflicting cache, modified copy, missing source or uncertain state blocks the operation. Inspect the host and restore the reviewed source or resolve the conflict before retrying. There is no automatic removal or rollback.

Keep `<profile>/plugin-agent/records/<host>/` private. The CLI writes the intended operation, source path, version, fingerprint and prior enabled state atomically before native changes. A null prior state means no previous registration. Only a verified result establishes ownership. Records omit host output, credentials and settings. Native CLIs manage their own configuration and caches. Use the host's trusted profile and preserve the records for future maintenance.

## Manage a user plugin

Use `pa plugins list --target HOST` first. Lifecycle commands require one verified, managed registration in the selected user profile. If it is unmanaged, review [adoption](#existing-installations-and-recovery) first. Resolve duplicate registrations in the host. Project injection and local overlays have separate controls.

```sh
pa plugins disable plugin-agent --target claude-code --scope global --dry-run
# Review the profile, source, before and after states, permissions and command.
pa plugins disable plugin-agent --target claude-code --scope global --apply PLAN_ID
pa plugins list --target claude-code
```

Replace `disable` with the desired operation. Each change needs its own preview and confirmation. Add `--json` for `plan_id`, `change.before`, `change.after` and native arguments. An absent registration has `enabled: null`. The version and fingerprint identify the payload involved in that change.

| Operation | Effect and limits |
| --- | --- |
| `enable` / `disable` | Change the user registration in Antigravity or Claude Code. Enabling requires the recorded source and payload. |
| `update` | Ask Claude Code to install the different version currently offered at the recorded local marketplace path. Check the direction of the version change. Same-version replacements are blocked. Restart Claude Code to load the change. |
| `remove` | Uninstall one managed user registration. Keep shared marketplaces, source packages and the local record. Claude Code uses `--keep-data` without dependency pruning. Hosts may retain inactive cache entries. |
| `rollback` | Reverse the last supported change. Review the proposed native action and the conditions below. |

### Rollback and interruptions

The profile record holds one undo point. Rolling back a new installation removes it. Adoption alone never authorizes an uninstall through rollback. A toggle can be reversed. An enabled registration removed through `pa` can be reinstalled when the original package and registration policy still match. Restoring a removed disabled plugin would activate it, so that operation is blocked. A completed rollback cannot itself be rolled back.

For a Claude Code version rollback, the recorded marketplace must offer the previous version with the exact prior fingerprint. If it does not, the preview stops. Plugin Agent never edits a shared marketplace to select an older version. The cache check recognizes Claude Code's non-executable `.orphaned_at` timestamp at the cache root. Source packages are always fingerprinted in full.

If a command fails or access changes, inspect the native registration and repeat the **same** operation with `--dry-run`. When the host already reported the intended result, a recovery preview has no native commands. Confirm it to verify and finish the record. If the prior state remains intact, review a retry with a new plan ID. Other operations stay blocked while a change is pending. Restore missing access or resolve conflicting state in the host before retrying. A successful CLI exit alone never establishes the new state.

### Unregister a local Claude Code marketplace

Removing a plugin leaves its marketplace registered. To retire a marketplace created by [local setup](#claude-code-without-a-marketplace), first check that no installed plugin uses it. Use the plugin ID (`demo` for `pa-demo`) in the CLI.

```sh
pa plugins list --target claude-code
claude plugin marketplace list --json
pa plugins unregister-marketplace demo --target claude-code --scope global --dry-run
```

Check the profile, staged directory, version and fingerprint. The CLI requires a verified setup receipt for this profile and plugin, the original generated marketplace index and an intact staged package. A live registration must uniquely point to `<profile>/plugin-agent/marketplaces/pa-demo`. A matching name alone grants no permission to remove it.

Replace `--dry-run` with `--apply PLAN_ID` to approve the reviewed plan. The CLI checks ownership again under the profile lock and confirms that the native registration is gone before deleting the staged copy and setup receipt. It keeps the original package. If the registration is already gone, review a fresh cleanup plan with no native command.

- **Interrupted setup** — Repeat the original `pa install demo --target claude-code --scope global --package PATH --dry-run` with the unchanged package. Review and approve the recovery plan, then preview unregistration again.
- **Abandon an unfinished setup** — Inspect `pa plugins reconcile demo --target claude-code --scope global --dry-run --json`. Check for `setup: true` and `resolution: "clear-unverified"` before approving. This clears only the unverified setup receipt. Any remaining registration and files are unmanaged.
- **Missing receipt or changed files or paths** — Inspect the registration in Claude Code. Restore a known-good setup from backup or resolve the discrepancy manually. Do not create a receipt or move an unrelated marketplace into the staging directory.
