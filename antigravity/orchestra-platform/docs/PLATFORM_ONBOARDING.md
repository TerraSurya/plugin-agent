# PLATFORM_ONBOARDING.md — AI Agent Guide to Understanding & Adding New Platforms

> **Audience:** AI Agents (Google Antigravity / Coding Agents) and maintainers extending `orchestra-platform` with a new worker CLI or agent platform (e.g., Claude Code CLI, Gemini CLI, Cursor CLI, Aider, Qwen Code).
> **Core Rule:** *Understand each platform on its own native terms (business model, internal architecture, execution mechanics, and native UX/modes). Never force one platform's UX abstractions onto another.*

---

## 1. Purpose & Activation

Whenever you are asked to evaluate, document, or integrate a **new coding agent or orchestration platform** into `orchestra-platform`, do **NOT** rely on stale training memory or copy-paste assumptions from existing adapters (`codex` / `opencode`).

Follow this 6-phase protocol in strict order:
1. **Phase A — Official Reference Discovery** (if links are not provided by the user).
2. **Phase B — Business, Pricing, Quota, & Auth Model Analysis**.
3. **Phase C — Internal Architecture & Runtime Mechanics**.
4. **Phase D — Native Modes, Permissions, & Skills Mapping**.
5. **Phase E — Empirical Local Binary Audit** (verify reality on the host machine).
6. **Phase F — `orchestra-platform` Integration & Verification Checklist**.

---

## 2. Phase A — Official Reference Discovery (When Links Are Missing)

If the user has not supplied documentation URLs for `<platform>`:
1. Search exclusively for **official vendor documentation**, **official GitHub repositories**, and machine-friendly mirrors (`llms.txt`, `.md` doc pages). Avoid outdated third-party blog posts.
2. Run targeted searches covering these five dimensions:
   - `"<platform> CLI headless non-interactive mode flags json output"`
   - `"<platform> authentication oauth api key pricing free tier rate limit"`
   - `"<platform> architecture daemon background service mcp config"`
   - `"<platform> permissions sandbox security policy"`
   - `"<platform> skills AGENTS.md SKILL.md discovery paths"`
3. Record every verified URL, doc version, and check date in [Section 9: Official Technical References](#9-official-technical-references) below.

---

## 3. Phase B — Understand How the Business & Economics Work

Before designing any code, determine how the platform operates commercially and operationally:

| Dimension | Questions the AI Agent Must Answer |
| :--- | :--- |
| **1. Business & Cost Model** | Is it BYOK (Bring Your Own Key), OAuth subscription (e.g., Plus/Pro/Max), a rotating `$0` free-tier gateway (like OpenCode Console), pay-per-token API, or local inference (Ollama/LM Studio)? |
| **2. Authentication Mechanics** | How does authentication work non-interactively (OAuth token file, device flow, or env vars like `ANTHROPIC_API_KEY` / `GEMINI_API_KEY`)? What command verifies login status safely without printing secrets? |
| **3. Model Catalog & Volatility** | Are models static/account-bound or dynamically rotating? Does the CLI expose a command to list/refresh models, and how are price (`$0` vs paid), `context_window`, `reasoning`, and `tool_use` capabilities exposed? |
| **4. Rate Limits & Failure Signals** | How are quotas enforced (RPM/TPM, rolling 5-hour windows, unpublished free-tier caps)? What exact exit codes, `stderr` strings, or JSON error fields signal `429 Rate Limit`, `401 Auth Expired`, or `Model Unavailable`? |
| **5. Data Privacy & Retention** | For free-tier or consumer plans, does the provider log prompts or train on code? Document privacy boundaries in `plugin/rules/AGENTS.md` so Antigravity avoids routing sensitive repositories to unsuitable tiers. |

---

## 4. Phase C — Understand How the Platform Works & Its Architecture

Map the platform's runtime anatomy so `supervisor.py` and `adapters/` can control it safely:

1. **Process & State Topology:**
   - Is headless execution **one-shot ephemeral** (process spawns, executes, and exits, like `codex exec`), or **client-server / daemon-backed** (like `opencode` background service with a `--standalone` bypass)?
   - Where does it store its internal DB, session logs, and caches? Can 2–3 concurrent instances run in separate Git worktrees without SQLite/file-lock collisions?
2. **Headless Execution Contract:**
   - Exact subcommand and flags for non-interactive runs.
   - How working directory is bound (`--cd <path>`, positional `<dir>`, or process `cwd`).
   - Machine-readable output format (`--json` JSONL stream, stream-json, `--output-schema`, `-o <file>`, or text).
3. **Personal MCP / Plugin Isolation (Critical Check):**
   - Does the CLI automatically spawn the user's personal MCP servers or plugins on startup? (Our M0 audit revealed both Codex and OpenCode load 14 personal MCP servers unless isolated via `--ignore-user-config` or isolated config overrides.)
   - Identify the exact flag or `XDG_CONFIG_HOME` / config override that keeps worker startups lean and isolated.
4. **Sandbox & Signal Handling:**
   - Does it enforce an OS-level sandbox (Landlock/seccomp/Seatbelt) or tool-level permission rules (`allow`/`ask`/`deny`)?
   - How does it behave when `stdin=DEVNULL`? Does it spawn child processes that require `start_new_session=True` + `os.killpg` on cancellation/timeout?

---

## 5. Phase D — Map Native Modes, UX, Permissions, & Skills

**Strict Rule:** Represent each platform's native UX accurately. Do **not** invent artificial modes that do not exist in the target tool.

1. **Native Modes / Controls:**
   - Identify the platform's authentic controls (e.g., OpenCode uses `--agent build|plan|explore`; Codex uses `--sandbox workspace-write|read-only` and `model_reasoning_effort`; another platform might use `--permission-mode`, `--thinking-budget`, or `--profile`).
   - Only map cross-platform safety intent (`read_only=True`) when the platform has a genuine non-mutating mechanism.
2. **Non-Interactive Permission Traps (`ask` -> Hang):**
   - Audit every default rule that triggers an interactive `ask` prompt (e.g., reading `.env*`, running bash, writing outside repo).
   - In headless execution, any `ask` prompt will hang indefinitely until timeout. Map every `ask` case explicitly to `allow` (safe inside worktree) or `deny` (sensitive/destructive such as `*.env*`, `git push`, `sudo`).
3. **Skills, Rules, & Built-in Extensions:**
   - Record repo-level and global discovery paths (`SKILL.md`, `AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, custom commands).
   - List all built-in/system skills shipped with the platform to prevent naming collisions with `~/.agents/skills/`.

---

## 6. Phase E — Empirical Local Binary Audit

Web docs frequently drift from the version installed on the machine. Always run read-only verification before writing code:
1. Check `which -a <bin>` and `<bin> --version` in both login and non-login shells.
2. Capture `<bin> --help` and `<subcommand> --help` verbatim.
3. Check non-interactive auth status and default config keys (never print secrets).
4. Inspect built-in skills/agents (`debug` commands or `$HOME` config dirs).
5. Document the filled Platform Profile and every discrepancy between web docs and local binary behavior in [WORKER_ADAPTERS.md](./WORKER_ADAPTERS.md).

---

## 7. Phase F — Integration Checklist for `orchestra-platform`

Once Phases A–E are reviewed and approved by the user:
1. **`config.py` & `security.py`:** Add binary path config, timeout defaults, and least-privilege env var allowlist (never leak other workers' keys).
2. **`catalog.py` & `db.py`:** Register the worker in `model_catalog` (plus a sync script/timer update if its models rotate dynamically).
3. **`src/orchestra_platform/adapters/<platform>.py`:** Implement `WorkerAdapter`:
   - `healthcheck(check_auth: bool)` returning version, auth readiness, and native capabilities/options.
   - `build_command(...)` returning `execve` args (`shell=False`) and sanitized env/isolated config.
   - `parse_output(...)` extracting final response and classifying errors (`WORKER_AUTH_EXPIRED`, `WORKER_RATE_LIMITED`, `WORKER_MODEL_UNAVAILABLE`, etc.).
4. **`plugin/rules/AGENTS.md` & `plugin/skills/orchestra-route-task/SKILL.md`:** Teach Google Antigravity the new platform's strengths, native controls, privacy boundaries, and cost profile.
5. **Verification:** Add `tests/unit/test_<platform>_adapter.py`, supervisor isolation tests, and an opt-in `@pytest.mark.live_cli` smoke test.

---

## 8. Platform Profile Output Template

Summarize every newly researched platform using this template before implementing its adapter:

```markdown
### Platform Profile: <Platform Name>
- **Official References:** <URLs & version checked>
- **Local Binary:** <path & version>
- **Business, Pricing & Auth:** <OAuth / BYOK / Free Tier / Local> | <non-interactive auth check>
- **Runtime Architecture:** <One-shot CLI / Daemon-backed> | <state/cache paths>
- **Headless Command & Output:** `<command ...>` | Output format: `<JSONL / JSON / Text>`
- **Native Modes & Options:** <authentic flags/agents/sandbox/reasoning controls>
- **Config & Permission Isolation:** <how personal MCPs are bypassed & `ask` hangs prevented>
- **Skills & Built-in Extensions:** <repo path> | <global path> | <built-in skills to avoid>
- **Routing Fit (When Antigravity Should Pick It):** <strengths, cost/privacy tradeoffs>
```

---

## 9. Official Technical References

Keep this catalog updated whenever evaluating or integrating a new platform:

### Google Antigravity (Orchestrator, MCP, Plugins, & Skills)
- **Antigravity MCP Docs:** https://antigravity.google/docs/mcp (mirror: https://antigravity.google/docs/mcp.md) & https://antigravity.google/docs/cli/mcp/
- **Antigravity Plugins, Skills, & Rules:** https://antigravity.google/docs/plugins, https://antigravity.google/docs/build-plugins/, https://antigravity.google/docs/skills, https://antigravity.google/docs/rules
- **Antigravity IDE Codelab:** https://codelabs.developers.google.com/getting-started-agy-ide
- **Local Built-in Docs:** `/home/surya/.gemini/antigravity/builtin/skills/agy-customizations/SKILL.md` and `/home/surya/.gemini/antigravity/builtin/skills/antigravity_guide/SKILL.md`

### Worker CLIs
- **OpenAI Codex CLI:** https://learn.chatgpt.com/docs/codex/cli & https://github.com/openai/codex
- **OpenCode CLI & Model Metadata:** https://opencode.ai/docs/cli, https://opencode.ai/docs/agents/, https://opencode.ai/docs/permissions/, https://opencode.ai/docs/skills/, and https://models.dev/

### Protocol, Storage, Git, & Systemd
- **MCP Specification & Python SDK:** https://modelcontextprotocol.io/ (Transports: https://modelcontextprotocol.io/specification/2025-03-26/basic/transports) & https://github.com/modelcontextprotocol/python-sdk
- **Git Worktree & Merge-Tree:** https://git-scm.com/docs/git-worktree & https://git-scm.com/docs/git-merge-tree
- **SQLite Write-Ahead Logging (WAL):** https://www.sqlite.org/wal.html
- **Systemd User Timers (Linux):** https://www.freedesktop.org/software/systemd/man/latest/systemd.timer.html
