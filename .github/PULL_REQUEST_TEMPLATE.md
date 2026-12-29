## Summary

<!-- Describe what this PR changes and why. -->

## Related Issue

<!-- Use Closes #123 only if merge completes the Issue. Use Refs #456 for partial work, post-merge checks, pending decisions, Discussions and Charters. -->

## Type of Change

- [ ] Bug fix (`fix`)
- [ ] New feature / plugin (`feat`)
- [ ] Documentation (`docs`)
- [ ] Refactor (`refactor`)
- [ ] Chore / tooling / CI (`chore`)

## PR Metadata (Required)

- [ ] **Milestone** set to match the target release (e.g. `vX.Y.Z - <Title>`).
- [ ] **Labels** attached using existing repository labels only.
- [ ] **Assignee** set (e.g. `@me`).
- [ ] Linked the Issue or Charter using the appropriate `Closes` or `Refs` keyword.
- [ ] Needs Human Verification after merge. If checked, use `Refs`, list remaining steps and keep the Issue open with `needs-verification` and `Needs Verification`.

## Cross-Surface Parity Check

<!-- Link the Charter goal. For each affected surface give the expected and observed behavior, including a boundary case. Group unaffected surfaces with a reason. Link gaps and pending decisions. -->

- Milestone outcome and issue
- Core and adapters (`pa-core`, `pa-adapters`)
- CLI and Cockpit UI (`pa-cli`, `pa-cockpit`)
- FigCraft / Design System and docs (`docs/design/`, `docs/`)
- Differences, evidence and follow-up

## Verification Checklist

<!-- Include Agent Verified evidence and any outstanding human checks or owner decisions. -->

- [ ] Changes are on a dedicated branch (not committed directly to `main`).
<!-- Record only completed checks. Mark unrelated local checks N/A and link CI results. -->
- [ ] Builders — root symlinks and shell syntax, full Action SHA pins, release guards, Python tests, specs, contracts, strict audits, catalogs and package build.
- [ ] For packaging changes, verify the relevant archives, versions, checksums and application repository checks.
- [ ] Rust — formatting, Clippy and locked workspace tests.
- [ ] Reconciled applicable Charter non-issue deliverables with evidence. Human checks and owner decisions remain separate.
- [ ] No secrets, credentials or unintended files included.

## Release-Prep PR Only (`chore/release-vX.Y.Z`)

<!-- Remove this section for ordinary PRs. Record post-merge results in the Charter. -->
- [ ] Each included Charter links the 6-Point Milestone Intent, Gap & Release Audit on current main, the gap table, owner triage and verification of required fixes.
- [ ] Owner confirmed sequential or cumulative scope, included milestones and expected artifacts.
- [ ] Updated `Cargo.toml` and `Cargo.lock` via `cargo update --workspace` and ran `cargo test --workspace --locked`.
- [ ] Reviewed English docs and release notes, including explicitly authorized carry-overs.
- [ ] Linked each Charter with `Refs` and confirmed both required jobs and any packaging jobs passed.
- [ ] After merge, match the automatic preview `headSha` and `COMMIT_SHA` to the merged revision and current `origin/main`. Check `SHA256SUMS` and artifact scope before requesting tag approval.
