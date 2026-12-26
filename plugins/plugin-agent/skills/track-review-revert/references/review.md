# Track review and rollback boundaries

| Phase | Git baseline |
| --- | --- |
| 1 (default) | Draft creation |
| 2 | Approval |
| 3 | Implementation start |

Use `pa track review <slug>` to check the license declaration, risk tiers, contract, target builds, sensitive data patterns and starter compilation. Run integration tests separately. A failed recheck invalidates readiness. Record the revision and results in the plan.

Revert only previews a comparison. It needs a Git commit at the chosen phase. Dirty baselines can include unrelated work. Compare staged, unstaged and untracked paths with `git status --short`. Review runtime locks and local overlay warnings separately. Preserve current changes before any authorized recovery. Never use this preview as permission to reset the project.
