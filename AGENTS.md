# Plugin Agent workspace

Use `tools/plugin_builder.py` to discover, build, or check the canonical sources in `plugins/`. A build selects one target profile and emits its native package under `dist/plugins/`. Edit the common skill or the relevant variant at the source.

New Plugin Agent packages use `PA - App Name - Plugin Name` as their display label. Use Meta Builder's `init` or `scaffold-native` with the app family and plugin label. Keep `name` in lowercase kebab-case and preserve existing IDs and MCP server keys when changing labels.

The Antigravity Meta Builder still exposes the platform inventory and audit commands. Platform subdirectories retain their native template scaffold commands for existing workflows. The Colab and Factory I/O pilots use the canonical source layout described in `README.md`.

> **Single source of truth:** Root instructions live in `AGENTS.md`. `GEMINI.md` and `CLAUDE.md` at the repository root are symlinks to `AGENTS.md` so all platforms stay in sync. Platform-specific subfolder rules remain under `antigravity/`, `claude-code/`, and `codex/`.

## Git & GitHub (`gh`) Workflow Rules

- **Never edit, commit, or push directly on `main`.** Always check `git status -sb` first and work on a dedicated branch (`feat/...`, `fix/...`, `chore/...`, `docs/...`, `refactor/...`).
- **Standard PR workflow with `gh` CLI:**
  1. Create a branch from up-to-date `main`: `git checkout -b <type>/<short-description>`
  2. Make changes, run `python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict` (and relevant plugin checks/tests).
  3. Commit on the feature branch and push: `git push -u origin <branch>`
  4. Open a Pull Request targeting `main` using the repository PR template **with required PR metadata** (`--milestone`, `--label` from existing repo labels, `--assignee "@me"`):
     ```bash
     gh pr create --base main \
       --milestone "<matching-milestone>" \
       --label "<existing-label>" \
       --assignee "@me" \
       --template PULL_REQUEST_TEMPLATE.md
     ```
     Link related issues with `Closes #<number>` (do not add PRs as separate duplicate cards in Project #1 when already linked via the issue).
  5. Request review/merge; only run `gh pr merge` after checks pass and approval is given. See `CONTRIBUTING.md` for full details.

## GitHub Discussions, Labels, Issue Types & Issue Fields

- **Mandatory Native Issue Type:** Every Issue MUST have its native GitHub Issue Type set (`Bug`, `Feature`, or `Task`). When creating an issue from the CLI or API, immediately set its type:
  ```bash
  gh api repos/TerraSurya/plugin-agent/issues/<number> -X PATCH -f type=<Bug|Feature|Task>
  ```
- **Mandatory Account Issue Fields (`Priority` & `Effort`):** Account-level Issue Fields are shared across all `TerraSurya` repositories (and linked into Project #1). Every new Issue MUST set:
  - **`Priority`:** `Critical`, `High`, `Medium`, or `Low`
  - **`Effort`:** `XS` (`< 2 hours`), `S` (`<= 1 day`), `M` (`2-3 days`), `L` (`1 week`), or `XL` (`> 1 week` — split into sub-issues)
  - Query `fieldId` and `singleSelectOptionId` from `repository(owner: "TerraSurya", name: "plugin-agent").issueFields`, then apply via GraphQL `setIssueFieldValue` (works per-field without clearing unrelated fields):
    ```bash
    gh api graphql -f query='mutation { setIssueFieldValue(input: { issueId: "<ISSUE_NODE_ID>", issueFields: [ { fieldId: "<PRIORITY_FIELD_ID>", singleSelectOptionId: "<PRIORITY_OPT_ID>" }, { fieldId: "<EFFORT_FIELD_ID>", singleSelectOptionId: "<EFFORT_OPT_ID>" } ] }) { issue { number } } }'
    ```
  - Do not recreate `Priority` as a Project-only field or as `priority:*` labels.
- **Use Existing Labels Only (Discussions, Issues, PRs):** Always check `gh label list --repo TerraSurya/plugin-agent` first and attach **only** labels that already exist in the repository.
- **Discussions Labeling:** Discussions should rely on existing repository labels (attached via GitHub GraphQL `addLabelsToLabelable`) rather than ad-hoc title tags or creating new discussion categories.
- **Never Create Labels Unilaterally:** Never run `gh label create` without explicit owner approval. If a relevant label does not exist yet:
  1. Attach the closest existing label in the meantime (e.g., `architecture`, `needs-decision`, `documentation`).
  2. **Propose the new label** to the owner with its suggested `name`, `description`, `color`, and rationale.
  3. Only create the label after explicit approval.
