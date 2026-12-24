---
name: plan-plugin
description: Run the 5-stage gated planning workflow before creating or refactoring any plugin across skills, rules, agents, commands, hooks, CLIs, and MCP servers.
---

# Plan a Plugin (5-Stage Gated Workflow)

Use this skill **before** writing plugin manifests, skills, scripts, or MCP wrappers. Complete each stage in order and confirm open decisions with the user before proceeding to `create-plugin`.

## Stage 1 — Scope & Component Mix

Plugins are **not MCP-only**. Enumerate every component type the workflow actually needs:

- **Skills** (`skills/<id>/SKILL.md`) — reusable instructions, references, and workflows
- **Rules** (`rules/*.md`) — always-on project guardrails and conventions
- **Agents** (`agents/*.md`) — specialized subagent personas/prompts
- **Commands** (`commands/*.md`) — explicit user slash-command workflows
- **Hooks** (`hooks/*`) — lifecycle automation scripts (Tier 1 executable)
- **CLIs** — local command-line tools invoked from skills or hooks
- **MCP Servers** — stdio or streamable-HTTP tool servers (Tier 2 runtime)

Record the lowercase kebab-case plugin ID, display title (`PA - App Name - Plugin Name`), and whether it belongs in the `plugin-agent` monorepo (`plugins/<id>/`) or a standalone user repository.

## Stage 2 — Research & Freshness Check

Decide whether external verification is required before designing:

- Search official docs, API references, and changelogs when wrapping fast-moving SDKs, remote MCP endpoints, or CLI flags.
- Check security advisories (CVEs, GitHub advisories, yanked packages) for any external dependency.
- Record verified version pins and URLs so `create-plugin` can embed them accurately.

## Stage 3 — Build vs. Upstream Decision Matrix

For each capability, decide whether to **build locally** or **integrate an external upstream**:

| Option | When to Use | License & Risk Check |
| --- | --- | --- |
| Build locally | Thin workflow skills, rules, or repo-specific helpers | License `MIT OR Apache-2.0`; Tier 0 (declarative) or Tier 1 (if `scripts/`) |
| Remote MCP (`remote-mcp`) | Provider manages the server & OAuth | Verify HTTPS URL, auth model, and API stability; Tier 2 |
| Local package (`package`) | Upstream publishes npm/PyPI/Cargo/binary | Pin exact version; never vendor unverified code; Tier 2 |
| Local fetch only (`local-fetch-only`) | Upstream has unclear or incompatible license | Do **not** vendor source; document local setup; Tier 2 |
| Pinned Git ref (`pinned-ref`) | Upstream permits redistribution & has clear license | Record full commit SHA, license, and local patches; Tier 0/1/2 |

Always follow `docs/upstream-maintenance.md` and Risk Tiers `0` (declarative text), `1` (executable scripts/hooks/commands), and `2` (external servers/runtimes).

## Stage 4 — Target Platform Capability Matrix

Map each planned component against the target platforms:

| Platform | Skills | Rules | Agents | Commands | Hooks | MCP |
| --- | --- | --- | --- | --- | --- | --- |
| `antigravity` | Yes | Yes | Yes | No (bundle in skill) | Deferred | Yes |
| `claude-code` | Yes | Yes | Yes | Yes | Yes | Yes |
| `codex-local` | Yes | Yes | Limited | Limited | No | Yes |
| `opencode` | Yes | Yes | Yes | Yes | Plugin hook | Yes |
| `chatgpt-web` | Portable | No | No | No | No | Remote HTTPS only |

Surface any platform-specific limitation before scaffolding.

## Stage 5 — Scaffold & Pin Plan

Produce the exact handoff plan using the extended `plugin-source.json` contract:

- `license`: SPDX identifier or explicit redistribution note
- `supported_platforms`: declared platform list
- `upstream`: `{ provider, url, ref, mode, riskTier }` (if integrating external upstream)
- `components[]`: `{ id, kind, path, platforms[] }` for every cherry-pickable component
- Validation commands to run after scaffolding (`validate-contract`, `check`, and `build`).

Once the user approves the plan, continue with `create-plugin`.
