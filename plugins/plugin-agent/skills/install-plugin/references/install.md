# Install a package or a skill

1. Check `pa spec list` for the package ID, runtime target and expected layout. Confirm the package source, license, runtime commands and permissions.
2. Run `pa check <source> --target <id> --strict` and build into a fresh output root. Select the package folder for the host, preserving hidden manifests. Codex uses the `codex-local` profile and its generated marketplace. Use `codex` for project injection.
3. For a single project skill, run the following from the parent of the source and project directories.

```sh
pa inject --source ./hello --source-id hello --project ./project --target cursor --skill hello --dry-run
```

Inspect every output and conflict. Apply the same selection without `--dry-run` only when requested. Executable scripts require separate review and `--include-scripts`. This path installs skills, not a complete MCP configuration.

4. For global user-profile management on Linux (`codex`, `claude-code`, `antigravity`), inspect registrations and preview reviewed changes before applying:

```sh
pa plugins list --target codex --available
pa plugins enable <id> --target codex --scope global --dry-run
pa plugins disable <id> --target codex --scope global --dry-run
pa plugins update <id> --target codex --scope global --dry-run
pa plugins remove <id> --target codex --scope global --dry-run
pa plugins rollback <id> --target codex --scope global --dry-run
```

If an interrupted or drifted receipt blocks subsequent operations, run `pa plugins reconcile <id> --target <host> --scope global --dry-run` (then `--apply <PLAN_ID>`). After removing a Claude Code plugin installed via a managed local marketplace (`pa-<id>`), clean it up with `pa plugins unregister-marketplace <id> --target claude-code --scope global --dry-run`.

5. Reopen the host in a clean profile. Verify discovery, invoke a harmless action and check the repeat preview. Capture sanitized evidence. Keep package checks, host activation and live service authentication separate.
