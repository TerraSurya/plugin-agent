## Summary

<!-- Describe what this PR changes and why. -->

## Related Issue

<!-- Link the issue this PR closes, e.g. Closes #123. Reference Discussions or Milestone Charters with Refs #456 (do NOT use Closes on a Milestone Charter Issue). -->

## Type of Change

- [ ] Bug fix (`fix`)
- [ ] New feature / plugin (`feat`)
- [ ] Documentation (`docs`)
- [ ] Refactor (`refactor`)
- [ ] Chore / tooling / CI (`chore`)

## PR Metadata (Required)

- [ ] **Milestone** set to match the target release (e.g. `v0.1.0 - Cockpit MVP & ECC Multi-Folder Skill Injector`).
- [ ] **Labels** attached using existing repository labels only.
- [ ] **Assignee** set (e.g. `@me`).
- [ ] Linked to related issue (`Closes #<number>`) or Milestone Charter (`Refs #<charter>`) so it appears in Project #1 without duplicating issue cards.
- [ ] Requires manual/human verification after merge (if checked, keep Issue open with `needs-verification` and Project #1 `Status = Needs Verification`).

## Verification Checklist

- [ ] Changes are on a dedicated branch (not committed directly to `main`).
- [ ] Ran `python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict` and confirmed `PASS`.
- [ ] Ran relevant plugin checks (`tools/plugin_builder.py check`) or unit tests.
- [ ] No secrets, credentials, or temporary/unintended files are included.
