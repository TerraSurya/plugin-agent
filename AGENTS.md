# Plugin Agent Workspace

Public repository: `TerraSurya/plugin-agent` (default branch `main`, active `Protect main` ruleset).

## Sources of Truth
- **Root rules:** `AGENTS.md` is canonical (`GEMINI.md` and `CLAUDE.md` symlink to it); subfolder rules live under `platforms/antigravity/`, `platforms/claude-code/`, `platforms/codex/`, `platforms/opencode/`, and `.agents/rules/meta-builder.md`.
- **Planning hub:** GitHub Issues, Discussions, Milestones (each anchored by a `[Milestone] vX.Y.Z Charter & Release Gate` Issue), and Project #1 (`Plugin Agent Development`); see [CONTRIBUTING.md](./CONTRIBUTING.md) for human contributor docs.

## Local Directory Map
- `crates/` — Rust Cargo workspace (`pa-core`, `pa-adapters`, `pa-cli`, `pa-cockpit`).
- `plugins/` & `dist/plugins/` — Core authoring source and generated packages. Application sources live in [plugin-agent-catalog](https://github.com/TerraSurya/plugin-agent-catalog). Keep core checks independent with `tests/fixtures/catalog/`. New packages use display title `PA - App Name - Plugin Name` (preserve existing IDs and MCP server keys on renames).
- `platforms/` — Native builders and workspace configuration. [Zotero Cite](https://github.com/TerraSurya/zotero-cite) and [Orchestra Platform](https://github.com/TerraSurya/orchestra-platform) own their native implementations.
- `docs/` — Active docs indexed in [docs/README.md](./docs/README.md) (including `docs/design/plugin-agent.figcraft`), releases, and upstream maintenance guides.
- `tests/` & `tools/` — Python tests and repository scripts (`check-workspace.sh`, `check-core-packages.py`, `check-release-ref.sh`, `package-release.sh`, `verify-linux-release.sh`, `linux-notices.py`, `install_antigravity.py`, and `verify-catalog-migration.py`).
- `.agents/` — Workspace-scoped customizations (`rules/meta-builder.md`, `plugins/meta-builder/`, `skills/plugin-agent-workflow/`). Do not create global symlinks.
- `.github/` — CI and preview workflows (`ci.yml`, `release-preview.yml`, `release.yml`), YAML issue forms, and `PULL_REQUEST_TEMPLATE.md`.

## Plugin ownership
Before creating, importing or moving a plugin, follow [plugin placement](docs/plugin-placement.md). Record the owner, source location, distribution rights and verification plan. Keep shared wrappers in the catalog, independent runtimes in their own projects and private integrations local. Maintain one canonical source per ID.

## When to Load the Workflow Skill
Load [.agents/skills/plugin-agent-workflow/SKILL.md](./.agents/skills/plugin-agent-workflow/SKILL.md) before:
- Checking repository, Milestone, Discussion, CI, or Project #1 status (read-only).
- Choosing or resuming an issue. Read the Charter goal, outcomes, scope and decisions first. Explain how the issue advances that goal and include the `Pending Human Verification` banner.
- Running the 6-Point Milestone Intent, Gap & Release Audit when no eligible work remains, after the last implementation merge, or before proposing Release-Prep or another milestone.
- Creating or triaging Issues, Milestone Charters, or Discussions (mandatory native Types, `Priority`/`Effort` Issue Fields, `Order`, `blockedBy`, existing labels only).
- Converting an Issue ↔ Discussion.
- Branching, implementing, verifying, pushing, or opening a Pull Request.
- Deferring, pausing, or writing a cross-device/cross-agent handoff.

## Verification and Decisions
Split each acceptance criterion by what can be observed and who can approve it. Follow the workflow skill for evidence and Project #1 transitions.

- **Agent Verified** — Run objective checks directly, including opening the actual app when possible. Record the revision, environment, steps, expected and observed results, and sanitized evidence. Only mark the exact checks that passed. Never present agent evidence as human sign-off.
- **Needs Human Verification** — Keep checks requiring unavailable access, physical equipment, personal judgment or explicit human attestation open. Record the remaining steps and retain `needs-verification` while blocked.
- **Needs Owner Decision** — Track unresolved scope, release and approval choices separately with `needs-decision`. Passing tests never grants approval.

## Release checks
- Trace the milestone goal across `pa-core`, `pa-adapters`, `pa-cli`, `pa-cockpit`, `docs/design/` and `docs/` on merged `main`. Mode A reports in chat only. In authorized Mode D, post the six-point report and gap table to the Charter before Release-Prep or advancement. Record owner triage of each finding as `In-Milestone Must-Fix` or `Suggested Deferral`. Recheck fixes on merged `main`. A suggested deferral requires explicit owner approval.
- Reconcile technical Charter deliverables with the merged revision and evidence. Only the owner can confirm human attestations, release decisions and closure.
- For multiple open milestones, record the owner's sequential or cumulative release choice. Sync `Cargo.toml` and `Cargo.lock` once per release. Verify the successful `Plugin release` preview, `COMMIT_SHA` and current `origin/main` all identify the same commit before tagging.
- Pin external Actions to verified 40-character commit SHAs. The approved automatic `workflow_dispatch` runs only after merging a same-repository `chore/release-vX.Y.Z` PR into `main`. Other dispatches, retries and ruleset edits require explicit owner approval.

## Permanent Safety Guardrails
- **English for repository artifacts; match user language in chat:** Write all documentation, Issues, PRs, Discussions, commit messages, and handoff notes in clear, concise English. For interactive chat discussions with the human, reply in the language the human uses (e.g., Indonesian, Japanese, English).
- **Public repo:** Never commit secrets, tokens, personal emails, private screenshots, or machine-local home paths.
- **Branch protection:** Never edit, commit, or push directly to `main`; always work on a dedicated branch (`feat/`, `fix/`, `chore/`, `docs/`, `refactor/`, `design/`).
- **Owner approval required:** Never force-push, merge PRs (canonical strategy: `--merge`), create git tags or releases, waive human checks, clear owner gates, close Milestone Charters, Milestones or Discussions, run `gh label create`, or execute destructive system commands without explicit owner approval.
