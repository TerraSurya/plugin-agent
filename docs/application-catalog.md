# Migrate to the application catalog

The [application catalog](https://github.com/TerraSurya/plugin-agent-catalog) owns the five ArtCraft plugins, Colab, GitHub and OpenPLC & Factory I/O. The core keeps `plugins/plugin-agent/` and the native builders. [Zotero Cite](https://github.com/TerraSurya/zotero-cite) and [Orchestra Platform](https://github.com/TerraSurya/orchestra-platform) have separate repositories. The eight application IDs, MCP keys, variants and relative package paths are unchanged. No application credentials or runtime data need to move.

## Native installations

Use the [catalog index](https://github.com/TerraSurya/plugin-agent-catalog#native-projects) for tested commits and optional native checkouts. The core registry only loads builders. Keep a backup of your existing native installations, IDs, data paths and configuration. From permanent application checkouts, [export Zotero Cite](https://github.com/TerraSurya/zotero-cite#check-and-install) and [render Orchestra](https://github.com/TerraSurya/orchestra-platform#quick-start) before installation. Recreate the Orchestra environment and update any service working directory, launcher or skill links pointing at a previous checkout. Retain your existing plugin ID and MCP keys. Confirm both entries with `agy plugin list --json` and check tool discovery before retiring old files.

To roll back, restore the previous installations and service paths with the matching checkout and environment. Keep user data outside all source trees. Avoid activating two copies under the same ID.

## Upgrade

1. Save local edits, source registrations, selected components, host settings and the previous generated output. Record both Git revisions when updating an existing split installation. Use a fresh directory for each build.
2. Use sibling checkouts. From the core root, run the commands below. Skip the clone if the catalog is already checked out. Review its revision before running any application code. Use a CLI built from the same core revision as its validators. The v0.5.0 binary predates `--builders-root`.
3. In Cockpit, open **Settings → Git & Cache**. Keep the existing core `plugins/` source and add the catalog's `plugins/` directory as a second local source. Refresh both. Check that application entries belong to the catalog and authoring skills belong to core. Selections can include the source ID. Review and reselect moved components before applying a sync. Avoid registering the old combined tree alongside the new one.

```sh
git clone https://github.com/TerraSurya/plugin-agent-catalog.git ../plugin-agent-catalog
cargo build --locked -p pa-cli
core="$(pwd -P)"
export PATH="$core/target/debug:$PATH"
(
  cd ../plugin-agent-catalog
  pa validate-contract --all
  pa catalog --verify --builders-root "$core"
  pa check colab --target chatgpt-web --strict
  pa build-all --output-root dist/plugins
)
```

Expect 19 application profiles and five separately generated core profiles. Native apps have their own install instructions. For the [OpenPLC wrapper](https://github.com/TerraSurya/plugin-agent-catalog/blob/main/plugins/openplc-factoryio/files/README.md), keep the third-party server outside both checkouts and point `OPENPLC_FACTORYIO_SOURCE` at the trusted local build.

## Keep existing registrations

For Codex, both checkouts generate a marketplace named `plugin-agent`. To use both sets of packages, build the applications as above, then add the authoring package to that output from the core root.

```sh
output="$(cd ../plugin-agent-catalog && pwd -P)/dist/plugins"
pa build plugin-agent --target codex-local --output-root "$output"
```

Check `codex-local/.agents/plugins/marketplace.json` under the output directory. Expect five entries for FigCraft, Colab, GitHub, OpenPLC and the authoring plugin. Register this single combined directory with `codex plugin marketplace add "$output/codex-local"` for a new installation. For an existing marketplace, update its location or build into a fresh copy of your registered directory before switching over. Avoid replacing this directory with a core-only build.

The Antigravity installer accepts a catalog root for application installs and updates. For example, preview an existing `pg-colab` registration from the core root with the following command.

```sh
python3 tools/install_antigravity.py colab --catalog ../plugin-agent-catalog --plugin-id pg-colab --action update --dry-run
```

For a new installation omit `--action update`. Use the ID already registered in the host. Review the preview before omitting `--dry-run`. For other clients, use the generated package from the owning checkout and retain the existing server settings.

## Rollback

Restore the previous CLI, checkout and generated output together. For the original combined layout, use the saved pre-split checkout or [3f490e1](https://github.com/TerraSurya/plugin-agent/tree/3f490e129fa2815e779c33e47e53b7466f3faeb6). Disable the extra catalog registration, restore the previous source paths and selections, then review a Cockpit dry run before syncing. Check MCP keys and marketplace entries for duplicates. Keep external runtime data and local edits until the restored installation passes verification.

The [v0.5.0 release](https://github.com/TerraSurya/plugin-agent/releases/tag/v0.5.0) also predates the [platform workspace move](../platforms/README.md#migrate-a-checkout-from-v050). Use its matching binaries and original paths when rolling back to that tag.
