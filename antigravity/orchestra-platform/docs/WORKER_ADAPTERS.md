# WORKER_ADAPTERS.md — Native Worker Adapter Contract & Isolation Guide

> **Module:** `src/orchestra_platform/adapters/`
> **Principle:** Respect each worker CLI's native UX and architecture instead of forcing artificial `plan`/`build` parity across heterogeneous tools.

---

## 1. Core Interface (`adapters/base.py`)

All adapters implement the `WorkerAdapter` protocol and share normalized dataclasses/models:

| Symbol | Purpose |
| :--- | :--- |
| `AdapterCommand(argv, env, metadata, cwd=None)` | `shell=False` command specification, sanitized environment dictionary, working directory, and audit metadata. |
| `ParsedWorkerOutput(final_message, error_code, error_summary, is_rate_limited, is_auth_error, is_model_unavailable, events_count, raw_metadata)` | Normalized assistant response and structured error classification extracted from worker `stdout`/`stderr`. |
| `WorkerCapabilities` | Pydantic schema describing native options, defaults, `execution_topology`, and read-only support. |
| `WorkerHealthStatus` | Pydantic schema returned by `healthcheck(check_auth=False)` with binary availability, version, auth readiness, and capabilities. |
| `WorkerAdapter` | Runtime-checkable `Protocol` defining `worker`, `capabilities()`, `healthcheck()`, `build_command()`, and `parse_output()`. |

### Shared Error Codes

| `error_code` | Trigger Signals | Supervisor Handling |
| :--- | :--- | :--- |
| `INVALID_WORKER_OPTIONS` | Foreign-platform options (e.g., `agent`/`thinking` passed to `codex`, or `sandbox`/`reasoning_effort`/`network_access` passed to `opencode`) or invalid values. | Fail fast before spawning subprocess. |
| `WORKER_AUTH_EXPIRED` | `401`, `Unauthorized`, `token expired`, `invalid_api_key`, `not logged in`. | Surface auth error (`is_auth_error=True`). |
| `WORKER_RATE_LIMITED` | `429`, `rate limit`, `Too Many Requests`, `quota exceeded`. | Apply model cooldown in `model_catalog` (`is_rate_limited=True`). |
| `WORKER_MODEL_UNAVAILABLE` | `ProviderModelNotFoundError`, `model not found`, `unknown model`. | Surface model mismatch (`is_model_unavailable=True`). |
| `WORKER_FAILED` | Any other non-zero exit code or JSON error event. | Mark task `FAILED` with redacted `error_summary`. |

---

## 2. Codex CLI Adapter (`adapters/codex.py` — `codex-cli 0.174.0-alpha.17`)

Codex executes as a **one-shot ephemeral CLI** controlled via OS sandboxing and reasoning effort:

- **Command Shape:**
  ```text
  /home/surya/.local/bin/codex exec --ignore-user-config --cd <wt> \
    --sandbox <workspace-write|read-only> -c approval_policy="never" \
    --ephemeral --json --color never \
    [-c sandbox_workspace_write.network_access=<false|true>] \
    [-c model_reasoning_effort="<effort>"] [--model <model>] <prompt>
  ```
- **Personal MCP Isolation:** `--ignore-user-config` skips `~/.codex/config.toml` (preventing 14 personal MCP servers from spawning per task) while preserving `CODEX_HOME` authentication.
- **Native Options (`CodexWorkerOptions`):**
  - `sandbox`: `"workspace-write"` (default) or `"read-only"` (enforced when `read_only=True`). *(Exposed on MCP `task_dispatch`.)*
  - `reasoning_effort`: `"low" | "medium" | "high" | "xhigh" | "max" | "ultra"`. *(Exposed on MCP `task_dispatch`.)*
  - `network_access`: `bool` (defaults to `False`; emits `-c sandbox_workspace_write.network_access=false` for `workspace-write`). *(Programmatic/config option via `workers.codex.network_access` or Python `worker_options`.)*
- **Rejected Foreign Options:** `agent`, `thinking`.
- **Output Parsing:** Streams JSONL events (`thread.started`, `item.completed` with `agent_message`, `turn.failed`, `error`) + `stderr`, extracting the final assistant message and classifying `401` / `429` failures with secret redaction.

---

## 3. OpenCode CLI Adapter (`adapters/opencode.py` — `opencode v2.4.5`)

OpenCode executes via a **private standalone server** (`--standalone --archived`) with primary agents, subagents, and `$0` free models:

- **Command Shape:**
  ```text
  /usr/sbin/opencode run --standalone --archived \
    --agent <build|plan|explore|general> --format json \
    [--auto] [--thinking] [--model <provider/model>] <prompt>
  ```
  - `--auto` is appended only when `agent == "build"` and `not read_only`.
  - When `read_only=True`, `agent` resolves to `"plan"` (or keeps `"explore"` if explicitly selected).
- **Config & Permission Isolation:**
  - Writes an isolated `opencode.json` inside `run_dir` and sets `OPENCODE_CONFIG=<run_dir>/opencode.json` plus `XDG_CONFIG_HOME=<run_dir>/xdg_config`.
  - Sets `"mcp": {}` to bypass personal MCP servers while keeping `~/.agents/skills/` discoverable.
  - Eliminates interactive `ask` hangs by explicitly denying `*.env*`, `git push *`, `sudo *`, `rm -rf /*`, `webfetch`, and `external_directory`, while allowing `skill` and safe worktree tools (`read`, `glob`, `grep`, `list`, and `edit` when not read-only).
- **Rejected Foreign Options:** `sandbox`, `reasoning_effort`, `network_access`.
- **Native Options (`OpenCodeWorkerOptions`):**
  - `agent`: `"build"` (default), `"plan"`, `"explore"`, or `"general"`. *(Exposed on MCP `task_dispatch`.)*
  - `thinking`: `bool` (emits `--thinking` when `True`). *(Programmatic option via Python `worker_options`.)*
- **Output Parsing:** Parses OpenCode JSON events (`step_start`, `text`, `error`, `step_finish`) + `stderr`, extracting concatenated assistant text and classifying `401` auth errors, `429` rate limits, and `WORKER_MODEL_UNAVAILABLE`.

---

## 4. Verified Host Baseline & Empirical CLI Discrepancies

Empirical local verification on this workstation (`2026-12-08`) surfaced critical differences between generic web documentation and the installed CLIs. Whenever updating adapters or onboarding a new platform via [PLATFORM_ONBOARDING.md](./PLATFORM_ONBOARDING.md), record verified **Platform Profiles** and discrepancies below.

### Workstation Baseline (`2026-12-08`)

| Component | Verified Version | Binary Path | Operational Notes |
| :--- | :--- | :--- | :--- |
| **Python / SQLite** | `3.14.10` / `3.54.1` | `/usr/sbin/python3` | WAL & `RETURNING` supported natively. |
| **uv** | `0.13.13` | `/usr/sbin/uv` | Manages `.venv` and `uv.lock`. |
| **Git** | `2.56.1` | `/usr/sbin/git` | Supports `git worktree` & `git merge-tree --write-tree`. |
| **Antigravity (`agy`)** | `1.5.25` | `/usr/sbin/agy` | Supports `agy plugin {list,enable,disable,validate}`. |
| **Codex CLI** | `codex-cli 0.174.0-alpha.17` | `/home/surya/.local/bin/codex` | Auth via `CODEX_HOME` (`Logged in using ChatGPT`); `~/.codex/config.toml` configures 14 personal MCP servers. |
| **OpenCode CLI** | `opencode v2.4.5` | `/usr/sbin/opencode` | No auth required for `$0` gateway (`opencode/*`); `~/.config/opencode/opencode.json` configures 14 personal MCP servers. |

### Verified Doc-vs-Binary Discrepancies (Frozen Adapter Contracts)

1. **Codex CLI (`0.174.0-alpha.17`):**
   - `codex exec` has **no** `--ask-for-approval` flag; headless runs must use `-c approval_policy="never"`.
   - `--ignore-user-config` skips `~/.codex/config.toml` (preventing 14 personal MCP servers from spawning) while retaining `CODEX_HOME` authentication and `~/.codex/models_cache.json` model discovery.
2. **OpenCode CLI (`v2.4.5`):**
   - `opencode run` has **no** `--quiet` or `--dir` flag; working directory comes from process `cwd`, and `--standalone --archived --agent <...> --format json` isolates sessions from any user background service.
   - `opencode models` has **no** `--refresh` or `--verbose` flag; it directly prints active gateway/runtime model IDs (`catalog.py` parses stdout directly).
   - Both built-in `build` and `plan` agents default `read` on `*.env*` to `"ask"`, which would hang indefinitely headless; `build_isolated_opencode_config` explicitly maps `*.env*`, `git push`, `sudo`, `rm -rf /`, `webfetch`, and `external_directory` to `"deny"`.
3. **Sandboxed Test vs. Host Execution:**
   - Read-only tool sandboxes block writes to `~/.local/share/opencode/log` and symlink targets under `~/.codex/packages/standalone/`; automated tests run under `tmp_path` using `tests/fixtures/fake_worker.py`, whereas production MCP execution runs directly on the Antigravity host.
