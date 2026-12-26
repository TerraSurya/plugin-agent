# ARCHITECTURE.md — Orchestra Platform Architecture

> **Project:** `orchestra-platform` (Python package: `orchestra_platform`, Python 3.11+, managed via `uv`)
> **Orchestrator:** Google Antigravity (`agy`)
> **Workers:** Codex CLI (`codex`) & OpenCode CLI (`opencode`)
> **Runtime Data Root:** `~/.local/share/orchestra-platform/`

---

## 1. Design Philosophy: Single Orchestrator, Thin Execution Bridge

Orchestra Platform is built for a single local development machine using one governing rule:

- **Google Antigravity** owns 100% of reasoning, task decomposition, worker selection, native parameter tuning, diff inspection, and `git merge` integration.
- **Python MCP Bridge (`orchestra_platform`)** over `stdio` (with optional local `streamable-http`) provides purely deterministic execution primitives: Git worktree lifecycle, detached worker supervision, SQLite WAL state persistence, and a local model metadata cache. It never runs an internal LLM router.

### Key Architectural Decisions

1. **Async Job Handle (`task_dispatch` + `task_wait`):** Worker runs can take minutes while synchronous MCP tool calls risk client timeouts. `task_dispatch` returns immediately (`< 2s`), and `task_wait` short-polls (`<= 25s` per call). See [MCP_TOOLS_REFERENCE.md](./MCP_TOOLS_REFERENCE.md).
2. **Native Worker Ergonomics Over Fake Parity:** OpenCode centers on primary/subagents (`build`, `plan`, `explore`, `general`) and `$0` free gateway models; Codex CLI runs one-shot ephemeral `codex exec` via OS sandboxes (`workspace-write` / `read-only`), `model_reasoning_effort`, and `--model`. Each adapter exposes its platform's native UX instead of forcing artificial parity. See [WORKER_ADAPTERS.md](./WORKER_ADAPTERS.md).
3. **Aggressive Startup & MCP Isolation:** Personal user configs load 14 MCP servers on this workstation. Adapters isolate workers cleanly (`--ignore-user-config` for Codex; `--standalone --archived` plus isolated `OPENCODE_CONFIG` / `XDG_CONFIG_HOME` for OpenCode) so spawned tasks start fast without competing over host resources.
4. **Dynamic `$0` Model Catalog (`model_catalog`):** OpenCode's free gateway models rotate and hit `429` rate limits. A `systemd --user` timer (`scripts/sync_free_models.py`) keeps `model_catalog` fresh, while `ProcessSupervisor` stamps `cooldown_until` on rate-limited models so Antigravity can switch cleanly.
5. **SQLite WAL + Direct-to-Disk Logs:** Task metadata (5–20 small writes/sec) lives in SQLite WAL (`busy_timeout=5000`, `synchronous=NORMAL`), while worker streams write directly to `runs/<task_id>/{stdout,stderr}.log`. This avoids heavy external daemons (PostgreSQL/Redis) while preventing lock contention.
6. **Stack-Agnostic Worktrees:** Managed `orchestra/*` worktrees live outside target repos and detect project manifests passively without binding the platform to one language or framework.

---

## 2. System Topology

```mermaid
flowchart TD
    User["Developer (Human-in-the-Loop)"] --> AGY["Google Antigravity (Single Orchestrator)"]

    subgraph OrchestratorLayer["1. Orchestration & Routing Brain (Antigravity)"]
        AGY --> Analyze["Task Analysis & Decomposition"]
        Analyze --> Dispatch["Select Worker & Native Options\n(Codex sandbox/effort vs OpenCode agent/model)"]
        AGY --> Review["Diff Review, Conflict Check & Merge Authority"]
    end

    subgraph BackgroundSync["Background Catalog Sync (Non-Orchestrator)"]
        Systemd["systemd --user timer\n(orchestra-model-sync.timer)"] -->|"opencode models + cache read"| Ledger
    end

    subgraph CustomizationLayer["2. Cross-Agent Customization & UI Layer"]
        Plugin["Antigravity Plugin: orchestra-platform\n(plugin.json, mcp_config.json, rules/AGENTS.md, skills/, sidecars/orchestra_board)"]
        GlobalSkills["Worker Shared Skills (~/.agents/skills/)"]
        UIPane["Aux Pane UI Sidecar (orchestra-ui-sidecar)\nRead-only HTTP + Swarm-style UI"]
    end

    Dispatch -->|"JSON-RPC 2.0 over stdio"| MCP["Python MCP Bridge (orchestra_platform)"]
    Plugin -.->|"Loads into"| AGY
    UIPane -.->|"GET /api/orchestra* (mode=ro)"| Ledger

    subgraph BridgeLayer["3. Deterministic Execution Layer"]
        MCP --> WT["WorktreeManager (worktree.py)"]
        MCP --> Sup["ProcessSupervisor (supervisor.py)"]
        MCP --> Cat["Catalog Reader/Sync (catalog.py)"]
        MCP --> Ledger[("SQLite WAL\n~/.local/share/orchestra-platform/state.db")]
    end

    WT --> WT1["Worktree A (branch: orchestra/...)"]
    WT --> WT2["Worktree B (branch: orchestra/...)"]

    Sup -->|"codex exec (--ignore-user-config ...)"| Codex["Codex CLI"]
    Sup -->|"opencode run (--standalone --agent ...)"| OpenCode["OpenCode CLI"]

    Codex --> WT1
    OpenCode --> WT2
    GlobalSkills -.-> Codex
    GlobalSkills -.-> OpenCode
```

---

## 3. Repository & Module Map

```text
orchestra-platform/
├── pyproject.toml                   # Python 3.11+ package (`orchestra-mcp`, `orchestra-ui-sidecar`, uv)
├── config/
│   ├── orchestra.example.toml       # Runtime limits, repo allowlists, worker defaults
│   └── systemd/                     # `orchestra-model-sync.{service,timer}`
├── plugin/                          # Antigravity plugin (`plugin.json`, `mcp_config.json`, `assets/logo.svg`, `rules/AGENTS.md`, `skills/`, `sidecars/orchestra_board/`)
├── shared-skills/                   # Canonical worker skills synced to `~/.agents/skills/` (Codex/OpenCode)
├── .agents/skills/                  # Repo-local developer skill (`onboard-orchestra-platform`)
├── scripts/
│   ├── sync_free_models.py          # Populate SQLite `model_catalog`
│   └── sync_skills.py               # Idempotent worker skill symlink manager (`~/.agents/skills/` & `~/.codex/skills/`)
├── src/orchestra_platform/
│   ├── server.py                    # MCPServer exposing 10 atomic tools (stdio / streamable-http)
│   ├── ui_sidecar.py                # Read-only Swarm-style Aux Pane HTTP backend (`orchestra-ui-sidecar`)
│   ├── config.py                    # TOML config loader & runtime path resolution
│   ├── models.py                    # Pydantic schemas, enums, and `OrchestraError`
│   ├── db.py                        # `StateStore` (SQLite WAL, state transitions, catalog queries)
│   ├── worktree.py                  # Locked Git worktree creation, stack detection, diff/conflict_check, cleanup
│   ├── supervisor.py                # Detached process launcher, `/proc` guard, bounded log parser, startup reconciler, TTL GC
│   ├── catalog.py                   # OpenCode gateway & Codex local cache parser
│   ├── security.py                  # Repo allowlist, subpath traversal check, env sanitizer, secret redactor
│   └── adapters/
│       ├── base.py                  # `WorkerAdapter` protocol, error classifier, health models
│       ├── codex.py                 # Native Codex CLI adapter
│       └── opencode.py              # Native OpenCode CLI adapter
└── tests/                           # Unit + integration suites (using `fake_worker.py` in `tmp_path`)
```

To add a new worker CLI or agent platform in the future, follow [PLATFORM_ONBOARDING.md](./PLATFORM_ONBOARDING.md).

---

## 4. SQLite WAL Schema & Task Lifecycle

All persistent state lives in `~/.local/share/orchestra-platform/state.db` (`PRAGMA journal_mode = WAL`, `synchronous = NORMAL`, `busy_timeout = 5000`, `temp_store = MEMORY`, `foreign_keys = ON`).

```sql
CREATE TABLE IF NOT EXISTS worktrees (
    worktree_id      TEXT PRIMARY KEY,
    repo_path        TEXT NOT NULL,
    worktree_path    TEXT NOT NULL UNIQUE,
    branch_name      TEXT NOT NULL,
    base_ref         TEXT NOT NULL,
    base_commit_sha  TEXT NOT NULL,
    status           TEXT NOT NULL CHECK (status IN ('ACTIVE', 'IDLE', 'CLEANED', 'BROKEN')),
    active_task_id   TEXT,
    detected_stacks  TEXT NOT NULL DEFAULT '[]',
    created_at       TEXT NOT NULL,
    cleaned_at       TEXT
);

CREATE TABLE IF NOT EXISTS tasks (
    task_id          TEXT PRIMARY KEY,
    idempotency_key  TEXT UNIQUE,
    worktree_id      TEXT NOT NULL REFERENCES worktrees(worktree_id),
    worker           TEXT NOT NULL CHECK (worker IN ('codex', 'opencode')),
    model            TEXT,
    worker_options   TEXT NOT NULL DEFAULT '{}',
    read_only        INTEGER NOT NULL DEFAULT 0,
    prompt_sha256    TEXT NOT NULL,
    status           TEXT NOT NULL CHECK (
                         status IN ('QUEUED','PREPARING','RUNNING','SUCCEEDED',
                                    'FAILED','TIMED_OUT','CANCELLED','LOST','REJECTED')
                     ),
    pid              INTEGER,
    pgid             INTEGER,
    proc_start_ticks INTEGER,
    exit_code        INTEGER,
    timeout_sec      INTEGER NOT NULL DEFAULT 600,
    run_dir          TEXT NOT NULL,
    error_code       TEXT,
    error_summary    TEXT,
    created_at       TEXT NOT NULL,
    started_at       TEXT,
    finished_at      TEXT
);

CREATE TABLE IF NOT EXISTS task_events (
    event_id         INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id          TEXT NOT NULL REFERENCES tasks(task_id),
    from_status      TEXT,
    to_status        TEXT NOT NULL,
    detail           TEXT,
    created_at       TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS model_catalog (
    worker              TEXT NOT NULL CHECK (worker IN ('codex', 'opencode')),
    model_id            TEXT NOT NULL,
    provider            TEXT NOT NULL,
    is_free             INTEGER NOT NULL DEFAULT 0,
    reasoning_levels    TEXT NOT NULL DEFAULT '[]',
    is_available        INTEGER NOT NULL DEFAULT 1,
    cooldown_until      TEXT,
    raw_metadata_json   TEXT,
    last_synced_at      TEXT NOT NULL,
    PRIMARY KEY (worker, model_id)
);
```

### Task State Transitions (`db.py`)

```text
QUEUED ──▶ PREPARING ──▶ RUNNING ──▶ { SUCCEEDED | FAILED | TIMED_OUT | CANCELLED | LOST }
  │            │
  ├────────────┴──▶ FAILED / CANCELLED
  └──▶ REJECTED
```

Every transition updates `tasks` and appends an audit record to `task_events` inside one short `BEGIN IMMEDIATE` transaction without holding locks during Git or subprocess I/O.

---

## 5. Security & Process Isolation Invariants

- **Repository Allowlist & Path Traversal Guard (`security.py`):** `validate_repo_path` resolves symlinks, blocks sensitive directories (`.ssh`, `.gnupg`, `.gemini`, `.aws`), enforces `security.allowed_repo_roots`, and verifies `.git` presence. `validate_worktree_subpath` rejects diff paths escaping the worktree root.
- **Least-Privilege Environment & Redaction (`security.py`):** Subprocesses drop variables matching `security.blocked_env_prefixes` (`AWS_`, `FIREBASE_`, `GITHUB_TOKEN`, `GH_TOKEN`, `GOOGLE_APPLICATION_CREDENTIALS`, `NPM_TOKEN`) and force `GIT_TERMINAL_PROMPT=0`, `TERM=dumb`, and `NO_COLOR=1`. Log tails and error summaries scrub common API key and `Bearer` patterns.
- **Detached Process Group & PID Reuse Guard (`supervisor.py`):** Workers launch with `shell=False`, `stdin=DEVNULL`, and `start_new_session=True`. Field 22 (`starttime`) from Linux `/proc/<pid>/stat` is recorded as `proc_start_ticks` and checked before signaling `os.killpg` (`SIGTERM` → 5s grace → `SIGKILL`), preventing signals from hitting recycled OS PIDs.
- **Pure JSON-RPC `stdout` (`server.py`):** All server logs write strictly to `sys.stderr`, worker outputs stream straight to disk (`runs/<task_id>/{stdout,stderr}.log`), and `ruff` enforces `T201` (no stray `print()` calls in `src/`).
