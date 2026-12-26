# Plugin Agent

One canonical source for every plugin. The Rust CLI `pa` generates Antigravity, Codex local, ChatGPT web, OpenCode, Claude Code, and Cursor packages from sources under [plugins/](plugins/).

| Plugin | Antigravity | Codex local | ChatGPT web | OpenCode | Claude Code | Cursor |
| --- | --- | --- | --- | --- | --- | --- |
| [Plugin Agent Authoring](plugins/plugin-agent/) | Authoring + MCP | Authoring + MCP | — | Authoring + MCP | Authoring + MCP | Authoring + MCP |
| [Colab](plugins/colab/) | CLI | CLI | Google MCP + OAuth | CLI | CLI | — |
| [OpenPLC & Factory I/O](plugins/openplc-factoryio/) | Native integration | Simulator inspection | — | Simulator inspection | Simulator inspection | — |
| [GitHub](plugins/github/) | Remote MCP + `gh` CLI | Remote MCP + `gh` CLI | — | Remote MCP + `gh` CLI | — | — |
| [ArtCraft](#artcraft-in-antigravity) | WordCraft, DeckCraft, PDFCraft, GridCraft, FigCraft | FigCraft | FigCraft (portable skill) | — | — | — |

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
pa check colab --target chatgpt-web
pa catalog --verify
```

The JSON catalog reports capabilities, prerequisites, and installation steps for every source. `--verify` appends validator results. Live installation and authentication checks are performed in the target client.

When creating a new plugin, set its display title to `PA - App Name - Plugin Name`. Pass `--app-name` for the app or product family and `--display-name` for the plugin label (for example, `PA - Example App - Example Plugin`). If omitted, the builder defaults to `Plugin Agent` and a title derived from the slug ID. Existing package IDs and MCP namespaces stay tied to `name`.

## One Source, Per-Target Overlays

Each directory under `plugins/` stores metadata and target profiles in `plugin-source.json`. Put shared skills in `skills/<id>/SKILL.md` (along with shared `references/` or scripts) and shared bundle files in `files/`.

Builds compose the shared layer, an optional group variant, and the target variant under `variants/<name>/`. Inside a variant's `skills/<id>/`, `append.md` appends steps, `frontmatter.json` overrides metadata, and `SKILL.md` replaces the body when the workflow differs. Skill IDs remain stable across targets. Platform-specific files (rules, agents, launchers) go in `variants/<name>/files/`.

Colab shares a single CLI variant across local clients and a separate web variant. Factory I/O follows a *local-fetch-only* model without vendoring third-party MCP server source code (see the [Factory I/O guide](plugins/openplc-factoryio/files/README.md)).

For external skills, MCP servers, CLIs, or assets, follow the [upstream maintenance guide](docs/upstream-maintenance.md). For CI artifacts, GitHub Releases, SemVer policy, and rollbacks, follow the [release guide](docs/releases.md).

## Install Built Packages

Generated packages are written to `dist/plugins/<target>/<plugin>/` (gitignored). Pass `--replace` to overwrite an existing generated package. Keep user data and credentials outside package directories so updates remain safe.

- **Antigravity** — run `python3 tools/install_antigravity.py colab` to build, validate, and install the generated package (add `--dry-run` to preview). Built directories can also be installed with `agy plugin install ./dist/plugins/antigravity/<plugin>`.
- **Codex local** — after building, run `codex plugin marketplace add ./dist/plugins/codex-local` and `codex plugin add <plugin>@plugin-agent`, then start a new session.
- **ChatGPT web** — for Colab, follow the README inside `dist/plugins/chatgpt-web/colab` to register the official MCP server and test `list_runtimes` with OAuth.
- **OpenCode** — open the generated directory as an OpenCode workspace bundle (skills live in `.opencode/skills/`, config and MCP servers in `opencode.json`).
- **Claude Code** — run `claude --plugin-dir ./dist/plugins/claude-code/<plugin>`.
- **Cursor** — install the generated directory as a Cursor plugin or copy `.cursor/` rules, skills, and `mcp.json`.

For Antigravity profiles using a `pg-` ID prefix, pass `--plugin-id pg-colab` to `tools/install_antigravity.py`. Use `--action list` to inspect IDs and display names, `--action update` to refresh from the checkout, and `--action uninstall` to remove the selected ID.

The authoring package launches `pa mcp-author` directly. Its 16 native skills cover authoring, tracks, platforms and runtime management alongside 13 MCP tools. The optional gateway skips core skills. Follow the [Plugin DevKit](docs/plugin-devkit.md) for a standalone walkthrough. Standalone authoring requires no checkout, Python runtime or `PLUGIN_AGENT_WORKSPACE` setting. The server runs in the host working directory by default. Set `--workspace <directory>` to choose another root. Use absolute source paths when the host starts in the package directory.

```sh
pa init example --target cursor --output-dir ./standalone --lang rust --risk-tier 1 --license MIT
pa add-target ./standalone/example --target claude-code
pa validate-contract ./standalone/example
pa check ./standalone/example --target cursor --strict
pa build ./standalone/example --target cursor
```

Repeat `--upstream` with a JSON object for each named dependency, for example `--upstream '{"id":"formatter","provider":"npm","url":"prettier","runner":"npx","riskTier":2}'`. Use `--lang` to generate CLI, JSON hook and MCP starters, or select each independently with `--cli-lang`, `--hook-lang` and `--mcp-lang`. See [Language profiles and opt-in tracks](spec/languages/README.md) for toolchains, Go and Maven inspection, and the `pa track` review workflow.

The old canonical Meta Builder package was retired. Install `plugin-agent` in its place and disable the old registration to avoid duplicate servers. The workspace audit helper remains under `.agents/`. Python command wrappers are deprecated for one transition milestone. The legacy renderer remains available as a parity reference for tests.

## ArtCraft in Antigravity

Pick the standalone package matching the document type you are editing. All packages run against locally installed CLIs.

| Package | Antigravity Display Name | Skills | Use Case |
| --- | --- | --- | --- |
| `artcraft-wordcraft` | PA - ArtCraft - WordCraft | `artcraft-wordcraft`, `wordcraft-document-craft`, `wordcraft-review-and-redline` | DOCX, styles, tables, redline/mail-merge, page rendering |
| `artcraft-deckcraft` | PA - ArtCraft - DeckCraft | `artcraft-deckcraft`, `deckcraft-slide-design` | PPTX, decks, masters/themes, animations/transitions, slide rendering |
| `artcraft-pdfcraft` | PA - ArtCraft - PDFCraft | `artcraft-pdfcraft`, `pdfcraft-redaction-and-compliance`, `pdfcraft-forms-ocr-and-batch` | PDF, verified redaction, PDF/A & PDF/UA, forms, OCR, batch ops |
| `artcraft-gridcraft` | PA - ArtCraft - GridCraft | `artcraft-gridcraft`, `gridcraft-modeling-and-formulas`, `gridcraft-analysis-and-charts` | XLSX, CSV, dynamic formulas, tables, pivots/charts, print layout |
| `artcraft-figcraft` | PA - ArtCraft - FigCraft | `artcraft-figcraft` | FIG, FigCraft, design systems, auto layout, prototypes, code handoff |

Example Antigravity installation from the repo root:

```bash
pa build artcraft-wordcraft --target antigravity
agy plugin install ./dist/plugins/antigravity/artcraft-wordcraft
```

Enable each installed package under **Customizations → Installed** and configure **Read folder** and **Write folder** as absolute paths to existing directories. When migrating from `artcraft-suite`, copy folder settings into the standalone packages and disable the old suite to prevent duplicate MCP registrations.

Tested CLI versions: WordCraft 0.21.0, DeckCraft 0.20.0, PDFCraft 0.23.2, GridCraft 0.20.0, and FigCraft 0.21.0. FigCraft runs `figcraft-cli mcp --when-closed headless` so calls attach to a running FigCraft Desktop window when *Preferences › AI agents* is enabled and otherwise fall back to headless mode. `artcraft-figcraft` also supports `codex-local` and `chatgpt-web`. GridCraft requires Linux and Bubblewrap (`/input` maps the read root, `/output` maps the write root). [Antigravity plugin docs](https://antigravity.google/docs/build-plugins/#mcp-servers) · [GridCraft CLI docs](https://github.com/storytold/gridcraft/blob/main/docs/cli.md)

## Compatibility & Platform Builders

Open the [native workspaces and migration guide](platforms/README.md) for Antigravity, Claude Code, Codex and OpenCode. Rebuild the CLI when upgrading a v0.5.0 checkout to use the new validator paths.

The [platform registry](spec/platforms/README.md) defines package and project layouts, capability levels, MCP conventions, and native validators. Cargo embeds the local adapters from these profiles. Use `pa spec list` and `pa spec validate [file]` to inspect them. The MCP server supports protocol 2025-03-26 over stdio.

`pa check` stages a local package and runs built-in checks. In a trusted checkout, use `pa check <id> --target <target> --native --timeout 60` to run the registered host validator. Native checks, scaffolding, and audits require the corresponding workspace and Python 3.11+. Enable these operations over MCP only with `pa mcp-author --workspace <trusted-checkout> --trusted-native`. The flag allows the server to execute checkout scripts. Keep it off for third-party projects.

`pa` provides `init` for canonical shared sources and `scaffold-native` for existing platform-native templates (discoverable via `list_platform_builders`):

```bash
pa scaffold-native example-sidecar --app-name "Example App" --display-name "Panel" --target antigravity --template ui-sidecar-plugin
```

Zotero Cite and Orchestra are registered with native Antigravity profiles under [platforms/antigravity/zotero-cite/](platforms/antigravity/zotero-cite/) and [platforms/antigravity/orchestra-platform/](platforms/antigravity/orchestra-platform/).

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

- **Single-File Design System:** [docs/design/plugin-agent.figcraft](docs/design/plugin-agent.figcraft) (monochrome tokens, brand/app icons, UI kit, MVP screens, and safety modals).
- **Documentation Index:** [docs/README.md](docs/README.md) (active guides vs historical planning notes).
- **Roadmap & Architecture Decisions:**
  - [Project #1 — Plugin Agent Development](https://github.com/users/TerraSurya/projects/1)
  - [Discussion #36 — Rust Cockpit, ECC Adapter, Multi-Folder Injector & Token Optimization](https://github.com/TerraSurya/plugin-agent/discussions/36)
  - [Discussion #37 — Third-Party Component Package Manager & Sync Engine](https://github.com/TerraSurya/plugin-agent/discussions/37)
  - [Discussion #47 — `pa-cockpit` v0.1.0 UI/UX Design & FigCraft Artifact](https://github.com/TerraSurya/plugin-agent/discussions/47)
  - [Discussion #103 — Monorepo Plugin Split & CI/CD Blueprint](https://github.com/TerraSurya/plugin-agent/discussions/103)

## License

Dual-licensed under **`MIT OR Apache-2.0`**:

- [MIT License](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

Third-party components or MCP servers without explicit redistribution permission are **not** vendored in this repository; follow each plugin README for upstream setup.
