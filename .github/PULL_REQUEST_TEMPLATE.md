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

- [ ] **Milestone** set to match the target release (e.g. `v0.1.0 - Cockpit MVP & ECC Multi-Folder Skill Injector`).
- [ ] **Labels** attached using existing repository labels only.
- [ ] **Assignee** set (e.g. `@me`).
- [ ] Linked the Issue or Charter using the appropriate `Closes` or `Refs` keyword.
- [ ] Needs Human Verification after merge. If checked, use `Refs`, list remaining steps and keep the Issue open with `needs-verification` and `Needs Verification`.

## Verification Checklist

<!-- Include Agent Verified evidence and any outstanding human checks or owner decisions. -->

- [ ] Changes are on a dedicated branch (not committed directly to `main`).
- [ ] Ran `python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict` and confirmed `PASS`.
- [ ] Ran relevant plugin checks (`tools/plugin_builder.py check`) or unit tests.
- [ ] No secrets, credentials, or temporary/unintended files are included.
