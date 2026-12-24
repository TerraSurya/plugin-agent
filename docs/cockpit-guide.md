# Plugin Agent Cockpit (`pa-cockpit`) User Guide

`pa-cockpit` is the desktop manager for discovering, staging, auditing, and syncing AI agent components (Skills, Rules, Agents, Hooks, Commands, and MCP servers) into your projects across Antigravity, Claude Code, Codex, and OpenCode.

---

## 1. The 5-Step Workflow

```text
1. Sources  →  2. Catalog  →  3. Project Workspace & Context Cost  →  4. Diff & Sync  →  5. Disk
```

1. **Sources (`Settings → Git & Cache` or Sidebar → `Sources`):**
   - Register local plugin directories or remote Git repositories (such as `ecc` or custom team repos).
   - Click the refresh icon to index local sources or fetch/pin remote Git sources into your local read-only cache (`$XDG_CACHE_HOME/plugin-agent/sources/`).
2. **Catalog (`Plugins → Catalog` / `Plugins → Installed`):**
   - Check the **Target Project** bar at the top to confirm which project you are staging components for (switch projects inline if you have multiple registered, or click **+ New Project** first).
   - Use search (`Ctrl+K`) and the filter button to narrow by component kind or source.
   - Click **`+`** on a component to **stage** it for the active project, click a row to inspect details in the right drawer, or click **`×`** to remove it.
3. **Project Workspace & Estimated Context Cost (Sidebar → `<Project>`):**
   - Review the **Primary Folder** and any **Member Folders** (monorepo subfolders automatically derive `paths:` frontmatter globs; external sibling repos receive independent targets).
   - Review **Estimated Context Cost** to keep Rules, Skills, MCP Tools, and Hooks within your token budget.
   - Choose your **Target Platform** (`Antigravity`, `Claude Code`, `Codex`, `OpenCode`) and **Sync Mode** (`Team-Committed` or `Local Overlay`).
4. **Diff & Sync (`Diff & Sync` tab or `Diff & Sync` button in the Target bar):**
   - Run **Dry-Run** to preview exact file creates, updates, removals, and local modification conflicts before touching disk.
5. **Disk (`Apply Sync`):**
   - Writes the staged files into the platform's native project paths (e.g., `.agents/`, `.claude/`, `.opencode/`), updates `.plugin-agent/manifest.toml` and `.plugin-agent/lock.json` (in `Team-Committed` mode) or local overlay hashes + `.git/info/exclude` (in `Local Overlay` mode), and transitions badges from **`Staged`** to **`Synced`**.

---

## 2. Status Badges

| Badge | Meaning |
| --- | --- |
| **`Staged`** | Selected in `pa-cockpit`, pending `Apply Sync` (not yet written or matching disk). |
| **`Synced`** | Written to disk and matching the project's lockfile or local overlay hash. |
| **`Conflict`** | The emitted file on disk was modified locally and diverges from the recorded hash. `pa-cockpit` keeps your local edits safe until resolved. |
| **`Unsupported`** | The component kind is not supported by the active project's selected target platform (blocked from staging and dry-run). |

---

## 3. `Team-Committed` vs. `Local Overlay`

| Mode | Where State Lives | Git Behavior | Best For |
| --- | --- | --- | --- |
| **Team-Committed** | `.plugin-agent/manifest.toml` + `.plugin-agent/lock.json` + emitted platform files | Committed to your repository so teammates reproduce the exact pinned SHAs and components. | Shared team standards, project rules, and reproducible CI/agent setups. |
| **Local Overlay** | Local XDG Cockpit config (`overlay_hashes`) + emitted platform files | Emitted paths are automatically added to `.git/info/exclude` (never pollutes `git status` or `.gitignore`). | Personal workflow skills, local experiments, or repos where you cannot commit agent configs. |

---

## 4. Estimated Context Cost

The **Estimated Context Cost** bar breaks down how much prompt/context budget your active selection consumes across four categories:

- **Rules** (blue) — always-on project rules/instructions
- **Skills** (green) — skill markdown and references
- **MCP Tools** (purple) — tool schema overhead from MCP servers
- **Hooks & Commands** (amber) — hook scripts and slash commands

Click any category row to expand the per-item token breakdown and trim heavy items before syncing.

---

## 5. Security Risk Tiers

Every discovered component is classified into one of three risk tiers (Discussion #37):

- **Tier 0 — Declarative Text (`SKILL.md`, `rules/*.md`, `agents/*.md` without `scripts/`):** Safe declarative instructions; review diffs and token deltas on updates.
- **Tier 1 — Executable Scripts & Hooks (`skills/*/scripts/*`, `hooks/`, `commands/`):** Can execute local code; requires explicit approval in `pa-cockpit` before staging and re-approval when hashes change.
- **Tier 2 — External Server / Runtime (MCP servers, CLIs):** Persistent processes with filesystem/network access; requires explicit approval, exact version/SHA pinning, and isolated runtime setup.

---

## 6. Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+B` | Toggle sidebar |
| `Ctrl+K` or `Ctrl+F` | Focus search input |
| `Ctrl+N` | Open **Create Project** modal |
| `Ctrl+,` | Toggle **Settings** |
| `Alt+Left` / `Alt+Right` | Navigate back / forward |
| `Esc` | Dismiss active modal, popover, or inspector drawer |

---

## 7. Troubleshooting

- **Catalog is empty:** Open `Settings → Git & Cache`, verify your local `plugins/` path exists or click **Fetch** on a Git source, then click **Reload**.
- **`+` button is disabled in Catalog:** Either no project is registered yet (click **+ New Project** in the Target bar), or the component kind is **`Unsupported`** on the active project's target platform.
- **`Conflict` badge appears after editing a file:** `pa-cockpit` never overwrites locally modified files silently. Open **Diff & Sync** to inspect the conflicting path; either keep your local edit, revert it in Git, or remove and re-sync the component.
- **Selected item still shows `Staged`:** Selecting a component in Catalog only stages it in memory/config. Open **Diff & Sync** and click **Apply Sync** to write files to disk.
