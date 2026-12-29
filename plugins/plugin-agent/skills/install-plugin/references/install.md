# Install a package or a skill

1. Check `pa spec list` for the package ID, runtime target and expected layout. Confirm the package source, license, runtime commands and permissions.
2. Run `pa check <source> --target <id> --strict` and build into a fresh output root. Select the package folder for the host, preserving hidden manifests. Codex uses the `codex-local` profile and its generated marketplace. Use `codex` for project injection.
3. For a single project skill, run the following from the parent of the source and project directories.

```sh
pa inject --source ./hello --source-id hello --project ./project --target cursor --skill hello --dry-run
```

Inspect every output and conflict. Apply the same selection without `--dry-run` only when requested. Executable scripts require separate review and `--include-scripts`. This path installs skills, not a complete MCP configuration.

4. For Linux global inventory, run `pa plugins capabilities` first. A dash means unsupported. Use the host itself for operations marked `native`.

**OpenCode global inventory is read-only.** From the directory to inspect, run `pa plugins list --target opencode --json` or launch Cockpit there and choose **Plugins → Manage → Global Platform → OpenCode → List installed**. The list shows package declarations. Verify loading and make changes in OpenCode. Skip `--available`, adoption and managed changes. Building an OpenCode workspace bundle is a separate project operation.

For Codex, Claude Code and Antigravity, inspect registrations and preview the intended change. Set `plugin_id` to the exact registered plugin ID for the selected host. These examples are independent.

```sh
pa plugins list --target codex --available
pa plugins remove "$plugin_id" --target codex --scope global --dry-run
pa plugins rollback "$plugin_id" --target codex --scope global --dry-run
pa plugins list --target antigravity
pa plugins enable "$plugin_id" --target antigravity --scope global --dry-run
pa plugins disable "$plugin_id" --target antigravity --scope global --dry-run
pa plugins list --target claude-code
pa plugins update "$plugin_id" --target claude-code --scope global --dry-run
```

If an interrupted or drifted receipt blocks subsequent operations, run `pa plugins reconcile <id> --target <host> --scope global --dry-run` (then `--apply <PLAN_ID>`). After removing a Claude Code plugin installed via a managed local marketplace (`pa-<id>`), clean it up with `pa plugins unregister-marketplace "$plugin_id" --target claude-code --scope global --dry-run`.

5. Reopen the host in a clean profile. Verify discovery, invoke a harmless action and check the repeat preview. Capture sanitized evidence. Keep package checks, host activation and live service authentication separate.
