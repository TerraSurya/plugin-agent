---
name: onboard-orchestra-platform
description: >-
  Use this skill when the user wants to research, evaluate, or add a new coding
  agent or orchestration worker platform (such as Claude Code CLI, Gemini CLI,
  Cursor CLI, or Aider) to orchestra-platform. Guides official reference
  discovery, business/auth/pricing analysis, runtime architecture mapping,
  native mode & permission auditing, and adapter integration.
---

# Onboard New Platform to Orchestra Platform

Follow this workflow strictly whenever integrating a new worker CLI or agent platform into `orchestra-platform`. Do **NOT** assume flags or force one platform's UX (such as OpenCode's `plan`/`build` agents) onto a platform that works differently.

## Reference Playbook

Read the full engineering playbook at [PLATFORM_ONBOARDING.md](../../../docs/PLATFORM_ONBOARDING.md) before starting implementation.

## Execution Steps

1. **Discover Official References (Phase A):**
   - If the user did not supply URLs, search official vendor docs, GitHub repos, and `llms.txt`/`.md` mirrors for headless CLI flags, auth/pricing, architecture, permissions/sandbox, and `SKILL.md` discovery paths.
   - Record verified URLs and versions in [PLATFORM_ONBOARDING.md Section 9](../../../docs/PLATFORM_ONBOARDING.md#9-official-technical-references).

2. **Analyze Business, Auth, & Quota Model (Phase B):**
   - Determine pricing/tier model (OAuth subscription, BYOK API, rotating `$0` free tier, or local inference), non-interactive auth checks, rate-limit error signatures, and data retention/privacy rules.

3. **Map Runtime Architecture & Isolation (Phase C):**
   - Identify whether the CLI is one-shot ephemeral or daemon-backed, where its state/DB lives, how it streams machine output (`JSONL`/`JSON`), and how to isolate personal MCP servers/plugins so worker startups stay fast and lean.

4. **Map Native Modes, Permissions, & Skills (Phase D):**
   - Document the platform's authentic modes/controls (e.g. agents, sandboxes, reasoning effort, thinking budgets) without inventing fake abstractions.
   - Identify every default `ask` prompt (e.g. `.env` reads, external paths) and map it explicitly to `allow` or `deny` so headless runs never hang.
   - Inventory built-in/system skills to prevent naming collisions with `~/.agents/skills/`.

5. **Run Empirical Local Audit (Phase E):**
   - Execute read-only checks on the actual local binary (`which -a`, `--version`, `--help`, subcommand `--help`, non-interactive auth status) and log discrepancies vs web docs in [WORKER_ADAPTERS.md](../../../docs/WORKER_ADAPTERS.md).
   - Present the filled **Platform Profile** summary to the user for confirmation before writing adapter code.

6. **Integrate & Verify (Phase F):**
   - Update `config.py` / `security.py` / `catalog.py` (if dynamic models exist), implement `src/orchestra_platform/adapters/<platform>.py`, update `plugin/rules/AGENTS.md` + `orchestra-route-task`, and add unit + `fake_worker` + opt-in `live_cli` tests.
