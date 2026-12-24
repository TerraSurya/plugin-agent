# Prompt Templates — `plugin-agent-workflow`

Copy-paste starter prompts mapped to the strict 5-mode router in [../SKILL.md](../SKILL.md). Each entry lists a short prompt, a parameterized variant, and the exact GitHub side effects.

---

## 1. Continue Active Work / Next Milestone Item (Mode D)

- **Short:** `Continue the next open item in Milestone <milestone>.`
- **Parameterized:**
  > Use `plugin-agent-workflow` Mode D. Sync with `main`, pick the highest-priority open Issue in `<milestone>` that is not `deferred` or `needs-decision`, create a `<type>/<slug>` branch, implement, run relevant CI checks, push, and open a PR with required metadata (`Closes #<N>`). Stop before merging.
- **GitHub side effects:** Reads Project #1/Issues/Milestones; pushes feature branch; opens PR linked to `#<N>` (no duplicate PR card). Does **not** merge, tag, or release.

## 2. Work on a Specific Issue `#<N>` (Mode D)

- **Short:** `Work on #<N>.`
- **Parameterized:**
  > Use `plugin-agent-workflow` Mode D for Issue `#<N>`. Check its acceptance criteria, labels, and milestone, create a branch off `main`, implement and verify against `.github/workflows/ci.yml` checks, push, open a PR (`Closes #<N>`), update Project #1 `Status` to `In Progress`, and wait for my approval before merging.
- **GitHub side effects:** Reads Issue `#<N>`; pushes branch; opens PR; updates Project #1 `Status` to `In Progress`. Does **not** merge.

## 3. Local-Only Work (Mode D — Local Only)

- **Short:** `Implement <change> locally only. Do not push or touch GitHub.`
- **Parameterized:**
  > Use `plugin-agent-workflow` Mode D (local-only variant). Work on branch `<type>/<slug>` off `main`, implement `<scope>`, run `<tests/checks>`, and summarize `git diff --stat`. Do **not** run `git push`, `gh pr create`, or any GitHub mutation.
- **GitHub side effects:** **None.**

## 4. Read-Only Status / Audit (Mode A)

- **Short:** `Check status.`
- **Parameterized:**
  > Use `plugin-agent-workflow` Mode A (read-only). Report current local branch/`git status -sb`, open PRs with CI status, open Issues by Milestone (`v0.1.2`, `v0.2.0`, `v0.3.0`), Project #1 `Status` summary, and open Discussions (distinguishing active `needs-decision` threads from settled RFCs ready to close as `RESOLVED`). Make zero edits and zero GitHub writes.
- **GitHub side effects:** **None.**

## 5. Start, Continue, or Record a Discussion / RFC (Mode A / Mode B)

- **Short (read):** `Summarize Discussion #<D> and list open decisions.`
- **Short (record):** `Record this as an RFC Discussion in Ideas.`
- **Parameterized (Mode B):**
  > Use `plugin-agent-workflow` Mode B. Create a GitHub Discussion in category `<Ideas|General|Q&A>` titled `"<title>"` summarizing `<topic/options/questions>`, and attach existing repo labels `[<label1>, <label2>]` via GraphQL `addLabelsToLabelable`. Do not edit local files or create new labels.
- **GitHub side effects:** Creates Discussion (or comment on `#<D>`) and attaches existing repository labels. Zero local code edits.

## 6. Convert Issue ↔ Discussion (Mode C)

- **Issue → Discussion:**
  > Use `plugin-agent-workflow` Mode C. Convert Issue `#<N>` into a Discussion in category `<Ideas|General|Q&A>` with existing labels `[<labels>]`, post a cross-link comment on `#<N>`, and ask my confirmation before closing `#<N>` as `not_planned`.
- **Discussion → Issue:**
  > Use `plugin-agent-workflow` Mode C. Promote Discussion `#<D>` into an Issue with native Type `<Bug|Feature|Task>`, Account Issue Fields `Priority=<Critical|High|Medium|Low>` and `Effort=<XS|S|M|L|XL>`, Milestone `<milestone>`, existing labels `[<labels>]`, and a Project #1 card (`Status`, `Module`, `Target Release`). Link the new Issue back in `#<D>`; if all open questions are settled, remove stale `needs-decision`/`needs-design` labels and ask my confirmation to close `#<D>` as `RESOLVED` (otherwise keep it open for undecided phases).
- **GitHub side effects:** Creates target Discussion/Issue, attaches existing labels/fields/Project #1 item, posts cross-links. Closing original Issue as `not_planned` requires explicit confirmation.

## 7. Defer or Resume Paused Work (Mode E / Mode D)

- **Defer:**
  > Use `plugin-agent-workflow` Mode E. Defer Issue `#<N>` (attach existing label `deferred`, post a short reason comment, leave code clean on `main`). Do not close `#<N>`.
- **Resume:**
  > Use `plugin-agent-workflow` Mode D. Resume deferred Issue `#<N>`: confirm blockers are cleared, inspect the latest handoff comment, switch to/create branch `<type>/<slug>`, remove `deferred` only after confirming with me, and continue implementation.
- **GitHub side effects:** Adds existing `deferred` label + comment (defer); or reads handoff and opens/updates PR (resume).

## 8. Pause & Write Cross-Device Handoff (Mode E)

- **Short:** `Pause and write a handoff comment on #<N or D>.`
- **Parameterized:**
  > Use `plugin-agent-workflow` Mode E. Do not start new edits. Report `git status -sb`, active branch, and HEAD SHA, then post a concise handoff comment on `#<N or D>` covering: (1) completed work, (2) verification results, (3) open decisions/blockers, and (4) the exact next command to resume on another device or AI agent.
- **GitHub side effects:** Posts one handoff comment on `#<N or D>` (and optionally sets `needs-decision` or `needs-verification` using existing labels only). Zero pushes or merges unless requested.
