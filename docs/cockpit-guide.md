# Plugin Agent Cockpit (`pa-cockpit`) User Guide

For the split repositories, follow the [application catalog guide](application-catalog.md) to register the two local `plugins/` directories and review existing selections.


`pa-cockpit` is the desktop manager for discovering, staging, auditing, editing, and syncing AI agent components (Skills, Rules, Agents, Hooks, Commands, and MCP servers) into your projects across Antigravity, Claude Code, Codex, OpenCode, and Cursor.

## Choose a plugin scope

On Linux with Cockpit v0.7.0 or later, open **Plugins → Manage**. Choose the scope and platform together. Manage starts with the active project target or, without a project, the default set in **Settings → Defaults**. If the target has no global inventory, Cockpit tries the configured default and then Codex. The controls describe a proposed destination. Switching tabs or scopes alone does not write to a host or a project.

| Scope | Destination | How to proceed |
| --- | --- | --- |
| Global Platform | Current user of Codex, Claude Code or Antigravity across projects | Choose a native operation and preview it. No registered project is required. |
| Global Platform → OpenCode ([v0.8.1](releases/v0.8.1.md) or later) | User configuration and the directory where Cockpit was launched | Choose **List installed** to inspect [package declarations](plugin-inventory.md#inspect-opencode-configuration). Use OpenCode for changes. |
| Project | Active workspace and its shared files | Stage components in Catalog. **Save & review sync** saves the target and mode in Cockpit and opens Sync & Diff. |
| Local Overlay | Active workspace with private files and Git exclusions | Review the exclusions and proposed writes in Sync & Diff. |

For project scopes, check the displayed project and folder before saving. Only **Apply Atomic Sync** writes the proposed files. If a staged source is missing, click **Review missing source**. Refresh the original source or explicitly stage its replacement before unstaging the missing selection. The missing selection pauses sync and prevents accidental removal.

### Manage a global registration

**OpenCode users can stop after List installed.** Launch Cockpit in the directory you want to inspect. Selecting a project in the sidebar leaves that directory unchanged. The inventory shows configured packages. Check loading and make changes in OpenCode itself.

The steps below apply to **Codex, Claude Code and Antigravity**. Check the [host capability table](plugin-inventory.md#inspect-native-plugin-registrations) before choosing an action.

1. Click **List installed** to query the selected host. Check the plugin ID, version, enabled state, ownership and any duplicate scopes. **Select** fills the plugin ID. Resolve duplicates in the host before making a change.
2. Choose **Install** or **Adopt** and enter the marketplace name or unpacked package directory. Adoption records a matching registration without changing its enabled state. For an already managed plugin, select a supported action such as **Disable**, **Update**, **Remove** or **Rollback**. These use the recorded source.
3. Click **Preview**. Check the profile, package fingerprint, permissions and native command. Editing the form invalidates the review. Confirm only the intended change. **Verified** means a fresh native process checked the result. Signed-in invocation is a separate test.
4. For Claude Code, prefer a registered marketplace. If none offers the plugin, choose **Local setup** and preview the package directory. Confirm marketplace registration, then click **Use this marketplace**. Preview and confirm installation separately.
5. If an operation stops midway, check the host and repeat the same preview. **Finish recovery** can verify an existing result without repeating the native command. A retry with a command requires a fresh review. See [supported operations and rollback limits](plugin-inventory.md#manage-a-user-plugin).

---

## 1. The 3-Pane Workspace & 5-Step Workflow

`pa-cockpit` uses a 3-pane desktop layout:

- **Left Sidebar:** Top switcher & navigation controls (`Toggle Sidebar`, `Back`, `Forward`, `Search`), primary actions (`+ New Project`, `Sync & Diff`, `Plugins`), `Pinned` section with inline filter (`Filter` icon) and multi-project collapsible trees (quick links + up to 5 project skills/files with `Show N More`), `Projects`, collapsible `Sources`, and bottom-pinned `Settings`.
- **Center canvas** — Reopen Projects with Ctrl+B. The workspace menu offers Preview Dry-Run, Apply Atomic Sync, Reload Sources, Open Diff & Sync, a sidebar toggle and Workspace Settings. Use Overview, Components and Diff to move between project views even when Projects is folded.
- **Right sidebar** — Use Ctrl+Shift+B or `Ctrl+\` for Quick Access or the current document. At 1280 px and above, Projects and the editor can share the workspace. At 960–1279 px, Projects folds away and Files can take the place of the document. Below 960 px, select **Editor · Unsaved** to return to a draft. Resizing never saves or discards edits.

```text
1. Sources  →  2. Catalog  →  3. Project Workspace & Context Cost  →  4. Diff & Sync  →  5. Disk
```

1. **Sources (`Settings → Git & Cache` or Sidebar → `Sources`):**
   - Register local plugin directories or remote Git repositories (such as `ecc` or custom team repos).
   - Click the refresh icon to index local sources or fetch/pin remote Git sources into your local read-only cache (`$XDG_CACHE_HOME/plugin-agent/sources/`).
2. **Catalog (`Plugins → Catalog` / `Plugins → Installed`):**
   - Check the **Target Project** bar to confirm which project will receive the staged components. Switch projects inline or click **+ New Project**. In **Create Project**, use **Add Folder** or paste a local path and click **Add**. Repeat for each folder in the workspace. Create also checks a path still in the input field. Use the optional project name or rename the project from Overview.
   - Use search (`Ctrl+K`) and the filter button to narrow by component kind, source, or target platform (`Antigravity`, `Claude Code`, `Codex`, `OpenCode`, `Cursor`).
   - Click **`+`** on a component to **stage** it for the active project, click a row to inspect its contents in the right sidebar, or click **`×`** to remove it.
3. **Project Workspace & Estimated Context Cost (Sidebar → `<Project>`):**
   - Review the **Primary Folder** and any **Member Folders** (monorepo subfolders automatically derive `paths:`/`globs:` frontmatter globs; external sibling repos receive independent targets).
   - Review **Estimated Context Cost** to keep Rules, Skills, MCP Tools, and Hooks within your token budget. Settings shows a hint when it applies the 500-token minimum.
   - Choose your **Target Platform** (`Antigravity`, `Claude Code`, `Codex`, `OpenCode`, `Cursor`) and **Sync Mode** (`Team-Committed` or `Local Overlay`).
4. **Diff & Sync (`Diff & Sync` tab, `⋮` Workspace menu, or `Diff & Sync` button in the Target bar):**
   - Run **Dry-Run** to preview exact file creates, updates, removals, key-level config merges, and local modification conflicts before touching disk.
5. **Disk (`Apply Sync`):**
   - Writes the staged files into the platform's native project paths (e.g., `.agents/`, `.claude/`, `.codex/`, `.opencode/`, `.cursor/`), merges JSON/TOML config keys safely, updates `.plugin-agent/manifest.toml` and `.plugin-agent/lock.json` (in `Team-Committed` mode) or local overlay hashes + `.git/info/exclude` (in `Local Overlay` mode), and transitions badges from **`Staged`** to **`Synced`**.

---

## 2. Right Sidebar Skill/File Read & Update (RU) & C/D Boundary

Clicking any project skill/file in the left sidebar, any component in **Project → Components** or **Catalog**, or opening a path via **Right Sidebar → Quick Access (`Open File` or search)** loads the target file in the right sidebar inspector (close the file to return to Quick Access).

**Open README** and **Open AGENTS.md** resolve files inside the primary folder. **Open in Terminal** requests a local terminal with that folder as its working directory. These actions require an active project.

### Read and edit

Documents open in reading mode. Cockpit renders Markdown locally and displays other files as plain text. Links in the reading pane do not open external pages.

- Choose **Edit** (pen) in the upper right to edit the original text. Read-only files show a reason instead of an edit button.
- Choose **Read** (book) to save a changed draft and return to reading. If validation fails, the file changes on disk or the write fails, Cockpit keeps the editor and draft open. Correct the problem and retry. Switching modes with a clean file never writes it.
- **Save** or Ctrl+S saves in place and keeps you editing. **Revert** prompts before discarding edits. Resizing and folding panels never save a draft.
- When you close the application with a draft, **Cancel** or Escape returns to editing. **Discard Changes** exits without writing the draft. **Save & Exit** exits only after a successful save. This protects normal window closure. It cannot recover edits after a crash or power failure.

Open **Files** and type immediately to filter the list without editing the document. Press Escape or choose **Close** to return focus to **Files**. Press Enter or Space to reopen it.

**Files** starts in the document’s folder. You can go up to its primary or registered member folder. The list skips symlinks and considers up to 1,000 entries per directory.

Use the previous tab to return to a file in either folder. When filenames match, the tabs show **Primary** or the member number. Within the same root they show the differing folders instead. If a folder is removed while you are deciding whether to save or discard a draft, Cockpit cancels the switch and keeps the draft.

### Read & Update Authorization Rules
- **Editable:** Regular, non-symlink UTF-8 files (`<= 512 KiB`) located inside the active project's **Primary Folder**, any registered **Member Folder**, or `<config_dir>/standalone-skills/` (detached standalone skills), provided **Allow editing project & detached files in Right Sidebar** is enabled in **Settings → Permissions & Tiers**.
- **Strictly Read-Only (`Read-Only` badge):**
  - Upstream Git source checkouts under `$XDG_CACHE_HOME/plugin-agent/sources/` (use **Stage for Project** or **Detach / Fork** to edit locally).
  - External catalog previews outside the active project.
  - Symlinked or non-regular files, binary files, or files exceeding `512 KiB`.
- **Save Safety Gates:**
  - The editor accepts up to and including 512 KiB (524,288 UTF-8 bytes). Some characters use several bytes. If the draft is too large, the editor shows how many bytes to remove. Save, Ctrl+S, Read, Overwrite, Save & Continue and Save & Exit all preserve the draft and leave the file untouched on rejection. Return to editing, shorten the draft until the warning clears, then retry.
  - `SKILL.md` YAML frontmatter (`name`, `description`, `paths`) is validated before saving when **Validate SKILL.md frontmatter on save** is enabled.
  - External disk changes since opening are detected via SHA-256 and surfaced with **Reload from Disk** / **Overwrite External Change** options instead of silent overwrites.
  - Writes are atomic (`<filename>.<pid>.tmp` + rename) and immediately refresh disk sync caches, `Conflict` / `Synced` status pills, and **Estimated Context Cost**.
  - A dialog protects unsaved edits before Revert, switching files, closing the inspector or leaving the project. **Cancel** or Escape resumes editing. **Discard Changes** drops the draft. **Save & Continue** proceeds only if saving succeeds. A failure leaves the draft available.

### Create & Delete (C/D) Scope Boundary
- **Create (C):** Multi-target plugin scaffolding (`plugin-source.json`, `variants/`, `skills/`, MCP configs) stays in the Rust `pa` CLI (`pa init`, `pa build`) and the `plugin-agent` authoring plugin to preserve a single validated authoring pipeline; project-local quick creation is deferred as a separate follow-up.
- **Delete (D):** Managed components are removed safely via **Remove** + **Apply Sync** (which honors local modification conflict guards). Unmanaged files on disk are never deleted from the right sidebar so `pa-cockpit` preserves its non-destructive guarantee.

---

## 3. Status Badges

| Badge | Meaning |
| --- | --- |
| **`Staged`** | Selected in `pa-cockpit`, pending `Apply Sync` (not yet written or matching disk). |
| **`Synced`** | Every required file and configuration key matches its ownership record in the primary folder and every external target. Gateway skills also require their source root on each target. |
| **`Conflict`** | A local edit differs from the recorded hash on at least one target. A conflict takes precedence over pending writes, even when only a reference or script changed. `pa-cockpit` keeps your local edits safe until resolved. |
| **`Unsupported`** | The component kind is not supported by the active project's selected target platform (blocked from staging and dry-run). |

After an external edit, open **Diff & Sync** and run **Preview Dry-Run** to refresh the badges. A new external folder or a missing output keeps the component **Staged**. A missing team lock or local overlay record also prevents **All synced**. Check the target heading and path before resolving a conflict.

---

## 4. `Team-Committed` vs. `Local Overlay`

| Mode | Where State Lives | Git Behavior | Best For |
| --- | --- | --- | --- |
| **Team-Committed** | `.plugin-agent/manifest.toml` + `.plugin-agent/lock.json` + emitted platform files | Committed to your repository so teammates reproduce the exact pinned SHAs and components. | Shared team standards, project rules, and reproducible CI/agent setups. |
| **Local Overlay** | Local XDG Cockpit config (`overlay_hashes`) + emitted platform files | Uses `.git/info/exclude` for local files. Git still reports changes to tracked files. Review `git status` after syncing. | Personal workflow skills, local experiments, or repos where you cannot commit agent configs. |

### Recover from a failed project sync

Before **Apply Atomic Sync**, back up the primary and external folders, including ignored files and local settings. Avoid editing the same files during sync. **Preview Dry-Run** checks the plan without writing files. A successful preview cannot guarantee that later writes will succeed.

Cockpit prepares the changes for all folders before writing. For example, invalid JSON in an external folder's `.plugin-agent/lock.json` stops the sync before any skill files are installed. A local conflict keeps the local file and allows other planned changes to proceed.

If a write or the final Cockpit settings save fails, Cockpit attempts to undo completed file changes in reverse order. This includes new, updated and removed files, shared configuration, Git exclusions, lockfiles and manifests. The undo records are held in memory. Empty directories can remain, and a crash or power loss can interrupt recovery.

If you see **rollback incomplete**, stop and inspect the reported paths in every affected folder. A file changed by another process may have been left in place. Compare files with your backups, including Git's `info/exclude`, the project metadata and the overlay records in `cockpit.toml`. Restore missing or inconsistent files, correct the original error and preview again before retrying.

In v0.7.1 and earlier, a later folder failure could leave files in earlier folders without matching metadata. Check all folders before retrying an interrupted sync from an older version.

### Switch CLI injection targets

Use `pa index SOURCE --json` to inspect each component's `supported_platforms`. An explicit component list of platforms takes precedence over the plugin defaults. A component without restrictions can use any target that supports its kind. If any selection is incompatible, `pa inject` rejects the entire request before changing the project, including when using `--prune`.

For example, to add a Codex copy of a skill already in Claude Code, preview the change first.

```sh
pa inject --source ./source --project ./project --skill demo --target codex --dry-run --json
```

Review `plan.changes` for file paths and configuration keys and `updated_lockfile` for team ownership. Omit `--dry-run` to apply. By default, Claude Code keeps its files, MCP keys and ownership records. Platforms sharing a destination, such as Codex and Antigravity under `.agents/skills`, use the same physical copy.

To replace the managed selection across the project, add `--prune` to the preview. This can remove omitted files and keys from **all targets and sources**, including local overlays. Check every removal before repeating the command with `--prune` and without `--dry-run`.

### Protect existing files when using Local Overlay

An identical file already in the project stays unmanaged unless Plugin Agent already manages it. A pre-existing config key without an ownership record raises a conflict even if its value matches. Check each folder separately. The same skill can belong to you in one folder and be managed by Plugin Agent in another.

Adding a skill with `pa inject --overlay` keeps unrelated local overlays. An overlay-created `.mcp.json` stays excluded while it has local keys. Adding a key to your existing configuration leaves the file visible. If a local edit blocks an update or removal, the previous hash and exclusion stay in place. Back up the edit and review the conflict before retrying `--prune`.

**Git exclusions only affect untracked files.** Check the matching rule with `git check-ignore -v -- .mcp.json` and review `git status --short --untracked-files=all`. If `git ls-files -- .mcp.json` lists the path, Git already tracks it. Review its diff before staging changes. Local Overlay cannot hide edits to tracked files or exclude individual keys in a shared file.

**Upgrading from v0.7.1 or earlier.** Older overlay records can contain hashes for matching files that Plugin Agent never wrote. A hash alone cannot distinguish these files from managed copies. The upgrade preserves existing records. Before updating, deselecting or pruning a questionable item, close Cockpit and back up the files (including ignored and untracked files) and the relevant state outside the project.

- For Cockpit, inspect the affected project's per-folder `overlay_hashes` in the `cockpit.toml` shown in Settings → General.
- For `pa inject --overlay`, inspect `info/plugin-agent-overlay.json` under the Git common directory (`git rev-parse --git-common-dir`).
- Compare each suspect path with project history or your original copy. If you know a file belongs to you, remove only its hash entry from the affected state, preserving the surrounding TOML or JSON. Check the managed block in Git's `info/exclude` for stale exclusions. Leave uncertain records untouched and pause sync until you can establish ownership.
- Reopen Cockpit and use **Preview Dry-Run**, or repeat the CLI command with `--dry-run`. Verify that no user file is scheduled for update or removal before applying.

---

## 5. Estimated Context Cost

The **Estimated Context Cost** bar breaks down how much prompt/context budget your active selection consumes across four categories:

- **Rules** (blue) — always-on project rules/instructions
- **Skills** (green) — skill markdown and references
- **MCP Tools** (purple) — tool schema overhead from MCP servers
- **Hooks & Commands** (amber) — hook scripts and slash commands

Click any category row to expand the per-item token breakdown and trim heavy items before syncing.

When one or more skills are selected, the card also displays a **Copy vs. MCP Gateway** preview comparing full copied skill tokens against the fixed `pa mcp-gateway` tool overhead (`~240` tokens), along with an inline toggle to switch the project between **Managed Copy** and **MCP Gateway** (zero-file dynamic loading).

---

## 6. Security Risk Tiers

Every discovered component is classified into one of three risk tiers (Discussion #37):

- **Tier 0 — Declarative Text (`SKILL.md`, `rules/*.md`, `agents/*.md` without `scripts/`):** Safe declarative instructions; review diffs and token deltas on updates.
- **Tier 1 — Executable Scripts & Hooks (`skills/*/scripts/*`, `hooks/`, `commands/`):** Can execute local code; requires explicit approval in `pa-cockpit` before staging and re-approval when hashes change.
- **Tier 2 — External Server / Runtime (MCP servers, CLIs):** Persistent processes with filesystem/network access; requires explicit approval, exact version/SHA pinning, and isolated runtime setup.

---

## 7. Settings Menu (`Ctrl+,`)

In Cockpit [v0.8.0](releases/v0.8.0.md) or later, open **General → Appearance** and choose **Dark** (default) or **Light**. Cockpit applies the palette immediately and saves the choice for the next launch.

- **General:** App version, XDG config path (`Open Config Folder`), workspace summary, left/right sidebar visibility and expanded width defaults, `SKILL.md` frontmatter save validation toggle, and keyboard shortcuts reference.
- **Defaults:** Default target platform (`Antigravity`, `Claude Code`, `Codex`, `OpenCode`, `Cursor`), default injection mode (`Local Overlay` / `Team-Committed`), default **Zero-file MCP Gateway** strategy (`pa mcp-gateway`), and sync conflict policy (`Ask` highlights drifted files as needing review; `Keep Local` keeps local edits quietly).
- **Permissions & Tiers:** Right-sidebar file-editing guardrail toggle (`allow_sidebar_file_edits`), read-only cache guarantee notice, Tier 1 script approval toggle, and Risk Tier overview.
- **Context Limits:** Global reference context limit, Tier 3 `references/` accounting toggle, built-in analyzer thresholds (`400`-line `SKILL.md` split warning, `8+` skill router candidate warning), and live active project token summary.
- **Git & Cache:** Read-only source cache directory (`Open Cache Folder`, `Reload All`), saved standalone skills summary (`Open Folder`), source enable/fetch/remove controls, and local/Git source registration.
- **Project Settings:** Project name, `Pin Project` toggle, isolated per-project `Token Budget Limit`, primary folder (`Open Folder`), injection mode, **Zero-file MCP Gateway (`pa mcp-gateway`)** toggle, scope globs, full member folders management (`Browse...`, path input, `Remove`), 5-platform selector, and `Delete Project` (keeps disk files intact).

---

## 8. Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+B` | Toggle left sidebar |
| `Ctrl+S` | Save the visible editable draft |
| `Ctrl+Shift+B` or `Ctrl+\` | Toggle right sidebar |
| `Ctrl+K` or `Ctrl+F` | Focus search input |
| `Ctrl+N` | Open **Create Project** modal |
| `Ctrl+,` | Toggle **Settings** |
| `Alt+Left` / `Alt+Right` | Navigate back / forward |
| `Esc` | Dismiss active modal, popover, or inspector (guarded if edits are unsaved) |

---

## 9. Troubleshooting

- **Catalog is empty:** Open `Settings → Git & Cache`, verify your local `plugins/` path exists or click **Fetch** on a Git source, then click **Reload**.
- **`+` button is disabled in Catalog:** Either no project is registered yet (click **+ New Project** in the Target bar), or the component kind is **`Unsupported`** on the active project's target platform.
- **`Conflict` badge appears after editing a file:** `pa-cockpit` never overwrites locally modified files silently. Open **Diff & Sync** to inspect the conflicting path; either keep your local edit, revert it in Git, or remove and re-sync the component.
- **Selected item still shows `Staged`:** Selecting a component in Catalog only stages it in memory/config. Open **Diff & Sync** and click **Apply Sync** to write files to disk.
- **MCP Gateway entry fails to start in client:** Confirm the `pa` binary (`crates/pa-cli`) is built and available on your `PATH` so the generated `plugin-agent-gateway` MCP entry can invoke `pa mcp-gateway --root ...`.
