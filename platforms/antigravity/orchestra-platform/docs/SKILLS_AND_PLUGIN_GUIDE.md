# Skills and Plugin Guide

This guide explains how **Google Antigravity**, **Codex CLI**, and **OpenCode CLI** discover and use Orchestra Platform's plugin rules, orchestrator-only skills, and shared global skills without colliding with built-in skills.

---

## 1. Plugin Architecture (`plugin/`)

The Antigravity plugin lives at `plugin/` and packages everything the orchestrator needs:

```text
plugin/
├── plugin.json                              # Manifest: name="orchestra-platform", version="0.1.0"
├── assets/
│   └── logo.svg                             # Square high-contrast plugin icon
├── mcp_config.json                          # Stdio MCP entry ("mcp") -> uv ... orchestra-mcp
├── rules/
│   └── AGENTS.md                            # Always-on orchestrator rules (< 24,000 bytes)
├── sidecars/
│   └── orchestra_board/                     # Swarm-style Aux Pane UI (`SIDECAR_UI_ENTRYPOINT_AUX_PANE`)
│       ├── sidecar.json
│       ├── preload.js
│       ├── index.html
│       ├── styles.css
│       └── app.js
└── skills/                                  # Antigravity plugin-scoped workflows
    ├── orchestra-route-task/SKILL.md
    ├── orchestra-parallel-bakeoff/SKILL.md
    ├── orchestra-review-worktree/SKILL.md
    └── pg-orchestra-worktree-hygiene/SKILL.md
```

### Aux Pane UI (`sidecars/orchestra_board/`)

Like Antigravity's built-in **Swarm** plugin, `orchestra_board` registers a read-only web UI sidecar (`orchestra-ui-sidecar`) with `SIDECAR_UI_ENTRYPOINT_AUX_PANE` and `show_in_toolbar: true`. Once the plugin is enabled, open **Orchestra** from the conversation `+` menu, the header toolbar shortcut icon, or via a `[Orchestra](sidecar://orchestra-platform/orchestra_board/)` pill in chat.

### Installing from a different checkout

From the `platforms/antigravity/orchestra-platform` directory in the checkout you want Antigravity to run:

```bash
uv sync --locked
output="$(mktemp -d)/orchestra-platform"
uv run --locked python scripts/render_antigravity_plugin.py "$output"
agy plugin validate "$output" --strict
agy plugin install "$output"
```

The generated MCP and sidecar configurations use the same project's Python environment and Orchestra configuration. The renderer uses `ORCHESTRA_CONFIG` when set, then `~/.local/share/orchestra-platform/config.toml`. Pass `--config /path/to/config.toml` to select a different existing file. The plugin uses the data directory and database referenced by that configuration. Use absolute or home-relative paths for the configured data directory and repository roots so both processes can start from any working directory.

For profiles using a custom installed ID such as `pg-orchestra-platform`, pass `--plugin-id pg-orchestra-platform` to the renderer. The rendered manifest and conversation sidecar link use that ID. Use the same ID on subsequent installs to keep the MCP namespace consistent.

If the checkout moves, run `uv sync --locked --reinstall-package orchestra-platform` from its new location, render to a fresh output directory, and reinstall the plugin. Repeat rendering and installation if the configuration file, data directory, or allowed repository roots change, so the sidecar's read permissions match the new settings.

### Existing native installation


1. Validate the plugin manifest, MCP config, rules, and skills:
   ```bash
   agy plugin validate $HOME/Workspace/projects/plugin-agent/platforms/antigravity/orchestra-platform/plugin --strict
   ```
2. Install or symlink `plugin/` into `~/.gemini/config/plugins/orchestra-platform` (or register it via `~/.gemini/config/plugins.json`):
   ```bash
   ln -sfn $HOME/Workspace/projects/plugin-agent/platforms/antigravity/orchestra-platform/plugin \
     ~/.gemini/config/plugins/orchestra-platform
   agy plugin list
   ```
3. Confirm the MCP server key (`mcp`) stays short so Antigravity's tool prefix (`mcp_orchestra-platform_mcp_`) leaves ample room under the 64-character tool-name limit.

---

## 2. Orchestrator-Only, Shared Global, & Repo Developer Skills

| Scope | Location | Consumers | Purpose |
| :--- | :--- | :--- | :--- |
| **Plugin Skills** | `plugin/skills/` | Google Antigravity only (active only when plugin is enabled) | `orchestra-route-task`, `orchestra-parallel-bakeoff`, `orchestra-review-worktree`, `pg-orchestra-worktree-hygiene` |
| **Worker Shared Skills** | `shared-skills/` -> `~/.agents/skills/` (+ `~/.codex/skills/`) | Codex CLI, OpenCode CLI | `orchestra-worker-protocol`, `orchestra-worktree-hygiene` |
| **Repo Developer Skill** | `.agents/skills/` | Coding agents working inside this repo | `onboard-orchestra-platform` (researches and onboards new worker CLIs per [PLATFORM_ONBOARDING.md](./PLATFORM_ONBOARDING.md)) |

Workers (`codex` and `opencode`) do **not** need orchestrator skills (`route-task`, `parallel-bakeoff`, `review-worktree`) because workers never dispatch other workers or merge branches. Keeping those inside `plugin/skills/` keeps worker context lean.

### Zero-Collision Guarantee

Before creating any skill name, M0 audited existing local skills:
- **Codex built-ins (`~/.codex/skills/.system/`):** `create-statusline`, `imagegen`, `openai-docs`, `review-agent`, `skill-creator`, `skill-installer`.
- **Existing `~/.agents/skills/`:** *(cleaned — formerly ECC `ecc` and `source-command-*`; now holds `orchestra-*` symlinks)*.
- **OpenCode user skills (`~/.config/opencode/skills/`):** `bruno-cli`, `markdown-render-rules`, `obsidian-memory`.
- **Antigravity user skills (`~/.gemini/config/skills/`):** `colab-cli`.

All Orchestra skills use the `orchestra-*` prefix and never touch `.system/` or existing entries.

---

## 3. Syncing Global Skills (`scripts/sync_skills.py`)

`scripts/sync_skills.py` is idempotent and defaults to `--dry-run` so you can inspect planned changes before modifying your home directory.

### Preview Changes (Default)

```bash
uv run --offline python scripts/sync_skills.py
```

### Apply Symlinks for Codex & OpenCode Workers

```bash
uv run --offline python scripts/sync_skills.py --apply
```

What `--apply` does:
1. Validates YAML frontmatter (`name` lowercase-hyphenated matching folder name, non-empty `description`) for every folder in `shared-skills/`.
2. Symlinks `shared-skills/*` into `~/.agents/skills/` (discovered by OpenCode CLI and Codex CLI).
3. Symlinks `shared-skills/*` into `~/.codex/skills/` when `~/.codex` exists (or `--codex` is passed), skipping `.system/` and refusing to clobber non-Orchestra files.
4. Intentionally leaves `~/.gemini/config/skills.json` untouched so Antigravity loads Orchestra skills strictly through the `orchestra-platform` / `pg-orchestra-platform` plugin lifecycle.

### Useful Flags

- `--dry-run` *(default)*: Print planned operations without touching disk.
- `--apply`: Create symlinks in `~/.agents/skills/` and (when present) `~/.codex/skills/`.
- `--skip-codex`: Sync only `~/.agents/skills/`.
- `--json`: Machine-readable JSON output for automation or verification.
