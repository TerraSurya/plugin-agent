---
name: orchestra-route-task
description: >-
  Route a coding, analysis, or review task to the right Orchestra worker (codex
  or opencode) with native parameters, free-model catalog lookup, and
  non-blocking dispatch/wait execution.
---

# Orchestra Route Task

Use this skill when delegating a scoped implementation, bug-fix, planning, or code-inspection task through the `orchestra-platform` MCP tools.

## Steps

1. **Assess Task Scope, Privacy, and Complexity**
   - Sensitive/auth code, complex refactors, or deep reasoning -> prefer `worker="codex"`.
   - Rapid drafting, boilerplate, read-only exploration, or `$0` cost tasks -> prefer `worker="opencode"`.
   - Strictly non-mutating inspection/planning -> set `read_only=True`.

2. **Check Capacity and Model Availability**
   - Call `worker_health()` to confirm worker readiness and free concurrency slots (`active_tasks < max_concurrent_tasks`).
   - If using `opencode`, call `model_catalog_list(worker="opencode", free_only=True, healthy_only=True)`. If empty, call `model_catalog_refresh(worker="opencode")`. Never pick a model currently in `cooldown_until`.
   - If using `codex`, optionally call `model_catalog_list(worker="codex", free_only=False)` to verify available slugs and `reasoning_levels`.

3. **Dispatch with Native Controls (Never Mix Worker Options)**
   - **For `codex`**: pass `sandbox="workspace-write"` (or `"read-only"`), `reasoning_effort="low"|"medium"|"high"|"xhigh"|"max"|"ultra"`, and optional `model`. Do NOT pass `agent`.
   - **For `opencode`**: pass `agent="build"` (or `"plan"` / `"explore"` / `"general"`) and an active `model` from the catalog. Do NOT pass `sandbox` or `reasoning_effort`.
   - Call `task_dispatch(...)` with a concise, self-contained `prompt`, target `repo_path`, and optional `idempotency_key`.

4. **Poll and Inspect**
   - Loop `task_wait(task_ids=[task_id], wait_seconds=20)` until `is_terminal` is `true`.
   - Call `task_inspect(task_id, stream="parsed", tail_lines=80)` to retrieve the summary and exit status.
   - If `WORKER_RATE_LIMITED` occurs on `opencode`, re-check `model_catalog_list(healthy_only=True)` and re-dispatch with another healthy free model or `codex`.

5. **Hand Off to Review Gate**
   - Before integrating any code changes, follow `orchestra-review-worktree` (`worktree_diff` + merge + `worktree_cleanup`).
