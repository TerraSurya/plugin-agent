# MCP Tools Reference — `orchestra-platform`

> **Server Entrypoint:** `orchestra-mcp` (`python -m orchestra_platform.server`)  
> **Default Transport:** `stdio` (JSON-RPC over stdin/stdout; all diagnostics routed strictly to `stderr`). Also supports `--transport streamable-http --host 127.0.0.1 --port 8000`.  
> **Error Contract:** Domain failures return structured JSON dicts with `error_code`, `message`, and optional `details`.

---

## Summary Table

| # | Tool Name | Purpose |
| :- | :--- | :--- |
| 1 | `worker_health` | Check `git`, `codex`, and `opencode` binaries, optional auth status, native capabilities, and active slot capacity. |
| 2 | `model_catalog_list` | Query cached models in SQLite (`model_catalog`) with `free_only` and `healthy_only` cooldown filters. |
| 3 | `model_catalog_refresh` | Refresh SQLite `model_catalog` from `opencode models` and `~/.codex/models_cache.json`. |
| 4 | `worktree_prepare` | Create and lock an isolated Git worktree (`orchestra/<slug>-<id>` branch) outside the target repo. |
| 5 | `task_dispatch` | Launch a non-blocking `codex` or `opencode` worker process using native CLI controls. |
| 6 | `task_wait` | Short-poll one or more `task_id` values (capped at 25s per call) until any/all reach terminal status. |
| 7 | `task_inspect` | Retrieve bounded, secret-redacted final parsed output or `stdout`/`stderr` log tails for a task. |
| 8 | `task_cancel` | Terminate a running task's process group (`SIGTERM` → 5s grace → `SIGKILL`) and record `CANCELLED`. |
| 9 | `worktree_diff` | Inspect changed/untracked files (`stat`), bounded `patch`, or dry-run `git merge-tree` `conflict_check`. |
| 10 | `worktree_cleanup` | Unlock, remove, and prune a managed worktree (with optional branch deletion). |

---

## 1. `worker_health`

Inspect runtime readiness and capacity before dispatching workers.

**Parameters:**
- `check_auth: bool = False` — When `true`, also probes `codex login status` and `opencode auth list`.

**Returns:**
```json
{
  "git": {"binary_path": "/usr/sbin/git", "binary_exists": true, "version": "git version 2.56.1"},
  "workers": {
    "codex": {"worker": "codex", "binary_exists": true, "version": "...", "capabilities": {...}},
    "opencode": {"worker": "opencode", "binary_exists": true, "version": "...", "capabilities": {...}}
  },
  "capacity": {"active_tasks": 0, "max_concurrent_tasks": 3, "available_slots": 3}
}
```

---

## 2. `model_catalog_list`

Read cached worker models from SQLite `model_catalog`.

**Parameters:**
- `worker: "opencode" | "codex" | null = null` — Optional worker filter.
- `free_only: bool = true` — Filter to `$0` free-tier models (`opencode/*`, `*-free`, `opencode/big-pickle`). Pass `false` when querying `worker="codex"`.
- `healthy_only: bool = true` — Exclude retired models (`is_available=0`) and models currently in `cooldown_until` after HTTP 429 rate limits.

**Returns:** `{"worker": ..., "free_only": ..., "healthy_only": ..., "count": N, "models": [...]}`

---

## 3. `model_catalog_refresh`

Trigger an on-demand refresh of SQLite `model_catalog`.

**Parameters:**
- `worker: "opencode" | "codex" | "all" = "all"` — Refresh OpenCode (`opencode models --standalone`), Codex (`~/.codex/models_cache.json` read-only), or both.

**Returns:** `{"workers": {"opencode": {"added": ..., "updated": ..., "retired": ..., "total": ...}}, "errors": {}}`

---

## 4. `worktree_prepare`

Create and lock a dedicated Git worktree outside the target repository.

**Parameters:**
- `repo_path: str` — Absolute path to a Git repository inside `security.allowed_repo_roots`.
- `base_ref: str = "HEAD"` — Commit/branch/tag to branch from.
- `task_slug: str = "task"` — Short human-readable slug included in `orchestra/<slug>-<id>`.

**Returns:** `WorktreeRecord` JSON (`worktree_id`, `repo_path`, `worktree_path`, `branch_name`, `base_ref`, `base_commit_sha`, `status`, `detected_stacks`, `created_at`).

---

## 5. `task_dispatch`

Start a worker subprocess asynchronously (`< 2s` return) inside a locked worktree.

**Parameters:**
- `repo_path: str` — Target Git repository inside `allowed_repo_roots`.
- `worker: "codex" | "opencode"` — Worker CLI to invoke.
- `prompt: str` — Non-empty task prompt (stored on disk in `run_dir/prompt.md`, never logged to stdout).
- `model: str | null = null` — Optional model slug/ID override.
- `read_only: bool = false` — Enforces read-only mode (`sandbox="read-only"` on Codex; `agent="plan"`/`"explore"` with denied edits on OpenCode).
- `agent: "build" | "plan" | "explore" | "general" | null = null` — **OpenCode only.** Rejected with `INVALID_WORKER_OPTIONS` if passed to `codex`.
- `sandbox: "workspace-write" | "read-only" | null = null` — **Codex only.** Rejected with `INVALID_WORKER_OPTIONS` if passed to `opencode`.
- `reasoning_effort: "low" | "medium" | "high" | "xhigh" | "max" | "ultra" | null = null` — **Codex only.** Rejected with `INVALID_WORKER_OPTIONS` if passed to `opencode`.
- `worktree_id: str | null = null` — Existing worktree ID to reuse; if omitted, a new worktree is prepared automatically.
- `base_ref: str = "HEAD"` — Base ref when creating a new worktree.
- `timeout_sec: int | null = null` — Per-task timeout in seconds (defaults to `runtime.default_timeout_sec`, max `runtime.max_timeout_sec`).
- `idempotency_key: str | null = null` — Deduplicates retries safely.

**Returns:** `task_id`, `status` (`"RUNNING"`), `worker`, `model`, `worktree_id`, `worktree_path`, `branch_name`, `pid`, `timeout_sec`, `resolved_command_summary`, `run_dir`.

---

## 6. `task_wait`

Short-poll task status without hitting client RPC timeouts.

**Parameters:**
- `task_ids: list[str]` — One or more task IDs to monitor.
- `wait_seconds: int = 20` — Maximum wait per call (clamped to `25` seconds).
- `wait_for_all: bool = true` — Wait until all tasks are terminal (`true`) or return as soon as any task reaches a terminal state (`false`).

**Returns:** `{"tasks": [...], "all_terminal": bool, "any_terminal": bool, "elapsed_sec": float}`

---

## 7. `task_inspect`

Read parsed final response, error classification, and bounded, secret-redacted log tails.

**Parameters:**
- `task_id: str`
- `stream: "parsed" | "stdout" | "stderr" = "parsed"`
- `tail_lines: int = 80` (clamped `1..2000`)

**Returns:** `task_id`, `status`, `is_terminal`, `worker`, `model`, `worktree_id`, `stream`, `exit_code`, `error_code`, `error_summary`, `final_message`, `log_excerpt`, `truncated`, `stdout_log_path`, `stderr_log_path`, `result_path`, `raw_metadata`.

---

## 8. `task_cancel`

Terminate a running task's process group cleanly (`SIGTERM` → 5s → `SIGKILL`) using `/proc/<pid>/stat` start-ticks verification.

**Parameters:**
- `task_id: str`
- `reason: str = "Cancelled by orchestrator"`

**Returns:** `{"task_id": ..., "status": "CANCELLED", "reason": ..., "already_terminal": bool, "process_terminated": bool, "process_alive": bool}`

---

## 9. `worktree_diff`

Review worker edits and check mergeability before integrating into the main repository.

**Parameters:**
- `worktree_id: str`
- `mode: "stat" | "patch" | "conflict_check" = "stat"`
- `paths: list[str] | null = null` — Optional worktree-relative file filter (validated against path traversal).
- `max_chars: int | null = null` — Upper bound for output length (capped at `security.max_output_chars`).

**Returns:** `WorktreeDiffResult` JSON (`worktree_id`, `branch_name`, `base_commit_sha`, `mode`, `files`, `patch`, `truncated`, `has_conflicts`, `conflict_files`, `summary`).

---

## 10. `worktree_cleanup`

Unlock, remove, and prune a managed worktree after integration or discard.

**Parameters:**
- `worktree_id: str`
- `force: bool = false` — Refuses dirty worktrees unless `force=true`.
- `delete_branch: bool = false` — Also deletes `orchestra/*` branch (`-d`, or `-D` when `force=true`).

**Returns:** `{"worktree_id": ..., "status": "CLEANED", "branch_deleted": bool}`
