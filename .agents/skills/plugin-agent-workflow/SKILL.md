---
name: plugin-agent-workflow
description: >-
  Workspace workflow runbook for TerraSurya/plugin-agent covering read-only status/audit,
  Issue/Discussion backlog recording with mandatory Types and Priority/Effort fields,
  Issue <-> Discussion conversion, branch/PR delivery, and pause/handoff. Use when the
  user asks to check status, continue work, work on an issue, record notes/RFCs,
  convert an issue/discussion, defer, or hand off work in this repo.
---

# Plugin Agent Workflow

Operational runbook for `TerraSurya/plugin-agent` (`PUBLIC`, default branch `main`, active `Protect main` ruleset). Keep this skill strictly inside `.agents/skills/plugin-agent-workflow/` (no global symlinks).

For ready-to-use starter prompts, see [references/prompt-templates.md](./references/prompt-templates.md).

## 1. Verified Source-of-Truth & Local Boundaries

- **GitHub Hub (enabled features):** Issues, Discussions, and Project v2 (`#1 Plugin Agent Development`). Wiki is **disabled**.
- **Auth check before any GitHub write:** Verify `gh auth status` shows active account **`TerraSurya`** (the keyring holds other inactive accounts).
- **Local boundaries:**
  - `crates/` — Rust Cargo workspace (`pa-core`, `pa-adapters`, `pa-cli`, `pa-cockpit`).
  - `plugins/` → `dist/plugins/` — Canonical multi-target sources built with `tools/plugin_builder.py`.
  - `antigravity/`, `claude-code/`, `codex/`, `opencode/` — Native platform builders and app plugins (`zotero-cite`, `orchestra-platform`, `openplc-factoryio`).
  - `docs/` — Active docs indexed in `docs/README.md` (`docs/design/plugin-agent.figcraft`, `docs/releases.md`, `docs/upstream-maintenance.md`). Keep historical notes untouched unless asked.
  - `.agents/` — Workspace-scoped plugins and skills only. Do not create global symlinks or modify unrelated repos.
- **Root rule symlinks:** Root `AGENTS.md` is canonical; `GEMINI.md` and `CLAUDE.md` symlink to `AGENTS.md`. Do not break them.
- **Language policy:** Write all commits, Issues, PRs, Discussions, docs, and handoff notes in clear, concise English. For interactive chat discussions with the human, reply in the language the human uses (e.g., Indonesian, Japanese, English).

## 2. Strict 5-Mode Router & Next-Issue Rule

Identify the exact mode from the user's request. Never silently cross from a read-only or record-only mode into code edits, commits, or PRs.

### Milestone-Centric Work Selection & Audit Gate *(when user says "continue", "lanjut", or "next issue")*
Never pick an arbitrary `Todo` issue and never assume a Milestone is finished just because `open_issues == 0`. Always route deterministically:

1. **Fetch full state (Mode A):** Read open Milestones, Charter Issues (`[Milestone] v* Charter`), open Issues (with `blockedBy`, `issueFieldValues`, `labels`, `milestone`), open Discussions, and Project #1 `Status` + `Order`.
2. **Global Human Verification Banner (mandatory):** Always list all open `needs-verification` Issues across all Milestones under **`Pending Human Verification (N items)`** so deferred manual checks remain visible and never get forgotten.
3. **Active Milestone gate:** Restrict active execution to the **lowest semver `OPEN` Milestone** that is not solely held open by owner-deferred `Needs Verification` items (never skip ahead silently). Exclude Milestone Charter Issues (`[Milestone] ... Charter`) from regular coding execution.
4. **Readiness gate:** Keep only non-Charter issues whose Project #1 `Status` is `In Progress` (resume first) or `Todo`, with **zero `OPEN` issues in `blockedBy`**, and **without** `deferred`, `needs-decision`, or `needs-verification` labels.
5. **Sequence & tie-breakers:** Sort remaining candidates by:
   1. Project #1 `Order` ascending (nulls last; Charter = `5`, work items in steps of `10`: `10, 20, 30, ...`)
   2. Account Issue Field `Priority` (`Critical` > `High` > `Medium` > `Low`)
   3. Account Issue Field `Effort` (`XS` < `S` < `M` < `L` < `XL`)
   4. Issue number ascending
6. **5-Point Milestone Completion Audit *(mandatory when zero ready non-Charter Issues remain)*:** Do **not** auto-advance or close the Milestone. Run and report:
   1. **Scope vs. Charter checklist:** Confirm every agreed deliverable in the Milestone Charter has a merged PR, a resolved Discussion, or an explicit deferral decision.
   2. **Linked Discussions check:** Confirm no open Discussion linked to the Milestone carries unresolved `needs-decision` / `needs-design` blockers.
   3. **Non-issue deliverables check:** Verify docs (`docs/README.md`, user guides, release notes), `Cargo.toml` `[workspace.package] version` sync, and a green `Plugin release` preview run on `main`.
   4. **Pending Human Verification check:** Verify zero unchecked `[Human Verification]` boxes remain (or confirm explicit owner carry-over/waiver).
   5. **Owner Sign-Off:** Emit a structured **Milestone Audit Report** (`Ready to Release` | `Gaps Found` | `Pending Human Verification`) and stop for explicit owner confirmation.

### Human Verification Gate (Non-Negotiable)
When the owner chooses to continue to a later Milestone while manual checks remain pending:
- AI agents may mark code/CI complete, set Project #1 `Status` to **`Needs Verification`** (`b6929afb`), keep the `needs-verification` label, and post a test checklist with evidence.
- **AI agents must NEVER:** close a `needs-verification` Issue, remove the `needs-verification` label, check off a `[Human Verification]` box in a Charter Issue, or close a Milestone containing unverified items without explicit owner confirmation.
- If the owner explicitly waives or carries pending items across a release tag, list every pending item explicitly under **Pending Human Verification** in the release notes and keep them tracked in an open `Needs Verification` Issue / Charter.

### Mode A — Read-Only Status / Audit / Discussion
*Zero local edits. Zero GitHub writes. Always surface Milestone Charter progress and a top-level `Pending Human Verification (N items)` banner.*

```bash
git status -sb
gh issue list --repo TerraSurya/plugin-agent --state open
gh pr list --repo TerraSurya/plugin-agent
gh api repos/TerraSurya/plugin-agent/milestones?state=all --jq '.[] | {number, title, state, open_issues, closed_issues}'
gh api graphql -f query='{ repository(owner:"TerraSurya", name:"plugin-agent") { issues(first:50, states:[OPEN]) { nodes { number title milestone { title } labels(first:10) { nodes { name } } blockedBy(first:10) { nodes { number state } } issueFieldValues(first:10) { nodes { ... on IssueFieldSingleSelectValue { field { ... on IssueFieldSingleSelect { name } } name } } } } } discussions(first:20) { nodes { number title closed stateReason category { name } labels(first:10) { nodes { name } } comments { totalCount } } } } }'
gh api graphql -f query='{ user(login:"TerraSurya") { projectV2(number:1) { items(first:50) { nodes { content { ... on Issue { number title state } } fieldValues(first:15) { nodes { ... on ProjectV2ItemFieldSingleSelectValue { field { ... on ProjectV2SingleSelectField { name } } name } ... on ProjectV2ItemFieldTextValue { field { ... on ProjectV2Field { name } } text } ... on ProjectV2ItemFieldNumberValue { field { ... on ProjectV2Field { name } } number } } } } } } } }'
```

### Mode B — Record-Only Notes / Backlog Creation
*GitHub metadata writes only. Zero local code edits.*

**Create an Issue (all 6 metadata items are mandatory):**
1. Check existing labels: `gh label list --repo TerraSurya/plugin-agent --limit 100`.
2. Create the issue with existing labels only and a matching open milestone:
   ```bash
   gh issue create --repo TerraSurya/plugin-agent \
     --title "<title>" --body "<body>" \
     --milestone "<open-milestone-title>" \
     --label "<existing-label>"
   ```
3. Immediately set the native Issue Type (`Bug`, `Feature`, or `Task`):
   ```bash
   gh api repos/TerraSurya/plugin-agent/issues/<N> -X PATCH -f type=<Bug|Feature|Task>
   ```
4. Set Account Issue Fields `Priority` (`IFSS_kgDOAxan4A`) and `Effort` (`IFSS_kgDOAxan4Q`) via GraphQL `setIssueFieldValue`:
   ```bash
   gh api graphql -f query='mutation { setIssueFieldValue(input: { issueId: "<ISSUE_NODE_ID>", issueFields: [ { fieldId: "IFSS_kgDOAxan4A", singleSelectOptionId: "<PRIORITY_OPT_ID>" }, { fieldId: "IFSS_kgDOAxan4Q", singleSelectOptionId: "<EFFORT_OPT_ID>" } ] }) { issue { number } } }'
   ```
   Do not duplicate `Priority` or `Effort` as labels or Project-only fields.
5. Add the issue to Project #1 (`PVT_kwHOEGj8e84Bw0N7`) with `addProjectV2ItemById`, then set `Status`, `Module`, `Target Release`, and **`Order`** (`PVTF_lAHOEGj8e84Bw0N7zhuu_rA`, numeric: Charter = `5`, work items in steps of `10`, e.g. `10, 20, 30`; use `900+` for deferred/no-milestone backlog) via `updateProjectV2ItemFieldValue`.
6. When the issue depends on another issue, wire native **`blockedBy`** via GraphQL `addBlockedBy(input: { issueId: "<ISSUE_NODE_ID>", blockingIssueId: "<BLOCKING_ISSUE_NODE_ID>" })` instead of prose-only notes.

**Open a new Milestone (always create a Milestone Charter Issue):**
1. Create the Milestone (`vX.Y.Z - <Short Title>`).
2. Immediately create one `Task` Charter Issue titled `[Milestone] vX.Y.Z Charter & Release Gate` (using `.github/ISSUE_TEMPLATE/milestone-charter.yml` structure) with all 6 mandatory metadata items (`Order: 5`, `Module: Tooling`, labels `documentation` and `needs-verification`, `Target Release: vX.Y.Z`).
3. Record all linked Discussions, scoped Issues, non-issue deliverables, version sync steps, and `[Human Verification]` checkboxes inside the Charter.

**Create a Discussion (RFCs, ideas, Q&A, polls, announcements, showcase):**
1. Pick the category matching the topic using the Section 3 Discussion Categories table (never default blindly to `Ideas`).
2. Create via GraphQL `createDiscussion` using `repositoryId: "R_kgDOWTa3Mg"` and the matching verified category ID.
3. Attach existing repo labels via GraphQL `addLabelsToLabelable` (do not put ad-hoc tags in titles or invent new categories).

**Close / Resolve a Discussion (requires explicit owner approval):**
1. Post a brief English resolution comment linking the shipped PRs, tracked Issues, or superseding/canonical Discussion.
2. When closing as `RESOLVED`, remove stale triage labels (`needs-decision`, `needs-design`) via GraphQL `removeLabelsFromLabelable`. For `Q&A` threads, mark the accepted reply as answer when applicable.
3. Close via GraphQL `closeDiscussion` using a `DiscussionCloseReason` (`RESOLVED`, `OUTDATED`, or `DUPLICATE`):
   ```bash
   gh api graphql -f query='mutation($id: ID!, $reason: DiscussionCloseReason!) {
     closeDiscussion(input: { discussionId: $id, reason: $reason }) {
       discussion { number closed stateReason }
     }
   }' -f id='<DISCUSSION_NODE_ID>' -f reason='<RESOLVED|OUTDATED|DUPLICATE>'
   ```

### Mode C — Convert Issue ↔ Discussion
*Discussions are enabled on this repo. Ask owner confirmation before closing the original Issue.*

- **Issue → Discussion:**
  1. Create a Discussion (Mode B) in the fitting category (`Ideas`, `General`, or `Q&A`) summarizing the Issue and linking `#<N>`.
  2. Attach existing repo labels via `addLabelsToLabelable`.
  3. Comment on Issue `#<N>` with the Discussion URL.
  4. Only after owner approval, close the Issue as not planned:
     `gh issue close <N> --repo TerraSurya/plugin-agent --reason "not planned"`
- **Discussion → Issue:**
  1. Create Issue `#<N>` with all mandatory Mode B metadata (Type, `Priority`, `Effort`, Milestone, existing labels, Project #1 card), linking the Discussion URL in its body.
  2. Post a comment on the Discussion linking `#<N>`:
     - If **all** open questions in the Discussion are settled and tracked in Issues/PRs, remove stale `needs-decision` / `needs-design` labels via `removeLabelsFromLabelable` and ask owner confirmation to close the Discussion as `RESOLVED`.
     - If follow-up phases remain undecided (e.g. a multi-phase RFC), keep `needs-decision` and leave the Discussion open while linking the promoted Phase 1 Issues.

### Mode D — Execute / Continue Work
*Local code/doc changes on a dedicated branch + CI-aligned verification + PR. Stop before merge.*

1. Check `git status -sb`. Confirm branch is off up-to-date `main` (never commit/push directly to `main`):
   ```bash
   git checkout main && git pull --ff-only origin main
   git checkout -b <feat|fix|chore|docs|refactor|design>/<short-slug>
   ```
2. Implement only the requested scope. Respect subfolder rules under `antigravity/`, `claude-code/`, `codex/`, `opencode/`, and `.agents/plugins/meta-builder/rules/`.
3. Run the relevant checks matching `.github/workflows/ci.yml`:
   - **Rust (`crates/`):**
     ```bash
     cargo fmt --all -- --check
     cargo clippy --workspace --all-targets --locked -- -D warnings
     cargo test --workspace --locked
     ```
   - **Builders & canonical plugins (`plugins/`, `tools/`, `.agents/plugins/meta-builder/`):**
     ```bash
     python3 -m unittest discover -s tests -v
     python3 tools/plugin_builder.py catalog --verify
     python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict
     ```
   - **Native plugins when touched:**
     - `zotero-cite`: `python3 -m unittest discover -s antigravity/zotero-cite/tests -v` and `python3 antigravity/.agents/plugins/agy-builder/scripts/validate_plugin.py antigravity/zotero-cite --strict --no-cli`
     - `orchestra-platform`: `uv --directory antigravity/orchestra-platform run --locked python -m pytest -vv -m 'not live_cli' --durations=15`
4. Commit with conventional prefix (`feat(...)`, `fix(...)`, `chore:`, `docs:`, `refactor:`) and push (`git push -u origin <branch>`).
5. Open a Pull Request targeting `main` using the PR template and required metadata (no duplicate PR cards in Project #1 when linked via `Closes #<N>`):
   ```bash
   gh pr create --repo TerraSurya/plugin-agent --base main \
     --milestone "<open-milestone-title>" \
     --label "<existing-label>" \
     --assignee "@me" \
     --template PULL_REQUEST_TEMPLATE.md
   ```
6. Watch CI: `gh pr checks <PR> --repo TerraSurya/plugin-agent --watch`.
7. **Stop and ask the owner** before running `gh pr merge --merge` (canonical merge-commit strategy; branch deletion optional) or tagging/releasing.

**Release-Prep PR flow (once per Milestone release, after 5-Point Audit passes):**
- Branch `chore/release-vX.Y.Z` off `main`, update `[workspace.package] version` in `Cargo.toml` to `X.Y.Z` and release notes, commit `chore(release): prepare vX.Y.Z`, open PR (`Refs #<charter>` — do **not** `Closes` the Charter), and stop for owner approval before merge + annotated tag `vX.Y.Z`.
- Never embed version numbers in regular feature/fix commit messages or PR titles; reserve patch (`z`) strictly for batched bugfix Milestones (never per PR).

*Local-only variant:* If the user explicitly requests local-only work, stay on a local branch (or local edits) and run zero `git push` or `gh` write commands.

### Mode E — Pause / Defer / Handoff
*Preserve clean state and transfer context across sessions/agents/devices.*

1. Apply existing triage labels as appropriate (`deferred`, `needs-decision`, or `needs-verification`). Never create new labels unilaterally.
2. Update Project #1 `Status` only if accurate (`Todo` / `In Progress` / `Done`).
3. Leave the working tree clean or explicitly record the active branch name, HEAD commit SHA, and uncommitted files.
4. Post a concise handoff comment on the Issue or Discussion containing: completed items, current branch/SHA, verification status, open decisions/blockers, and exact next command.

## 3. Verified GitHub Constants & Policies

- **Repository ID:** `R_kgDOWTa3Mg`
- **Project #1 (`Plugin Agent Development`):** `PVT_kwHOEGj8e84Bw0N7`
  - `Status` (`PVTSSF_lAHOEGj8e84Bw0N7zhuu_nk`): `Todo` (`a85b718b`), `In Progress` (`0bbd9ae5`), `Needs Verification` (`b6929afb`), `Done` (`a8f82b47`)
  - `Module` (`PVTSSF_lAHOEGj8e84Bw0N7zhuu_s0`): `Core`, `Cockpit UI`, `ECC Adapter`, `Skill Injector`, `Token Optimizer`, `MCP Gateway`, `Platform Sync`, `Antigravity`, `Claude Code`, `Codex`, `OpenCode`, `Plugins`, `Documentation`, `Tooling`
  - `Order` (number): `PVTF_lAHOEGj8e84Bw0N7zhuu_rA` — Charter = `5`; sequence within a milestone in steps of `10` (`10, 20, 30, ...`; `900+` for deferred/backlog)
  - `Target Release` (text): `PVTF_lAHOEGj8e84Bw0N7zhuu_tk`
  - **Safe field-option update rule:** When calling GraphQL `updateProjectV2Field`, always include the existing `id` of every retained option so GitHub does not regenerate option IDs or clear card statuses.
- **Account Issue Fields (shared across `TerraSurya`):**
  - `Priority` (`IFSS_kgDOAxan4A`): `Critical` (`IFSSO_kgDOBWiv7w`), `High` (`IFSSO_kgDOBWiv8A`), `Medium` (`IFSSO_kgDOBWiv8Q`), `Low` (`IFSSO_kgDOBWiv8g`)
  - `Effort` (`IFSS_kgDOAxan4Q`): `XS` (`IFSSO_kgDOBWiv8w`), `S` (`IFSSO_kgDOBWiv9A`), `M` (`IFSSO_kgDOBWiv9Q`), `L` (`IFSSO_kgDOBWiv9g`), `XL` (`IFSSO_kgDOBWiv9w`)
- **Discussion Categories (choose the best fit; do not default all topics to `Ideas`):**
  - `Announcements` (`DIC_kwDOWTa3Ms4DOIJy`) — Releases, major milestones, breaking-change notices, repo-wide updates.
  - `General` (`DIC_kwDOWTa3Ms4DOIJz`) — Open-ended discussions, workflow/process coordination, cross-cutting topics.
  - `Ideas` (`DIC_kwDOWTa3Ms4DOIJ1`) — Feature proposals, architecture RFCs, design explorations.
  - `Polls` (`DIC_kwDOWTa3Ms4DOIJ3`) — Votes between concrete design or priority options.
  - `Q&A` (`DIC_kwDOWTa3Ms4DOIJ0`) — Technical or usage questions expecting a single accepted answer.
  - `Show and tell` (`DIC_kwDOWTa3Ms4DOIJ2`) — Plugin demos, `pa-cockpit` UI showcases, and experiments.
- **Discussion Close Reasons (`DiscussionCloseReason`):** `RESOLVED` (locked decisions shipped or fully promoted to Issues), `OUTDATED` (superseded/obsolete), `DUPLICATE` (covered by another Discussion).
- **Milestones (re-verify via Mode A):** Open: `#3 v0.2.0` (`Pending Human Verification`, Charter `#118`), `#4 v0.3.0` (Charter `#119`), `#7 v0.4.0` (Charter `#120`). Closed: `#1 v0.0.1`, `#2 v0.1.0`, `#5 v0.1.1`, `#6 v0.1.2`.
- **SemVer (`x.y.z`) Policy:** `x` = breaking public contracts or `1.0.0` graduation; `y` = backwards-compatible Feature Milestone; `z` = batched Patch Milestone (never per PR). `Cargo.toml` `[workspace.package] version` is synced once per Milestone release via a Release-Prep PR and checked on tag pushes by `tools/check-release-ref.sh`.
- **Verified Labels (29 — existing labels only):** `accessibility`, `bug`, `documentation`, `duplicate`, `enhancement`, `good first issue`, `help wanted`, `invalid`, `question`, `wontfix`, `dependencies`, `github_actions`, `javascript`, `architecture`, `agent-ready`, `needs-decision`, `needs-design`, `needs-reproduction`, `needs-verification`, `deferred`, `experimental`, `breaking-change`, `regression`, `technical-debt`, `performance`, `security`, `ui`, `ux`, `rfc`.
- **Label Policy:** Never run `gh label create` unilaterally. If a label is missing, attach the closest existing label and propose `name`, `description`, `color`, and rationale to the owner first.

## 4. Safety Guardrails

- **Public repo privacy:** Never commit or post secrets, tokens, personal emails, private desktop screenshots, or machine-local home paths.
- **Protected `main`:** Never commit/push directly to `main` or force-push any branch.
- **Explicit owner approval required for:** `gh pr merge --merge`, git tags, GitHub Releases, closing issues as `not_planned`, closing `needs-verification` Issues or removing `needs-verification`, checking `[Human Verification]` Charter boxes, closing Milestones or Discussions (`closeDiscussion`), `gh label create`, and destructive host/repo operations.
- **PR metadata rule:** Always use `--milestone`, existing `--label`, `--assignee "@me"`, and `PULL_REQUEST_TEMPLATE.md`; link issues via `Closes #<N>` without adding duplicate PR cards to Project #1.
