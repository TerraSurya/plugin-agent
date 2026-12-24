# Orchestra Platform

Local MCP (`stdio`) execution bridge, SQLite WAL task ledger, and stack-agnostic Git worktree isolation engine designed for **Google Antigravity** as the single orchestrator over **Codex CLI** and **OpenCode CLI**.

## Architecture Principles

- **Single Orchestrator, Thin Bridge:** Google Antigravity handles planning, worker selection, native parameter tuning, diff review, and `git merge`. The Python MCP server provides deterministic execution primitives with zero hidden LLM routing.
- **Native Worker Ergonomics:**
  - **Codex CLI (`codex exec`):** Controlled via `sandbox` (`workspace-write` / `read-only`), `reasoning_effort` (`low`..`ultra`), and `model`, isolated with `--ignore-user-config` and `-c approval_policy="never"`.
  - **OpenCode CLI (`opencode run`):** Controlled via `agent` (`build` / `plan` / `explore` / `general`) and `$0` free-tier catalog models (`opencode/*-free`, `opencode/big-pickle`), isolated with `--standalone --archived` and explicit permission denies (`*.env*`, `git push`).
- **Non-Blocking Execution:** `task_dispatch` returns immediately; `task_wait` short-polls (`<= 25s`) so long-running workers never hit MCP client timeouts.
- **Stack-Agnostic Worktrees:** Every worker runs in a locked `orchestra/*` Git worktree outside the main repository, gated by mandatory `worktree_diff` (`stat`, `patch`, `conflict_check`) before integration.

## Repository Layout

- `src/orchestra_platform/` — Core config, security guardrails, SQLite WAL `StateStore`, Git worktree manager, worker adapters, process supervisor, model catalog, `orchestra-mcp` stdio server, and `orchestra-ui-sidecar` Aux Pane backend.
- `plugin/` — Antigravity plugin (`plugin.json`, `mcp_config.json`, `assets/logo.svg`, `rules/AGENTS.md`, `skills/orchestra-*`, and `sidecars/orchestra_board/` Swarm-style Aux Pane UI).
- `shared-skills/` — Canonical worker skills (`orchestra-worker-protocol`, `orchestra-worktree-hygiene`) synced to `~/.agents/skills/` and `~/.codex/skills/`.
- `.agents/skills/` — Repository developer skill (`onboard-orchestra-platform`).
- `scripts/` — `sync_skills.py` (worker skill symlink sync for OpenCode/Codex) and `sync_free_models.py`.
- `config/` — `orchestra.example.toml` and `systemd/` user timer units.
- `tests/` — Unit and integration test suites.

## Quick Start

```bash
# 1. Verify tests & lint offline
uv run --offline ruff check src tests scripts
uv run --offline pytest -v

# 2. Validate Antigravity plugin
agy plugin validate plugin --strict

# 3. Preview and apply worker shared skills (~/.agents/skills + ~/.codex/skills)
uv run --offline python scripts/sync_skills.py --dry-run
uv run --offline python scripts/sync_skills.py --apply
```

## Documentation

| Document | Focus |
| :--- | :--- |
| [ARCHITECTURE.md](docs/ARCHITECTURE.md) | System topology, module map, SQLite WAL schema, task lifecycle, and security invariants |
| [MCP_TOOLS_REFERENCE.md](docs/MCP_TOOLS_REFERENCE.md) | Complete specification for all 10 atomic `orchestra-mcp` tools |
| [WORKER_ADAPTERS.md](docs/WORKER_ADAPTERS.md) | `WorkerAdapter` contract, Codex & OpenCode native CLI options, and verified host baseline |
| [SKILLS_AND_PLUGIN_GUIDE.md](docs/SKILLS_AND_PLUGIN_GUIDE.md) | Antigravity plugin installation, orchestrator/shared/repo skills, and collision rules |
| [OPERATIONS_AND_TROUBLESHOOTING.md](docs/OPERATIONS_AND_TROUBLESHOOTING.md) | Runtime directory layout, `config.toml`, `systemd` timer, crash recovery, and failure fixes |
| [PLATFORM_ONBOARDING.md](docs/PLATFORM_ONBOARDING.md) | 6-phase AI Agent playbook for adding future worker platforms + official technical references |
