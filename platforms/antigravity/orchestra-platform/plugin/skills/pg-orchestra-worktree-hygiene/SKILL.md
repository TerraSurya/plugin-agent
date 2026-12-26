---
name: pg-orchestra-worktree-hygiene
description: >-
  Shared Git worktree hygiene rules for Antigravity, Codex, and OpenCode:
  prevent stray artifacts, protect branch isolation, and ensure clean diffs
  and safe cleanup.
---

# Orchestra Worktree Hygiene

Follow these practices to keep isolated `orchestra/*` Git worktrees clean, diffable, and conflict-free across concurrent tasks.

## Rules

1. **Minimize Unrelated Edits:** Modify only files required by the task. Avoid reformatting untouched files or editing lockfiles/configs unless instructed.
2. **Avoid Stray Temporary Artifacts:** Do not leave scratch files, `.log` dumps, `.bak` files, or ad-hoc test binaries untracked in the worktree root. Use `$TMPDIR` when temporary files are needed.
3. **Keep `.git` Administrative State Untouched:** Never run `git worktree remove`, `git worktree prune`, or `git branch -D` from inside a worker run; the MCP bridge manages worktree locks and lifecycle.
4. **Commit Discipline:** Leave changes cleanly staged/working-tree clean or committed only on your assigned `orchestra/<slug>-<id>` branch as instructed by the prompt. Never switch branches away from `orchestra/*`.
5. **Respect Slot Isolation:** When running parallel test suites, honor `ORCHESTRA_SLOT_INDEX` and `TMPDIR` so concurrent worktrees do not collide on ports or temp files.
