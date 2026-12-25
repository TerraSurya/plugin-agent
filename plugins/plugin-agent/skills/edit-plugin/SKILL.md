---
name: edit-plugin
description: Update an existing plugin's components, metadata, display label, or upstream pins and re-validate its plugin-source.json contract.
---

# Edit a Plugin

Use this skill to evolve an existing plugin (monorepo or standalone) without breaking its package ID, MCP server keys, or `pa-cockpit` handoff contract.

## Workflow

1. **Inspect current state:** Read `plugin-source.json` and run `validate-contract` (via MCP or CLI) to verify the baseline.
2. **Preserve stable identifiers:** When renaming a visible label (`displayName`), keep `name` (plugin ID) and existing MCP server keys unchanged.
3. **Update components:**
   - Add, update, or remove files under `skills/`, `rules/`, `agents/`, `commands/`, `hooks/`, or `variants/<target>/`.
   - Keep `components[]` in `plugin-source.json` synchronized with actual relative POSIX paths and supported `platforms`.
4. **Bump or verify upstream pins:**
   - Review changelogs and security advisories before changing versions or commit SHAs.
   - Run `doctor` (MCP) or `pa doctor <path> --check-updates` (CLI) to check outdated pinned refs and verify required local runners/env vars without modifying files or printing secret values.
   - Update `upstream` (or the relevant entry in `upstreams[]` / `components[].upstream`), including `ref`, `runner`, `riskTier`, and `license` if upstream terms changed.
   - When adding a new external tool to an existing plugin (**Augment & Wrap**), append it to `upstreams[]` with a unique `id` and link the new component via `components[].upstream` without breaking existing component IDs or MCP server keys.
   - Keep local patches clearly separated from upstream snapshots per `docs/upstream-maintenance.md`.
5. **Re-validate & rebuild affected targets:**

```sh
python3 tools/plugin_builder.py validate-contract <plugin-id-or-standalone-path>
python3 tools/plugin_builder.py check <plugin-id> --target <target>
python3 tools/plugin_builder.py build <plugin-id> --target <target> --replace
```

In a monorepo checkout, also run `python3 -m unittest discover -s tests -v` when changing shared builder behavior.
