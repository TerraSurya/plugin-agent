# Plan a Plugin (5-Stage Gated Workflow)

Use this skill **before** writing plugin manifests, skills, scripts, or MCP wrappers. Choose either the **full 5-stage plan** (multi-component or team plugins) or the **Augment & Wrap Fast-Track** when quickly wrapping an incomplete external MCP server, CLI, or plugin.

## Strict Guardrails vs. Flexible Workflows

- **Strict (non-negotiable):**
  - Classify every component by Risk Tier (`0` declarative text, `1` executable scripts/hooks/commands, `2` external servers/runtimes).
  - Verify licenses before vendoring or redistributing third-party files; prefer `package`, `remote-mcp`, or `local-fetch-only` when redistribution is unclear.
  - Never commit secrets, tokens, personal emails, or machine-local home paths.
  - Keep `plugin-source.json` valid via `validate-contract` and honor non-destructive conflict guards.
- **Flexible (adapt to the task):**
  - Place reusable wrappers in the application catalog. Keep private integrations local and projects with their own runtime or release cycle in a dedicated repository.
  - Mix local components with one or multiple external upstreams (`upstreams[]` and per-component `components[].upstream`).
  - Skip long interviews when the user already supplies a concrete URL or package name (`npm`, `pypi`/`uv`, `homebrew`, `cargo`, `remote-http`) — jump straight to the Augment & Wrap Fast-Track below.

## Choose a destination for both paths

Check for an existing ID, MCP namespace or upstream before scaffolding. Extend that source when appropriate. Keep install-only requests local. Record ownership, destination, visibility, redistribution rights and acceptance checks. Confirm unresolved publication decisions before creating a remote repository. Plugin Agent core owns shared tooling and the authoring plugin. See [placement examples](https://github.com/TerraSurya/plugin-agent/blob/main/docs/plugin-placement.md).

## Augment & Wrap Fast-Track

Use this lightweight path when a user provides an incomplete external MCP server, CLI, or plugin and wants it wrapped with missing `SKILL.md`, `rules/`, `hooks/`, or target platforms:

1. **Identify source & runner:** Run `inspect_upstream` (MCP) or `pa inspect --provider <provider> <target>` (CLI) to normalize `provider` (`git`, `npm`, `pypi`, `cargo`, `go`, `java`, `homebrew`, `release-asset`, `remote-http`), pinned `ref`/version, optional `runner` (`npx`, `uvx`, `brew`, `cargo`, `go`, `java`, `pipx`), recommended MCP block, and Risk Tier. For fetched or local directories (including public `.claude-plugin/marketplace.json` or `.agents/plugins/marketplace.json` catalogs), run `sniff_plugin` / `pa sniff <path>` first.
2. **List the missing pieces:** Keep the external runtime intact and author only the missing declarative skills, rules, commands, hooks, or MCP target configs.
3. **Confirm targets & risk tier:** Pick target platforms (including `cursor`) and confirm `riskTier` (`2` for external runtimes, `1` for local scripts/hooks).
4. **Proceed immediately to `create-plugin`:** Scaffold single- or multi-upstream `plugin-source.json`, author the wrapper skills, and run `validate-contract` + `check` + `build`.

## Stage 1 — Scope & Component Mix

Plugins are **not MCP-only**. Enumerate every component type the workflow actually needs:

- **Skills** (`skills/<id>/SKILL.md`) — reusable instructions, references, and workflows
- **Rules** (`rules/*.md`) — always-on project guardrails and conventions
- **Agents** (`agents/*.md`) — specialized subagent personas/prompts
- **Commands** (`commands/*.md`) — explicit user slash-command workflows
- **Hooks** (`hooks/*`) — lifecycle automation scripts (Tier 1 executable)
- **CLIs** — local command-line tools invoked from skills or hooks
- **MCP Servers** — stdio or streamable-HTTP tool servers (Tier 2 runtime)

Record the lowercase kebab-case plugin ID, display title (`PA - App Name - Plugin Name`), MCP keys and the chosen destination.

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
| Local package (`package`) | Upstream publishes npm/`npx`, PyPI/`uvx`, Cargo, Homebrew (`brew`), or binary | Pin exact version and `runner`; never vendor unverified code; Tier 2 |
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
| `cursor` | Yes (`.cursor/skills/`) | Yes (`.cursor/rules/*.mdc`) | Incompatible | Incompatible | Incompatible | Yes (`.cursor/mcp.json`) |
| `chatgpt-web` | Portable | No | No | No | No | Remote HTTPS only |

Surface any platform-specific limitation before scaffolding.

## Stage 5 — Scaffold & Pin Plan

Produce the exact handoff plan using the extended `plugin-source.json` contract:

- `license`: SPDX identifier or explicit redistribution note
- `supported_platforms`: declared platform list
- `upstream`: `{ provider, url, ref, mode, runner, riskTier }` for a single upstream, **or** `upstreams[]` (each with a unique `id`) for multi-upstream composition
- `components[]`: `{ id, kind, path, platforms[], upstream? }` where `upstream` references an ID from `upstreams[]` or holds an inline upstream object
- Validation commands to run after scaffolding (`validate-contract`, `check`, and `build`).

Once the user approves the plan, continue with `create-plugin`.
