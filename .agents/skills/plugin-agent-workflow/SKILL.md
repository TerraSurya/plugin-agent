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
  - `plugins/` → `dist/plugins/` — Core authoring package built with `pa build`. Keep application changes in [plugin-agent-catalog](https://github.com/TerraSurya/plugin-agent-catalog) and use `tests/fixtures/catalog/` for self-contained core tests. See [catalog migration](../../../docs/application-catalog.md).
  - `platforms/` — Native builders and workspace configuration. [Zotero Cite](https://github.com/TerraSurya/zotero-cite) and [Orchestra Platform](https://github.com/TerraSurya/orchestra-platform) own their application sources.
  - `docs/` — Active docs indexed in `docs/README.md` (`docs/design/plugin-agent.figcraft`, `docs/releases.md`, `docs/upstream-maintenance.md`, `docs/plugin-devkit.md`, `docs/application-catalog.md`, `docs/plugin-placement.md`, `docs/plugin-inventory.md`, `docs/global-plugin-verification.md`). Keep historical notes untouched unless asked.
  - `.agents/` — Workspace-scoped plugins and skills only. Do not create global symlinks or modify unrelated repos.
- **Before creating or importing plugins:** Apply the [placement guide](../../../docs/plugin-placement.md) even on the fast path. Record the owner, stable ID and MCP keys, source repository, upstream pin and rights, target hosts and an acceptance test in the issue or local plan. Check for an existing source first. Keep private work local. For a split, verify the owning project first, then pin its revision in the catalog and compare discovery before retiring old paths. Keep linked PRs on one tracking issue.
- **Root rule symlinks:** Root `AGENTS.md` is canonical; `GEMINI.md` and `CLAUDE.md` symlink to `AGENTS.md`. Do not break them.
- **Language policy:** Write all commits, Issues, PRs, Discussions, docs, and handoff notes in clear, concise English. For interactive chat discussions with the human, reply in the language the human uses (e.g., Indonesian, Japanese, English).

## 2. Strict 5-Mode Router & Next-Issue Rule

Identify the exact mode from the user's request. Never silently cross from a read-only or record-only mode into code edits, commits, or PRs.

### Milestone-Centric Work Selection & Audit Gate *(when user says "continue", "lanjut", or "next issue")*
Never pick an arbitrary `Todo` issue and never assume a Milestone is finished just because `open_issues == 0`. Always route deterministically:

1. **Fetch full state (Mode A):** Read open Milestones, Charter Issues (`[Milestone] v* Charter`), open Issues (with `blockedBy`, `issueFieldValues`, `labels`, `milestone`), open Discussions, and Project #1 `Status` + `Order`.
2. **Global Human Verification Banner (mandatory):** List open Issues with outstanding human checks across all Milestones under **`Pending Human Verification (N items)`**. Compare labels with checklists, flag discrepancies and list **Needs Owner Decision** separately. Count each Issue once per applicable list.
3. **Active Milestone gate:** When multiple releases are open, check the owner's sequential vs. cumulative choice. Record it in the affected Charters only in an authorized write mode. For a cumulative release, list included scopes and the target tag, keep every approval and unresolved check separate, and skip historical tags. Restrict active execution to the **lowest semver `OPEN` Milestone** that is not solely held open by explicitly owner-deferred checks or release decisions (never skip ahead silently). Exclude Milestone Charter Issues (`[Milestone] ... Charter`) from regular coding execution.
4. **Milestone Intent Orientation:** Before choosing or resuming any issue, read the active Charter’s **Milestone Goal & Intent**, linked decisions and accepted scope. For older Charters use the scope summary and approved decisions. State the user outcome, observable success criteria, exclusions and affected surfaces. Explain which outcome the candidate advances. Record ambiguity as an owner decision if it changes scope. Do not infer approval from issue order.
5. **Readiness gate:** Keep only non-Charter issues whose Project #1 `Status` is `In Progress` (resume first) or `Todo`, with **zero `OPEN` issues in `blockedBy`**, and **without** `deferred`, `needs-decision`, or `needs-verification` labels.
6. **Sequence & tie-breakers:** Sort remaining candidates by:
   1. Project #1 `Order` ascending (nulls last; Charter = `5`, work items in steps of `10`: `10, 20, 30, ...`)
   2. Account Issue Field `Priority` (`Critical` > `High` > `Medium` > `Low`)
   3. Account Issue Field `Effort` (`XS` < `S` < `M` < `L` < `XL`)
   4. Issue number ascending
7. **Audit trigger:** Run the audit below when no eligible work remains, after the last implementation PR merges, and before proposing Release-Prep or moving to another milestone. A blocked queue calls for an interim report. It does not prove completion. Repeat the audit on the merged revision after fixes.

### 6-Point Milestone Intent, Gap & Release Audit

Identify the Charter, milestone, audit stage and exact `main` SHA. For cumulative releases, cover each included Charter separately. Inspect the merged tree for that SHA. Report missing access or stale evidence as a gap. A branch preview cannot establish completion on `main`.

1. **Goal and scope.** Restate the intended user outcome and boundaries. Map each success criterion to a merged PR, an approved decision or an explicit owner deferral. Identify any outcome without implementation evidence, even if every tracked issue is closed.
2. **Linked Discussions.** Read the decisions and remaining questions. Trace each in-scope commitment to its issue or Charter deliverable. Flag unresolved `needs-decision` and `needs-design` blockers and distinguish later milestones.
3. **Post-Implementation Goal-Alignment & Cross-Surface Gap Audit.** Follow the procedure below for each outcome. Compare what a user can actually do with the promised behavior. Include regressions, missing workflows and contradictions that have no issue yet.
4. **Non-issue deliverables and release checks.** Reconcile English active docs and release notes, approved carry-overs, artifact scope against `docs/releases.md`, verified 40-character Action pins, and green `Plugin checks` on the audited SHA. Record the owner’s sequential or cumulative scope. During readiness review, list release-only tasks as pending. Before tagging, verify the target version in `Cargo.toml` and every workspace entry in `Cargo.lock`, successful `Plugin release` preview on current `main`, matching `headSha`, `origin/main` and `COMMIT_SHA`, artifact contents and `SHA256SUMS`.
5. **Verification.** Match technical evidence and human acceptance to the affected revision. List remaining checks, who can complete them, and explicit owner waivers or carry-overs separately. Include the global verification banner and separate owner decisions.
6. **Owner sign-off.** Report all six results and the next permitted action. Use **Gaps Found** for missing evidence, unresolved scope or required fixes, **Pending Human Verification** for outstanding human checks alone, **Ready for Release-Prep** when the implementation and triage checks pass, or **Ready to Release** after the release checks pass. Report pending owner decisions separately. A verdict grants no permission to merge, tag, publish, close or advance.

#### Cross-surface evidence and gap triage

Trace a representative user journey and a failure or boundary case through `pa-core` rules and state, `pa-adapters` host capabilities, `pa-cli` commands and output, `pa-cockpit` controls and feedback, `docs/design/` FigCraft frames and tokens, and `docs/` instructions. For each surface cite a file, command, test or observed interaction at the audited SHA. Explain any inapplicable surface. Check intentional capability differences against the agreed scope. For example, a read-only host should expose inventory consistently without offering unsupported writes.

Record the expected result, reproduction steps, observed result and evidence. Follow the verification rules below for real UI checks. Include the following table even when the issue list is empty. If no gaps are found, state which cases passed and identify any untested behavior separately.

| Outcome and affected surfaces | Expected vs observed, impact | Reproduction and evidence | Proposed triage | Owner decision and tracking link |
| --- | --- | --- | --- | --- |
| <goal> | <difference> | <SHA, steps, result> | In-Milestone Must-Fix or Suggested Deferral | <pending or decision, issue or Charter item> |

- Propose **In-Milestone Must-Fix** for a broken commitment or regression. Propose **Suggested Deferral** for work outside the agreed outcome and explain the impact of waiting. Only the owner decides disposition. Preserve pending items until explicitly resolved.
- **Mode A** returns the report and table in chat only. No edits, GitHub writes, `git fetch` or workflow dispatches. A dry run cannot satisfy the Charter posting requirement.
- **Authorized Mode D** posts the final report and table on the Charter after the last implementation merge, before proposing Release-Prep or advancement. Link each finding to an existing or authorized new issue or Charter item. Record the owner’s triage and follow-up for each deferral. Recheck fixes on merged `main` and refresh the report if the audited revision or scope changes. Do not start Release-Prep or advance while any must-fix, untriaged finding or required approval remains open.

### Evidence and sign-off

In Modes D and E, inspect the acceptance criteria and existing evidence before changing GitHub. In Mode A, report only. Split mixed criteria into separate checklist lines. Use the following categories in Issues and Charters with existing labels and Project #1 options.

| Category | What to record | GitHub action |
| --- | --- | --- |
| **Agent Verified** | `[x] [Agent Verified]` for each objective check actually passed, with evidence below or linked. | Update the matching technical checklist. Keep incomplete work `Todo` or `In Progress`. |
| **Needs Human Verification** | `[ ] [Human Verification]` with exact remaining steps, expected result and reason an agent cannot complete them (access, device, judgment or required human attestation). | Keep open with `needs-verification` and `Needs Verification` when blocked on a person. |
| **Needs Owner Decision** | `[ ] [Owner Decision]` with the specific pending choice or approval. | Keep open with `needs-decision` while awaiting a decision. Use `In Progress` for active work or `Todo` for queued work. |

1. **Exercise the actual behavior.** Use an isolated profile and test files when possible. For a GUI check, open the app, perform the action and inspect the result. A direct MCP call cannot establish automatic chat routing. A screenshot can show a rendered state but cannot prove smooth interaction.
2. **Record evidence.** Include the commit or build, relevant app versions, inputs and steps, expected and observed results, a sanitized log excerpt, artifact summary or run link, and remaining gaps. Keep private screenshots local. Recheck affected behavior after changes. Failed checks need follow-up work. Untested checks stay unchecked.
3. **Reconcile legacy checklists.** Update technical non-issue deliverables when the evidence matches the applicable commit. Keep them separate from issue completion and owner-only approvals. Move proven technical portions of old manual items to separate `[Agent Verified]` lines. Preserve every unresolved requirement. Never claim human sign-off. Only mark `[Human Verification]` or `[Owner Decision]` complete with explicit owner confirmation. A waiver or carry-over is a decision, never a pass. List carried checks under **Pending Human Verification** in release notes and keep them tracked in an open Issue or Charter.
4. **Update tracking.** Apply both labels if both blockers exist, with `Needs Verification` taking precedence. Remove a stale blocker label only when no corresponding blocker remains. Future tests on unimplemented features do not block current development. Preserve unrelated metadata and read back the Issue, Charter and board status.
5. **Complete only eligible Issues.** For a non-Charter Issue, close as completed and set `Done` only when all acceptance criteria have evidence, applicable changes are merged, CI passes and no human or owner gate remains. Use `Closes #<N>` only when merge will satisfy these conditions. Otherwise use `Refs #<N>`, including for Charters and checks that must run after merge. Release approval and Charter closure always require the owner.

### Mode A — Read-Only Status / Audit / Discussion
*Zero local edits. Zero GitHub writes. Always surface Milestone Charter progress and a top-level `Pending Human Verification (N items)` banner.*
Compare the local tracking ref with the live remote SHA. Report stale refs without fetching in Mode A. Read each open Issue body and any linked evidence needed to classify it. Paginate all lists to include older items.

```bash
git status -sb
git rev-parse origin/main
gh api repos/TerraSurya/plugin-agent/commits/main --jq .sha
gh run list --workflow ci.yml --branch main --event push --json databaseId,headSha,conclusion,url
gh run list --workflow release.yml --branch main --event workflow_dispatch --json databaseId,headSha,conclusion,url
gh issue list --repo TerraSurya/plugin-agent --state open
gh pr list --repo TerraSurya/plugin-agent
gh api repos/TerraSurya/plugin-agent/milestones?state=all --jq '.[] | {number, title, state, open_issues, closed_issues}'
gh api graphql -f query='{ repository(owner:"TerraSurya", name:"plugin-agent") { issues(first:50, states:[OPEN]) { nodes { number title body milestone { title } labels(first:10) { nodes { name } } blockedBy(first:10) { nodes { number state } } issueFieldValues(first:10) { nodes { ... on IssueFieldSingleSelectValue { field { ... on IssueFieldSingleSelect { name } } name } } } } } discussions(first:20) { nodes { number title closed stateReason category { name } labels(first:10) { nodes { name } } comments { totalCount } } } } }'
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
2. Immediately create one `Task` Charter Issue titled `[Milestone] vX.Y.Z Charter & Release Gate` (using `.github/ISSUE_TEMPLATE/milestone-charter.yml` structure) with all 6 mandatory metadata items (`Order: 5`, `Module: Tooling`, label `documentation`, `Target Release: vX.Y.Z`).
3. Record the Milestone Goal & Intent, observable outcomes, exclusions, linked Discussions, scoped Issues, non-issue deliverables, version sync steps, and separate technical, human and owner checks. Apply blocker labels only for current blockers.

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

1. Apply Milestone Intent Orientation even for a specific issue. Check `git status -sb`. Confirm branch is off up-to-date `main` (never commit/push directly to `main`):
   ```bash
   git checkout main && git pull --ff-only origin main
   git checkout -b <feat|fix|chore|docs|refactor|design>/<short-slug>
   ```
2. Implement only the requested scope. Respect subfolder rules under `platforms/antigravity/`, `platforms/claude-code/`, `platforms/codex/`, `platforms/opencode/`, and `.agents/rules/meta-builder.md`.
3. Run the relevant checks matching `.github/workflows/ci.yml`:
   - **Workspace and release guards:** Verify `CLAUDE.md` and `GEMINI.md` point to `AGENTS.md` and run `bash -n` on each shell script via the shared CI helper. Check full Action pins and workspace crate coverage offline.
     ```bash
     bash tools/check-workspace.sh
     python3 tools/check-design.py
     python3 -m unittest discover -s tests -p test_release.py -v
     ```
   - **Rust (`crates/`):**
     ```bash
     cargo fmt --all -- --check
     cargo fetch --locked --target x86_64-unknown-linux-gnu
     python3 tools/linux-notices.py "$(mktemp -d)"
     cargo clippy --workspace --all-targets --locked -- -D warnings
     cargo test --workspace --locked
     ```
   - **Builders & canonical plugins (`plugins/`, `tools/`, `.agents/plugins/meta-builder/`):**
     ```bash
     cargo build --locked -p pa-cli
     export PATH="$PWD/target/debug:$PATH"
     python3 -m unittest discover -s tests -v
     pa spec validate
     pa validate-contract --all
     pa audit-builders --strict
     pa catalog --verify
     pa build-all --output-root "$(mktemp -d)/plugin-packages"
     python3 tools/check-core-packages.py "<plugin-packages-dir>"
     ```
   - **Native plugins when touched:**
     - [Zotero Cite](https://github.com/TerraSurya/zotero-cite#check-and-install) — In its checkout, run `python3 -m unittest discover -s tests -v` and strictly validate the exported plugin.
     - [Orchestra Platform](https://github.com/TerraSurya/orchestra-platform#quick-start) — In its checkout, run `uv run --locked ruff check .` and `uv run --locked python -m pytest -q -m 'not live_cli'`. Render before validating. Use isolated data for both projects.
4. Commit with conventional prefix (`feat(...)`, `fix(...)`, `chore:`, `docs:`, `refactor:`) and push (`git push -u origin <branch>`).
5. Complete the PR template’s Cross-Surface Parity Check with the intended outcome, evidence and justified exclusions. Open a Pull Request targeting `main` with the required metadata (use `Refs` for pending gates, avoid duplicate PR cards in Project #1):
   ```bash
   gh pr create --repo TerraSurya/plugin-agent --base main \
     --milestone "<open-milestone-title>" \
     --label "<existing-label>" \
     --assignee "@me" \
     --template PULL_REQUEST_TEMPLATE.md
   ```
6. Watch CI: `gh pr checks <PR> --repo TerraSurya/plugin-agent --watch`.
7. **Stop and ask the owner** before running `gh pr merge --merge` or tagging/releasing. After an authorized merge, verify current `main` and its CI. If this completes implementation or leaves no eligible work, run the 6-Point Milestone Intent, Gap & Release Audit above.

**Release-Prep PR flow**
1. Check each included Charter for the 6-Point Milestone Intent, Gap & Release Audit on current `main`, posted gap table, explicit owner triage and verified fixes. After owner approval of readiness and scope, branch `chore/release-vX.Y.Z` from current `main`. Update `[workspace.package] version` to `X.Y.Z`, run `cargo update --workspace`, review `Cargo.lock` and run `cargo test --workspace --locked`. Include release notes covering each included milestone and approved carry-overs.
2. Commit `chore(release): prepare vX.Y.Z`. Open a PR with `Refs` for each Charter, wait for `builders`, `rust` and all triggered packaging jobs and stop for merge approval.
3. After an approved same-repository release-prep merge, `release-preview.yml` automatically requests one `workflow_dispatch` on `main`. Do not double-dispatch. Other dispatches, retries and changes to live rulesets require explicit owner approval.
4. Follow [the release guide](../../../docs/releases.md) to match the merge SHA, current `origin/main`, CI and preview `headSha` and downloaded `COMMIT_SHA`. Verify checksums and the intended assets. Stop on drift, missing evidence or failure. Record the run link, repeat the audit and wait for separate approval before tagging, publication or closure.

- Never embed version numbers in regular feature/fix commit messages or PR titles; reserve patch (`z`) strictly for batched bugfix Milestones (never per PR).

*Local-only variant:* If the user explicitly requests local-only work, stay on a local branch (or local edits) and run zero `git push` or `gh` write commands.

### Mode E — Pause / Defer / Handoff
*Preserve clean state and transfer context across sessions/agents/devices.*

1. Apply existing triage labels as appropriate (`deferred`, `needs-decision`, or `needs-verification`). Never create new labels unilaterally.
2. Update Project #1 `Status` only if accurate (`Todo` / `In Progress` / `Needs Verification` / `Done`) under the evidence rules above.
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
- **Milestones:** Read current open Milestones, Charters and blockers in Mode A before choosing work. Historical release milestones are closed on GitHub; check live state before routing or preparing a release.

- **SemVer (`x.y.z`) Policy:** `x` = breaking public contracts or `1.0.0` graduation; `y` = backwards-compatible Feature Milestone; `z` = batched Patch Milestone (never per PR). `Cargo.toml` `[workspace.package] version` is synced once per Milestone release via a Release-Prep PR and checked on tag pushes by `tools/check-release-ref.sh`.
- **Verified Labels (29 — existing labels only):** `accessibility`, `bug`, `documentation`, `duplicate`, `enhancement`, `good first issue`, `help wanted`, `invalid`, `question`, `wontfix`, `dependencies`, `github_actions`, `javascript`, `architecture`, `agent-ready`, `needs-decision`, `needs-design`, `needs-reproduction`, `needs-verification`, `deferred`, `experimental`, `breaking-change`, `regression`, `technical-debt`, `performance`, `security`, `ui`, `ux`, `rfc`.
- **Label Policy:** Never run `gh label create` unilaterally. If a label is missing, attach the closest existing label and propose `name`, `description`, `color`, and rationale to the owner first.

## 4. Safety Guardrails

- **Public repo privacy:** Never commit or post secrets, tokens, personal emails, private desktop screenshots, or machine-local home paths.
- **Protected `main`:** Never commit/push directly to `main` or force-push any branch.
- **Explicit owner approval required for:** `gh pr merge --merge`, git tags, GitHub Releases, closing issues as `not_planned`, waiving or carrying over human checks, clearing owner gates, closing Charters, Milestones or Discussions (`closeDiscussion`), `gh label create`, and destructive host/repo operations.
- **PR metadata rule:** Always use `--milestone`, existing `--label`, `--assignee "@me"`, and `PULL_REQUEST_TEMPLATE.md`; follow the `Closes` / `Refs` rules above and avoid duplicate PR cards in Project #1.
