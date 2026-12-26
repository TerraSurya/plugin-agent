# Where to create or import a plugin

Start with the requested outcome. If the user only wants to use an existing plugin, inspect its source, permissions and installation instructions. Use the supported installation path after approval. A local installation needs no new repository or catalog entry.

## Choose one owner

Search existing IDs, MCP keys and upstream URLs in the target project, [application catalog](https://github.com/TerraSurya/plugin-agent-catalog) and [native index](https://github.com/TerraSurya/plugin-agent-catalog#native-projects). Extend an existing source when the owner and product are unchanged. Multiple hosts can share one source through target variants.

| What will be maintained? | Canonical location | Example |
| --- | --- | --- |
| Shared engine, platform builder, authoring skill or test fixture | Plugin Agent core | `plugins/plugin-agent/` or `tests/fixtures/catalog/` |
| Reusable skills, manifests or a thin adapter around an independently installed CLI or MCP service | `plugin-agent-catalog/plugins/<id>/` | GitHub, ArtCraft or Colab |
| Project with its own runtime, persistent state, sidecar, independent releases or access policy | Dedicated repository with its own tests, setup, licenses and release owner | [Zotero Cite](https://github.com/TerraSurya/zotero-cite) or [Orchestra Platform](https://github.com/TerraSurya/orchestra-platform) |
| One team's integration, private source or experiment | Existing project or local standalone directory | A private repository skill |

A single host can use a shared wrapper. A dependency installed from a package does not by itself require a new repository. Split out a wrapper when the team starts maintaining the runtime or needs independent releases. Preserve the ID, MCP keys, user settings and data locations.

## Before writing files

Record the following in the issue or local plan. Reuse answers the user already supplied.

- **Destination** — Install only, extend, wrap or create. Record the proposed owner, repository or local directory, visibility and reason.
- **Identity** — Stable ID, display title, MCP keys, supported hosts and variants.
- **Origin** — Source URL or trusted local path, pinned version or commit, license, required notices, permissions and data boundary. Keep private details out of public issues.
- **Acceptance** — An observable check for each host, runtime prerequisites, and rollback steps for a migration.

Ask the owner when publication, repository creation, visibility, history transfer or a conflicting ID is unresolved. Keep uncertain work local. Never create a public copy by default.

## Create or adapt

1. For an existing directory, inspect it with `pa sniff <path>`. For a public dependency use `pa inspect --provider <provider> <target>`. Read manifests, hooks and launchers before executing any upstream code. Do not submit private identifiers to public registries.
2. Prefer a pinned package, remote MCP or documented local fetch. Only copy third-party files when redistribution is permitted and approved. Preserve license notices and record how to update the pin. When rights are unclear, keep the dependency external. See [upstream maintenance](upstream-maintenance.md).
3. Run `pa init` from the chosen catalog root for a shared wrapper. Use `--standalone` in a private working directory for an independent source. Keep platform scaffold output as staging until it has an owner. Keep credentials, runtimes, data and generated packages outside version control.
4. Check shared sources with `pa validate-contract --all`, [trusted validators](plugin-devkit.md#verify-a-separate-catalog) and `pa build-all` in a fresh output directory. For a native project, run its own tests, validate the installable directory and launch it from outside the checkout with an isolated profile. Verify IDs, MCP discovery and data paths.
5. For public native discovery, pin the verified revision in the catalog and document the optional checkout layout. A new native ID also needs a [platform registration](../spec/platforms/README.md#native-workspaces) and a rebuilt CLI. Compare the combined inventory and generated profiles. Keep one copy of the code.

For a migration, link the original history and related PRs. Verify the destination first, then the index, then retire old paths. Merge in that order after owner approval. Verify each default branch and keep rollback instructions until the migration is complete.
