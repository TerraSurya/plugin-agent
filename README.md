# Plugin Agent

The Rust CLI `pa` and Cockpit manage plugins across Antigravity, Codex local, ChatGPT web, OpenCode, Claude Code and Cursor. This checkout contains the [authoring plugin](plugins/plugin-agent/) and [native workspaces](platforms/). The [application catalog](https://github.com/TerraSurya/plugin-agent-catalog) contains five ArtCraft plugins, Colab, GitHub and OpenPLC & Factory I/O.

See [migrating application plugins](docs/application-catalog.md) to register both sources, build the combined Codex marketplace or roll back an upgrade.

## Linux x86_64 installation

The Linux packaging workflow targets Ubuntu 24.04 x86_64 GNU/Linux with glibc. Use assets from a [verified release](https://github.com/TerraSurya/plugin-agent/releases) when available. For a checkout or an unsupported platform, follow the source instructions below.

Download `SHA256SUMS`, `COMMIT_SHA` and the CLI archive from the same release into an empty folder. Set `tag` to the actual published tag (including `v`) and `expected` to its full commit SHA. Run these commands in Bash.

```bash
set -euo pipefail
: "${tag:?Set tag to the release tag}" "${expected:?Set expected to the release commit}"
install_pa_tool() {
  local tool="$1" folder="$1-$tag-linux-x86_64"
  local archive="$folder.tar.gz"
  local link="$HOME/.local/bin/$tool" root="$HOME/.local/opt/plugin-agent"
  if [[ -e "$link" || -L "$link" ]]; then
    [[ -L "$link" && "$(readlink "$link")" == "$root/$tool-v"*"/$tool" ]] ||
      { echo "Back up or move $link before installing." >&2; return 1; }
  fi
  test -f "$archive"
  awk -v file="$archive" '$2 == file || $2 == "COMMIT_SHA"' SHA256SUMS > "$folder.check"
  test "$(wc -l < "$folder.check")" -eq 2
  sha256sum --check --strict "$folder.check"
  test "$(cat COMMIT_SHA)" = "$expected"
  mkdir -p "$root" "$HOME/.local/bin"
  tar -xzf "$archive" -C "$root"
  test "$("$root/$folder/$tool" --version)" = "$tool ${tag#v}"
  ln -sfn "$root/$folder/$tool" "$link"
}
export PATH="$HOME/.local/bin:$PATH"
install_pa_tool pa
```

The installer switches the symlink only after a successful version check and stops if an unmanaged executable occupies the destination. Add the PATH export to your shell profile and restart the host application. The CLI needs no display. To install the optional GUI, download `pa-cockpit-<tag>-linux-x86_64.tar.gz` alongside the CLI archive and run `install_pa_tool pa-cockpit` in the same shell. Launch `pa-cockpit` in a Wayland or X11 session with fonts, libxkbcommon and the corresponding display libraries. Both archives retain the project licenses and third-party notices. To roll back, relink the previous verified directory for each tool using the [release guide](docs/releases.md#rollback).

## Build from source

From the checkout root, install the CLI with `cargo install --locked --path crates/pa-cli`. Build the GUI with `cargo build --release --locked -p pa-cockpit`. Ensure that `pa` is on the host application’s PATH. For development, use the local build in [CONTRIBUTING.md](CONTRIBUTING.md#3-verification-before-opening-a-pr).

```bash
pa catalog
pa init example-plugin --app-name "Example App" --display-name "Example Plugin" --target antigravity --target codex-local --target cursor
pa add-target example-plugin --target opencode
pa validate-contract --all
pa check example-plugin --target antigravity
pa build plugin-agent --target codex-local
pa build-all --output-root dist/preview --replace
pa check plugin-agent --target codex-local --strict
pa catalog --verify
```

The JSON catalog reports capabilities, prerequisites, and installation steps for every source. `--verify` appends validator results. Live installation and authentication checks are performed in the target client.

On Linux, run `pa plugins capabilities` to check what each host supports.

- **OpenCode** — Run `pa plugins list --target opencode --json` in the directory you want to inspect. In Cockpit, choose **Plugins → Manage → Global Platform → OpenCode → List installed**. This [read-only inventory](docs/plugin-inventory.md#inspect-opencode-configuration) shows package declarations. Verify loading and make changes in OpenCode.
- **Codex, Claude Code and Antigravity** — Inspect registrations with `pa plugins list --target codex` (substitute your host). Review a [global installation preview](docs/plugin-inventory.md#preview-a-global-installation) in [Cockpit](docs/cockpit-guide.md#choose-a-plugin-scope) or [confirm a CLI plan](docs/plugin-inventory.md#apply-a-reviewed-plan). Check [supported actions and rollback](docs/plugin-inventory.md#manage-a-user-plugin) before making changes.

When creating a new plugin, set its display title to `PA - App Name - Plugin Name`. Pass `--app-name` for the app or product family and `--display-name` for the plugin label (for example, `PA - Example App - Example Plugin`). If omitted, the builder defaults to `Plugin Agent` and a title derived from the slug ID. Existing package IDs and MCP namespaces stay tied to `name`.

## One Source, Per-Target Overlays

In either repository, each source under `plugins/` stores metadata and target profiles in `plugin-source.json`. Put shared skills in `skills/<id>/SKILL.md` (along with shared `references/` or scripts) and shared bundle files in `files/`.

Builds compose the shared layer, an optional group variant, and the target variant under `variants/<name>/`. Inside a variant's `skills/<id>/`, `append.md` appends steps, `frontmatter.json` overrides metadata, and `SKILL.md` replaces the body when the workflow differs. Skill IDs remain stable across targets. Platform-specific files (rules, agents, launchers) go in `variants/<name>/files/`.

For a small, independent example, see the [Field Notes fixture](tests/fixtures/catalog/plugins/field-notes/). Its web variant extends one skill. Core packages exclude test fixtures.

For external skills, MCP servers, CLIs, or assets, follow the [upstream maintenance guide](docs/upstream-maintenance.md). For CI artifacts, GitHub Releases, SemVer policy, and rollbacks, follow the [release guide](docs/releases.md).

## Install Built Packages

Build applications from the catalog root and the authoring plugin from the core root. Generated packages are written to `dist/plugins/<target>/<plugin>/` (gitignored). Pass `--replace` to overwrite an existing generated package. Keep user data and credentials outside package directories so updates remain safe.

- **Antigravity** — run `python3 tools/install_antigravity.py colab --catalog ../plugin-agent-catalog` from the core root to build, validate, and install the generated package (add `--dry-run` to preview). Built directories can also be installed with `agy plugin install ./dist/plugins/antigravity/<plugin>`.
- **Codex local** — after building, run `codex plugin marketplace add ./dist/plugins/codex-local` and `codex plugin add <plugin>@plugin-agent`, then start a new session.
- **ChatGPT web** — for Colab, follow the README inside `dist/plugins/chatgpt-web/colab` to register the official MCP server and test `list_runtimes` with OAuth.
- **OpenCode** — open the generated directory as an OpenCode workspace bundle (skills live in `.opencode/skills/`, config and MCP servers in `opencode.json`).
- **Claude Code** — run `claude --plugin-dir ./dist/plugins/claude-code/<plugin>`.
- **Cursor** — install the generated directory as a Cursor plugin or copy `.cursor/` rules, skills, and `mcp.json`.

Keep `--catalog ../plugin-agent-catalog` for application installs and updates. For Antigravity profiles using a `pg-` ID prefix, pass `--plugin-id pg-colab` to `tools/install_antigravity.py`. Use `--action list` to inspect IDs and display names, `--action update` to refresh from the checkout, and `--action uninstall` to remove the selected ID.

The authoring package launches `pa mcp-author` directly. Its 16 native skills cover authoring, tracks, platforms and runtime management alongside 13 MCP tools. The optional gateway skips core skills. Follow the [Plugin DevKit](docs/plugin-devkit.md) for a standalone walkthrough. Standalone authoring requires no checkout, Python runtime or `PLUGIN_AGENT_WORKSPACE` setting. The server runs in the host working directory by default. Set `--workspace <directory>` to choose another root. Use absolute source paths when the host starts in the package directory.

```sh
pa init example --target cursor --output-dir ./standalone --lang rust --risk-tier 1 --license MIT
pa add-target ./standalone/example --target claude-code
pa validate-contract ./standalone/example
pa check ./standalone/example --target cursor --strict
pa build ./standalone/example --target cursor
```

Repeat `--upstream` with a JSON object for each named dependency, for example `--upstream '{"id":"formatter","provider":"npm","url":"prettier","runner":"npx","riskTier":2}'`. Use `--lang` to generate CLI, JSON hook and MCP starters, or select each independently with `--cli-lang`, `--hook-lang` and `--mcp-lang`. See [Language profiles and opt-in tracks](spec/languages/README.md) for toolchains, Go and Maven inspection, and the `pa track` review workflow.

The old canonical Meta Builder package was retired. Install `plugin-agent` in its place and disable the old registration to avoid duplicate servers. Run `pa catalog --verify` and `pa audit-builders --strict` from the repository root to check the catalog and platform builders.

## Compatibility & Platform Builders

Open the [native workspaces and migration guide](platforms/README.md) for Antigravity, Claude Code, Codex and OpenCode. Rebuild the CLI when upgrading a v0.5.0 checkout to use the new validator paths.

The [platform registry](spec/platforms/README.md) defines package and project layouts, capability levels, MCP conventions, and native validators. Cargo embeds the local adapters from these profiles. Use `pa spec list` and `pa spec validate [file]` to inspect them. The MCP server supports protocol 2025-03-26 over stdio.

`pa check` stages a local package and runs built-in checks. In a trusted checkout, use `pa check <id> --target <target> --native --timeout 60` to run the registered host validator. Native checks, scaffolding, and audits require the corresponding workspace and Python 3.11+. Enable these operations over MCP only with `pa mcp-author --workspace <trusted-checkout> --trusted-native`. The flag allows the server to execute checkout scripts. Keep it off for third-party projects.

`pa` provides `init` for canonical shared sources and `scaffold-native` for existing platform-native templates (discoverable via `list_platform_builders`):

```bash
pa scaffold-native example-sidecar --app-name "Example App" --display-name "Panel" --target antigravity --template ui-sidecar-plugin
```

Choose [where to create or import a plugin](docs/plugin-placement.md) before scaffolding. [Zotero Cite](https://github.com/TerraSurya/zotero-cite) and [Orchestra Platform](https://github.com/TerraSurya/orchestra-platform) own their Antigravity runtimes. See the [catalog index](https://github.com/TerraSurya/plugin-agent-catalog#native-projects) for tested revisions and optional discovery.

```bash
pa audit-builders --list --json
pa audit-builders --strict
python3 -m unittest discover -s tests -v
```

## Rust Workspace (`pa-core`, `pa-adapters`, `pa-cli`, `pa-cockpit`)

This repository also includes a **Rust (edition 2024)** engine and standalone **Iced `0.14.0`** desktop GUI (`tiny-skia`, `wayland`, `x11`, `smol`):

| Crate | Role |
| --- | --- |
| [`crates/pa-core`](crates/pa-core/) | Pure-Rust zero-UI core: manifest/lockfile/risk-tier models, `SKILL.md` parser, Progressive Disclosure token estimator, skill dependency graph, `SkillReducer`, router compiler, `fs_guard`, and conflict-aware SHA-256 sync planner. |
| [`crates/pa-adapters`](crates/pa-adapters/) | `PlatformAdapter` (`Antigravity`, `Claude Code`, `Codex`, `OpenCode`, `Cursor`), `SourceProvider` (`Local`, `Git`), plugin sniffer, upstream inspector, doctor, and read-only project scanner. |
| [`crates/pa-cli`](crates/pa-cli/) | Thin `pa` CLI for CI, inspection, token optimization, and the zero-file local MCP gateway (`pa mcp-gateway`). |
| [`crates/pa-cockpit`](crates/pa-cockpit/) | Standalone Cockpit desktop app (multi-source catalog, multi-folder injector, unified inventory, right-sidebar RU inspector, and Diff & Sync). |

```bash
cargo test --workspace --locked
cargo run -p pa-cli -- platforms
cargo run -p pa-cli -- scan plugins
cargo run -p pa-cli -- sniff plugins/plugin-agent --json
cargo run -p pa-cli -- inspect-upstream npm @modelcontextprotocol/server-filesystem --json
cargo run -p pa-cli -- doctor plugin-agent --json
cargo run -p pa-cli -- retrieve plugins "plugin" --budget 2000
cargo run -p pa-cli -- reduce path/to/SKILL.md
cargo run -p pa-cli -- compile-router path/to/skills --hub --out /tmp/router-hub
cargo run -p pa-cli -- mcp-gateway --root plugins
```

## Design System & GitHub Hub

- **Single-File Design System:** [docs/design/plugin-agent.figcraft](docs/design/plugin-agent.figcraft) (v3 Light and Dark tokens, icons, controls, responsive screens and dialogs).
- **Documentation Index:** [docs/README.md](docs/README.md) (active guides vs historical planning notes).
- **Roadmap & Architecture Decisions:**
  - [Architecture decision records](docs/decisions/README.md)
  - [Project #1 — Plugin Agent Development](https://github.com/users/TerraSurya/projects/1)
  - [Discussion #36 — Rust Cockpit, ECC Adapter, Multi-Folder Injector & Token Optimization](https://github.com/TerraSurya/plugin-agent/discussions/36)
  - [Discussion #37 — Third-Party Component Package Manager & Sync Engine](https://github.com/TerraSurya/plugin-agent/discussions/37)
  - [Discussion #47 — `pa-cockpit` v0.1.0 UI/UX Design & FigCraft Artifact](https://github.com/TerraSurya/plugin-agent/discussions/47)
  - [Discussion #58 — Remote workspace proposal and removal of the placeholder tab](https://github.com/TerraSurya/plugin-agent/discussions/58)
  - [Discussion #71 — Handling Pre-Existing Project Components Across Primary & Member Folders](https://github.com/TerraSurya/plugin-agent/discussions/71)
  - [Discussion #91 — Unified Agent Plugin Architecture](https://github.com/TerraSurya/plugin-agent/discussions/91)
  - [Discussion #103 — Monorepo Plugin Split & CI/CD Blueprint](https://github.com/TerraSurya/plugin-agent/discussions/103)
  - [Discussion #139 — Workflow & Release Gate Decisions](https://github.com/TerraSurya/plugin-agent/discussions/139)
  - [Discussion #187 — Global Plugin Management](https://github.com/TerraSurya/plugin-agent/discussions/187)

## License

Dual-licensed under **`MIT OR Apache-2.0`**:

- [MIT License](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

Third-party components or MCP servers without explicit redistribution permission are **not** vendored in this repository; follow each plugin README for upstream setup.
