---
name: orchestra-worker-protocol
description: >-
  Shared execution protocol for headless Codex and OpenCode workers running
  inside Orchestra Platform Git worktrees: stay scoped, avoid interactive hangs
  and secrets, and report concise verification results.
---

# Orchestra Worker Protocol

Follow these rules whenever operating as a headless worker dispatched by `orchestra-platform` inside an isolated Git worktree.

## Mandatory Boundaries

1. **Stay Inside Your Assigned Worktree:** Read and edit files only inside the working directory given to you. Never access sibling worktrees, `~/.ssh`, `~/.aws`, `~/.gnupg`, or `~/.gemini`.
2. **Never Read Secrets or `.env*` Files:** Do not inspect `.env`, `.env.*`, or credential files; headless runs deny `.env*` access to protect host secrets.
3. **Never Push or Merge:** Do not run `git push`, `git merge` into `main`, or `sudo`. Leave integration to Google Antigravity after diff review.
4. **Never Wait for Interactive Input:** `stdin` is closed (`DEVNULL`). Run non-interactive commands only (`--yes`, `--no-input`, `GIT_TERMINAL_PROMPT=0`).
5. **Respect Scoped Verification:** Run unit tests or linters relevant to your changes inside the worktree using offline/local caches when available.

## Output Format

End your final response with a concise summary containing:
- Files created, modified, or deleted (relative paths).
- Exact checks/tests executed and their pass/fail counts.
- Any remaining blockers, assumptions, or edge cases.
