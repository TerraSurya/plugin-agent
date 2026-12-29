# Prompt Templates — `plugin-agent-workflow`

Copy-paste starter prompts mapped to the strict 5-mode router in [../SKILL.md](../SKILL.md). Each entry lists a short prompt, a parameterized variant, and the exact GitHub side effects.

---

## 1. Continue Active Work / Next Milestone Item (Mode D)

- **Short:** `Continue the next open item in Milestone <milestone>.`
- **Parameterized:**
  > Use `plugin-agent-workflow` Mode D. Read the Charter goal, success criteria, exclusions and decisions before selecting work. Sync with `main`, display the `Pending Human Verification` banner, record the release strategy when milestones overlap, skip Charter Issues, and pick the next ready open Issue in `<milestone>` (excluding `deferred`, `needs-decision`, and `needs-verification`). Explain how the issue advances the goal. If none is ready, run the 6-Point Milestone Intent, Gap & Release Audit. Report blockers and post the report and gap table on the Charter once implementation is merged. Otherwise create a `<type>/<slug>` branch, implement, check root symlinks, shell syntax, full Action pins and relevant CI jobs, reconcile technical Charter deliverables, complete the Cross-Surface Parity Check, push, and open a PR with required metadata (`Closes #<N>` only if merge completes the Issue, otherwise `Refs #<N>`, matching `--milestone`, no version number in feature title). Watch CI and stop before merging (`--merge`).
- **GitHub side effects:** Reads planning state, updates technical evidence, pushes a branch and opens a PR linked to `#<N>` (no duplicate PR card). Does **not** merge, tag, or release.

## 2. Work on a Specific Issue `#<N>` (Mode D)

- **Short:** `Work on #<N>.`
- **Parameterized:**
  > Use `plugin-agent-workflow` Mode D for Issue `#<N>`. Start with Milestone Intent Orientation. Map its acceptance criteria to the Charter goal and linked decisions, then check readiness and dependencies. Move the issue to `In Progress` on Project #1. Create a branch off `main`, implement and verify against `.github/workflows/ci.yml` including the workspace guard, release tests and `pa validate-contract --all`, record the Cross-Surface Parity Check and only proven technical checklist items, push, open a PR (`Closes #<N>` only if merge completes the Issue, otherwise `Refs #<N>`), and wait for green CI and explicit approval before merging (`--merge`).
- **GitHub side effects:** Reads the issue, updates technical evidence, pushes a branch, opens a PR and updates Project #1 `Status` to `In Progress`. Does **not** merge.

## 3. Local-Only Work (Mode D — Local Only)

- **Short:** `Implement <change> locally only. Do not push or touch GitHub.`
- **Parameterized:**
  > Use `plugin-agent-workflow` Mode D (local-only variant). Work on branch `<type>/<slug>` off `main`, implement `<scope>`, run `<tests/checks>`, and summarize `git diff --stat`. Do **not** run `git push`, `gh pr create`, or any GitHub mutation.
- **GitHub side effects:** **None.**

## 4. Read-Only Status / Audit (Mode A)

- **Short:** `Check status.`
- **Parameterized:**
  > Use `plugin-agent-workflow` Mode A (read-only). Report a top-level `Pending Human Verification (N items)` banner across all Milestones, separate owner decisions, current local branch/`git status -sb`, open PRs with CI status, open Milestones and Charter Issue progress, Project #1 `Status` summary, and open Discussions (distinguishing active `needs-decision` threads from settled RFCs ready to close as `RESOLVED`). Make zero edits and zero GitHub writes.
- **GitHub side effects:** **None.**

## 5. Run the 6-Point Milestone Intent, Gap & Release Audit (Mode A)

- **Short:** `Audit Milestone <vX.Y.Z>.`
- **Parameterized:**
  > Use `plugin-agent-workflow` Mode A for the 6-Point Milestone Intent, Gap & Release Audit of `<vX.Y.Z>` at current main. Report (1) goal and scope, (2) linked decisions, (3) a user journey and boundary case across core, adapters, CLI, Cockpit, FigCraft and docs, (4) non-issue deliverables and release checks, (5) technical and human evidence, and (6) stage, verdict and required owner sign-off. Include the verification banner and a gap table with reproduction, impact, proposed In-Milestone Must-Fix or Suggested Deferral, and pending decisions. Return it in chat only. Make no edits or GitHub writes and do not run `git fetch`.
- **GitHub side effects:** **None.**

### After an authorized merge (Mode D)

> Verify the merged revision and main CI for `#<PR>`. When no work is ready, report any open blockers. After the last implementation merge, run the 6-Point Milestone Intent, Gap & Release Audit and post the report and gap table to Charter `#<C>`. Ask the owner to triage findings. Verify fixes on main and refresh the report before proposing Release-Prep or another milestone. Stop before preparing a release.

- **GitHub side effects:** Updates the authorized Charter with evidence. Does not approve deferrals or start a release.

## 6. Verification and Sign-Off (Mode D / E)

- **Agent verification:**
  > Test #<N> directly, opening the app where possible. Update the Issue, Charter and Project #1 using evidence for each Agent Verified check. Separate Needs Human Verification from Needs Owner Decision. Leave any unresolved requirements open.

- **Sign-Off (after owner manually tests):**
  > I manually verified `#<N>` (`<evidence summary>`). Record my confirmation. If all completion conditions are met, update `#<N>` to remove `needs-verification`, set Project #1 `Status` to `Done`, check off its `[Human Verification]` box in Milestone Charter `#<C>`, and close `#<N>`.
- **Carry-Over (proceed while keeping manual check tracked):**
  > Keep `#<N>` open in `Needs Verification` (`needs-verification` label untouched), record the pending carry-over note on Milestone Charter `#<C>` (and draft release notes if releasing), and proceed to the next ready Milestone.
- **GitHub side effects:** Records evidence and reconciles labels and status. Human sign-off, carry-over and owner decisions require explicit confirmation.

## 7. Record a Discussion or Open a New Milestone Charter (Mode B)

- **Discussion:**
  > Use `plugin-agent-workflow` Mode B. Create a GitHub Discussion in category `<Ideas|General|Q&A|Polls|Show and tell>` titled `"<title>"`, attach existing repo labels `[<label1>, <label2>]`, and link it inside the target Milestone Charter Issue `#<C>`.
- **New Milestone + Charter:**
  > Use `plugin-agent-workflow` Mode B. Open Milestone `vX.Y.Z - <Title>` and immediately create Charter Issue `[Milestone] vX.Y.Z Charter & Release Gate` (`Task`, `Order: 5`, `Module: Tooling`, label `documentation`, `Priority: High`, `Effort: S`) with Milestone Goal & Intent, success criteria, exclusions and gap triage before release preparation. Link all scoped Discussions, Issues, non-issue deliverables, and separate technical, human and owner checks. Add blocker labels only when applicable.
- **GitHub side effects:** GitHub metadata writes only. Zero local code edits.

## 8. Convert Issue ↔ Discussion (Mode C)

- **Issue → Discussion:**
  > Use `plugin-agent-workflow` Mode C. Convert Issue `#<N>` into a Discussion in category `<Ideas|General|Q&A>` with existing labels `[<labels>]`, post a cross-link comment on `#<N>`, and ask confirmation before closing `#<N>` as `not_planned`.
- **Discussion → Issue:**
  > Use `plugin-agent-workflow` Mode C. Promote Discussion `#<D>` into an Issue with all 6 mandatory Mode B fields (`Type`, `Priority`, `Effort`, `Milestone`, existing labels, Project #1 card), link it in `#<D>` and in the Milestone Charter `#<C>`. Ask confirmation before closing `#<D>` as `RESOLVED`.
- **GitHub side effects:** Creates target Discussion/Issue, attaches metadata, posts cross-links. Closing original requires explicit confirmation.

## 9. Pause & Write Cross-Device Handoff (Mode E)

- **Short:** `Pause and write a handoff comment on #<N or D>.`
- **Parameterized:**
  > Use `plugin-agent-workflow` Mode E. Do not start new edits. Report `git status -sb`, active branch, and HEAD SHA, then post a concise handoff comment on `#<N or D>` covering: (1) completed work, (2) verification results, (3) open decisions/blockers and pending Human Verification items, and (4) the exact next command to resume.
- **GitHub side effects:** Posts one handoff comment on `#<N or D>` (using existing labels only). Zero pushes or merges unless requested.

## 10. Release-Prep PR & Preview (Mode D)

- **Short** — Prepare release `vX.Y.Z` for Charter `#<C>`.
- **Parameterized**
  > Check the 6-Point Milestone Intent, Gap & Release Audit on current main for each included Charter. Require the posted gap table, owner triage, verified fixes and owner-approved sequential or cumulative release scope. Stop on unresolved gates. Create `chore/release-vX.Y.Z` from current main. Sync `Cargo.toml` and `Cargo.lock` with `cargo update --workspace`, review the diff, run `cargo test --workspace --locked` and update English release notes. Open a PR with `Refs #<C>`. Wait for green builders, rust and packaging checks and explicit merge approval. After the approved merge, verify the automatic preview against the merged SHA, current main, `COMMIT_SHA` and checksums. Record the run and any remaining human checks. Stop before tagging.
- **GitHub side effects** — Branch push, PR and evidence updates. The release-prep merge triggers one preview. Other dispatches, retries, ruleset changes, tags, publication and closure require separate approval.
