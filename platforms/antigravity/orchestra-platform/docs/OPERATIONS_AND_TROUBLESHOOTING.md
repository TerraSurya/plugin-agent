# Operations and Troubleshooting

This guide covers configuration, runtime data layout, model catalog updates, and recovery procedures for `orchestra-platform`.

---

## 1. Runtime Layout & Configuration

By default, runtime state lives in `~/.local/share/orchestra-platform/`:

```text
~/.local/share/orchestra-platform/
├── config.toml          # Optional override (copied from config/orchestra.example.toml)
├── state.db             # SQLite WAL database (worktrees, tasks, task_events, model_catalog)
├── worktrees/           # Locked Git worktrees grouped by repo name + hash
├── runs/                # Per-task prompt.md, stdout.log, stderr.log, isolated config, result.json
└── locks/               # Per-repository advisory flock files
```

### Creating `config.toml`

Copy the template and adjust `allowed_repo_roots`, `max_concurrent_tasks`, or binary paths as needed:

```bash
mkdir -p ~/.local/share/orchestra-platform
cp $HOME/Workspace/projects/plugin-agent/platforms/antigravity/orchestra-platform/config/orchestra.example.toml \
   ~/.local/share/orchestra-platform/config.toml
```

You can also point `ORCHESTRA_CONFIG` to a custom TOML file.

---

## 2. Keeping the Free Model Catalog Updated

OpenCode's `$0` gateway models (`opencode/*-free`, `opencode/big-pickle`) rotate frequently and can hit transient `429` rate limits.

- **On-demand refresh via MCP:** Call `model_catalog_refresh(worker="all")` (or `worker="opencode"`) from Antigravity.
- **Manual CLI sync:** Run `uv --directory $HOME/Workspace/projects/plugin-agent/platforms/antigravity/orchestra-platform run --offline python scripts/sync_free_models.py` (supports `--worker opencode|codex|all`, `--json`, and `--timeout-sec`).
- **Scheduled sync (`systemd --user`):** Install and enable `config/systemd/orchestra-model-sync.service` and `config/systemd/orchestra-model-sync.timer` under `~/.config/systemd/user/` so the SQLite `model_catalog` table stays fresh in the background.

```bash
systemctl --user daemon-reload
systemctl --user enable --now orchestra-model-sync.timer
systemctl --user status orchestra-model-sync.timer
```

---

## 3. Common Failure Modes & Fixes

### `INVALID_WORKER_OPTIONS` on `task_dispatch`
- **Cause:** Mixing Codex and OpenCode native parameters (e.g., passing `agent="build"` to `worker="codex"` or `reasoning_effort="high"` to `worker="opencode"`).
- **Fix:** Pass `sandbox` / `reasoning_effort` only for `codex`, and `agent` only for `opencode`. Use `read_only=True` as the shared safety switch.

### `WORKER_RATE_LIMITED` (HTTP 429 on OpenCode Free Models)
- **Cause:** A `$0` gateway model hit upstream rate limits.
- **Fix:** The supervisor sets `cooldown_until` in `model_catalog`. Call `model_catalog_list(worker="opencode", free_only=True, healthy_only=True)` to choose another healthy free model, or dispatch to `worker="codex"`.

### `WORKER_AUTH_EXPIRED` (Codex)
- **Cause:** ChatGPT/OpenAI auth session in `CODEX_HOME` expired or is missing.
- **Fix:** Re-authenticate Codex CLI interactively (`codex login`) in a terminal, then verify with `worker_health(check_auth=True)`.

### `REPO_NOT_ALLOWED` or `NOT_A_GIT_REPO`
- **Cause:** Target `repo_path` is outside `security.allowed_repo_roots`, resolves inside a sensitive directory (`.ssh`, `.gnupg`, `.gemini`, `.aws`), or lacks `.git`.
- **Fix:** Add the parent workspace root to `allowed_repo_roots` in `config.toml` and verify the target is an initialized Git repository.

### `DIRTY_WORKTREE_CLEANUP`
- **Cause:** `worktree_cleanup` detected uncommitted changes and `force=False`.
- **Fix:** Inspect changes first with `worktree_diff(worktree_id, mode="stat")` / `mode="patch"`. Commit/apply if keeping, or call `worktree_cleanup(worktree_id, force=True, delete_branch=True)` to discard.

### `ORCHESTRA_MCP` Fails in Restricted Sandboxes
- **Cause:** `codex` and `opencode` write runtime files/locks under user home directories (`~/.local/share/opencode/`, `~/.codex/`), which read-only tool sandboxes block.
- **Fix:** Run the MCP bridge on the Antigravity host (via `plugin/mcp_config.json`), while keeping automated tests inside `tmp_path` using `tests/fixtures/fake_worker.py`.

### Aux Pane UI (`orchestra_board`) Standalone Test or Sandbox Access
- **Cause:** `orchestra_board` runs inside Antigravity's sidecar sandbox with read-only access to `~/.local/share/orchestra-platform`, `~/.local/share/uv`, and `~/Workspace/projects`.
- **Fix:** Ensure `uv sync --offline` has installed `.venv/bin/python` cleanly and run standalone smoke checks via:
  ```bash
  uv run --offline orchestra-ui-sidecar --port 8765
  ```

---

## 4. Crash Recovery & Artifact Cleanup

- **Startup & Health Orphan Reconciliation (`reconcile_running_tasks`):** On MCP server startup (and on every `worker_health` call), `ProcessSupervisor` checks all `PREPARING`/`RUNNING` tasks in SQLite against `/proc/<pid>/stat` (`proc_start_ticks`):
  - Tasks stuck in `PREPARING` with `pid=None` transition to `FAILED` (`SUPERVISOR_CRASHED_BEFORE_SPAWN`).
  - Live processes past `timeout_sec` are killed by process group (`SIGTERM` → 5s → `SIGKILL`) and marked `TIMED_OUT`.
  - Missing processes or recycled PIDs recover from `result.json` if present, or reconstruct from disk logs and mark `LOST` (`WORKER_PROCESS_LOST`).
- **TTL Garbage Collection (`gc_stale_artifacts`):** Removes expired terminal `runs/<task_id>` directories (`runtime.run_log_ttl_hours`, default `168h`) and expired clean `IDLE` worktrees (`runtime.worktree_ttl_hours`, default `72h`) via `git status --porcelain=v1` checks, leaving dirty worktrees untouched.

---

## 5. Verification Commands

Run these checks from `$HOME/Workspace/projects/plugin-agent/platforms/antigravity/orchestra-platform`:

```bash
uv run --offline ruff check src tests scripts
uv run --offline pytest -v
agy plugin validate $HOME/Workspace/projects/plugin-agent/platforms/antigravity/orchestra-platform/plugin --strict
uv run --offline python scripts/sync_skills.py --dry-run
```
