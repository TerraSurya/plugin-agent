# Contributing to `plugin-agent`

Thank you for contributing! To keep `main` clean, traceable, and always deployable, all changes must go through a branch and Pull Request.

## 1. Branching Rules

- **Never commit or push directly to `main`.**
- Always branch off the latest `main` using a descriptive prefix:
  - `feat/<short-description>` — new plugin, skill, or capability
  - `fix/<short-description>` — bug fix
  - `chore/<short-description>` — tooling, CI, dependencies, or repo maintenance
  - `docs/<short-description>` — documentation updates
  - `refactor/<short-description>` — code restructuring without behavior change

```bash
git checkout main
git pull origin main
git checkout -b feat/my-change
```

## 2. Standard Workflow with GitHub CLI (`gh`)

1. **Check status** before making edits:
   ```bash
   git status -sb
   ```
2. **Implement & verify** your changes locally (see Verification section below).
3. **Commit** with clear, focused commit messages:
   ```bash
   git add <files>
   git commit -m "Describe your change concisely"
   ```
4. **Push** your branch to `origin`:
   ```bash
   git push -u origin <branch-name>
   ```
5. **Open a Pull Request** targeting `main` using the PR template and setting required metadata (`--milestone`, existing `--label`, `--assignee`):
   ```bash
   gh pr create --base main \
     --milestone "<matching-milestone>" \
     --label "<existing-label>" \
     --assignee "@me" \
     --template PULL_REQUEST_TEMPLATE.md
   ```
   Link related issues via `Closes #<number>` so they appear automatically under `Linked pull requests` in Project #1 without duplicating board cards.
6. **Merge** only after review and required checks pass:
   ```bash
   gh pr merge --squash --delete-branch
   ```

## 3. Verification Before Opening a PR

Run the relevant checks before pushing:

- **Platform builders audit (strict):**
  ```bash
  python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict
  ```
- **Canonical plugin check** (when editing `plugins/<name>/`):
  ```bash
  python3 tools/plugin_builder.py check <plugin> --target <target>
  ```
- **Plugin unit tests** for any modified plugin under `antigravity/`, `codex/`, `opencode/`, or `claude-code/`.

## 4. Pull Request, Issue & Discussion Standards

- Use `.github/PULL_REQUEST_TEMPLATE.md` for every PR and link related issues (`Closes #<number>`).
- Use `.github/ISSUE_TEMPLATE/` when reporting bugs, proposing features, planning tasks, or drafting RFCs.
- Keep PRs focused; avoid mixing unrelated changes or committing temporary artifacts.

### Language Policy

Write all repository documentation, commit messages, Issues, Pull Requests, Discussions, and AI-agent interactions in **clear, concise English** for consistency, token efficiency, and international readability.

### Native Issue Types (Required)

Every Issue must have one of the repository's enabled native GitHub Issue Types: **`Bug`**, **`Feature`**, or **`Task`**.
- Issues created via `.github/ISSUE_TEMPLATE/*.yml` set the type automatically.
- Issues created via `gh` CLI or API must immediately set the type:
  ```bash
  gh api repos/TerraSurya/plugin-agent/issues/<number> -X PATCH -f type=<Bug|Feature|Task>
  ```

### Account Issue Fields (`Priority` & `Effort`)

`TerraSurya` defines two global Issue Fields shared across all repositories under the account and surfaced directly in Project #1:

| Field | Allowed Values | Purpose |
|---|---|---|
| **`Priority`** | `Critical`, `High`, `Medium`, `Low` | Cross-repository triage priority (aligned with GitHub's standard scale) |
| **`Effort`** | `XS` (`< 2 hours`), `S` (`<= 1 day`), `M` (`2-3 days`), `L` (`1 week`), `XL` (`> 1 week`) | T-shirt complexity sizing (`XL` signals splitting into sub-issues) |

Set Issue Fields on newly created issues via GitHub GraphQL (look up IDs first via `repository(owner: "TerraSurya", name: "plugin-agent").issueFields`):
```bash
gh api graphql -f query='{ repository(owner: "TerraSurya", name: "plugin-agent") { issueFields(first: 20) { nodes { ... on IssueFieldSingleSelect { id name options { id name } } } } } }'
gh api graphql -f query='mutation { setIssueFieldValue(input: { issueId: "<ISSUE_NODE_ID>", issueFields: [ { fieldId: "<PRIORITY_FIELD_ID>", singleSelectOptionId: "<PRIORITY_OPT_ID>" }, { fieldId: "<EFFORT_FIELD_ID>", singleSelectOptionId: "<EFFORT_OPT_ID>" } ] }) { issue { number } } }'
```
Keep `Priority` and `Effort` exclusively in Issue Fields — do not duplicate them as `priority:*` labels or Project-only custom fields.

### Discussions & Label Policy

- **Choose the matching Discussion category** (do not put every thread in `Ideas`):
  - **`Ideas`** — Feature proposals, architecture RFCs, and design explorations.
  - **`Q&A`** — Technical or usage questions expecting a single accepted answer.
  - **`General`** — Open-ended discussions, workflow coordination, and cross-cutting topics.
  - **`Polls`** — Quick votes between concrete design or priority options.
  - **`Announcements`** — Version releases, major milestones, and breaking-change notices.
  - **`Show and tell`** — Plugin demos, `pa-cockpit` UI showcases, and experiments.
- **Discussion lifecycle & closure policy:**
  - **Keep open** while brainstorming is active, `needs-decision` / `needs-design` questions remain unanswered, or later phases of a multi-phase RFC are still undecided.
  - **Close using GitHub's native close reasons** once settled (owner approval required; post a brief summary comment linking the relevant PRs/Issues and remove stale `needs-decision` / `needs-design` labels first):
    - **`RESOLVED`** — Decisions are locked (ADR recorded) and either shipped in merged PRs or fully promoted into tracked Issues.
    - **`OUTDATED`** — Superseded by a newer RFC/architecture direction or no longer applicable.
    - **`DUPLICATE`** — Already covered by another Discussion (link the canonical thread).
  - **`Q&A` threads:** Use GitHub's **Mark as answer** on the accepted reply before closing (or to signal resolution).
  - Closed Discussions remain searchable as architecture decision history (ADR trail) and can be reopened if assumptions change.
- **Check existing labels first:** Run `gh label list --repo TerraSurya/plugin-agent` before labeling any Discussion, Issue, or PR.
- **Existing labels only:** Attach only labels that already exist in the repository. Discussions should use existing repository labels (rather than ad-hoc tags or creating new discussion categories).
- **Propose before creating new labels:** Never create a new label unilaterally (`gh label create`). If a relevant label does not exist, apply the closest existing label and **propose the new label** (`name`, `description`, `color`, and rationale) to the repository owner for approval first.
