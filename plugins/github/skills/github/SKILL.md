---
name: github
description: Use for any GitHub or gh workflow across personal and organization repositories, including PR review and merge, issue triage, GitHub Actions debugging, REST/GraphQL API calls, Projects V2, organization governance, tier/visibility audits, and UI-only GitHub settings via GitHub MCP, gh CLI, or web fallback.
---

# GitHub Unified Operations (`github` / `gh`)

Operate GitHub through one unified, tier-aware workflow covering personal repositories, organization repositories, PRs, issues, Actions, Projects V2, and governance.

## 1. Execution Hierarchy (Channel Routing)

1. **Priority 1 — GitHub MCP or `gh` CLI / `gh api` (REST & GraphQL):**
   - Prefer **GitHub MCP** for standard remote read/write operations (PRs, issues, comments, file/branch inspection, code search) when the MCP server is connected and authorized.
   - Prefer **`gh` CLI / `gh api`** when working inside a local git checkout (`gh pr`, `gh issue`, `gh run`, `gh workflow`), when you need full REST/GraphQL control (Projects V2 views, custom properties, issue types/fields, pagination, custom API version headers), or when MCP lacks a specific endpoint.
2. **Mandatory Read-Only Preflight (Before Proposing or Mutating Settings):**
   - Check CLI auth/scopes when using `gh`: `gh auth status`.
   - For repository changes, fetch the individual repository (`GET /repos/<owner>/<repo>`) to confirm `private` / `visibility` and exact merge/branch settings.
   - For organization-owned repositories or org governance, fetch `GET /orgs/<org>` and inspect `plan.name` (`free`, `team`, `enterprise`, etc.). Skip the org call for personal/user-owned repositories.
3. **Tier × Visibility Guardrail (Stop Early on Plan Locks):**
   - Before suggesting or executing a governance, security, ruleset, Pages, or org-secrets change, check [tier-matrix-and-workarounds.md](references/tier-matrix-and-workarounds.md).
   - If the feature is **locked by the current plan tier and repository visibility**, **do not** retry `403` API calls or loop through the web UI. Immediately report the exact tier restriction and offer the verified official workaround for that tier.
4. **Priority 2 — AI-to-Web-Control Fallback (UI-Only Operations Only):**
   - Only when an operation is **genuinely UI-only** or unsupported by both GitHub MCP and `gh` API (not tier-locked), and an AI-to-web-control tool is available in the runtime (browser subagent, Chrome DevTools MCP, Playwright, etc.), follow [ui-only-web-fallback.md](references/ui-only-web-fallback.md).
   - Always perform a **read-only audit** of the web page first, summarize the exact changes, and get **explicit user confirmation** before mutating any setting in the UI.
   - If no web-control tool is available, provide the exact GitHub settings URL and step-by-step manual instructions.

## 2. Core Workflows (Personal & Organization)

### `gh` CLI Setup & Auth Verification
- Verify installation and auth before running CLI mutations:
  ```bash
  gh --version && gh auth status
  ```
- If `gh` is missing or unauthenticated, guide the user to install `gh` and run `gh auth login` (or `gh auth refresh -s <scope>` if scopes like `project` or `read:org` are missing). Never run interactive login prompts that hang headless tools without user involvement, and never echo tokens.

### Pull Request Review, Checks & Merge
- Inspect open PRs, diffs, comments, and CI status:
  ```bash
  gh pr list --state open
  gh pr view <num> --comments
  gh pr diff <num>
  gh pr checks <num>
  ```
- Draft PRs are available on all plans (including Free + Private).
- Before merging (`gh pr merge`), verify per-repository merge rules (`GET /repos/<o>/<r>`) and confirm CI checks are green. Never force-push or merge without user intent.

### Issue Triage, Issue Types & Issue Fields
- Triage and manage issues across personal or org repos:
  ```bash
  gh issue list --state open
  gh issue view <num> --comments
  gh issue create --title "..." --body "..."
  gh issue edit <num> --add-label "..."
  ```
- For organization **Issue Types** (`GET /orgs/<o>/issue-types`, up to 25 on Free) and **Issue Fields** (`GET /orgs/<o>/issue-fields`), always read [api-gotchas-and-patterns.md](references/api-gotchas-and-patterns.md) before calling `PATCH /repos/<o>/<r>/issues/<n>` — `issue_field_values` is a **full replace** and wipes omitted fields.

### GitHub Actions Debugging
- Inspect recent runs, failed job logs, and workflows:
  ```bash
  gh run list --limit 10
  gh run view <run-id> --log-failed
  gh workflow list
  ```
- Re-run only failed jobs when diagnosing transient failures (`gh run rerun <run-id> --failed`).
- If a private repository on the Free plan fails to read Org Actions Secrets/Variables, do not retry org-level secrets — switch to repo-level secrets/variables per [tier-matrix-and-workarounds.md](references/tier-matrix-and-workarounds.md).

### Projects V2 & Organization Governance
- Audit available org governance features first:
  - Custom Properties: `GET/PATCH /orgs/<o>/properties/*`
  - Issue Types & Issue Fields: `GET /orgs/<o>/issue-types`, `GET /orgs/<o>/issue-fields`
  - Projects V2 Views creation: use REST `POST /orgs/<o>/projectsV2/<num>/views` with `X-GitHub-Api-Version: 2026-03-10` (see [api-gotchas-and-patterns.md](references/api-gotchas-and-patterns.md)).
  - UI-only org/project controls (Org Default Labels, ProjectV2 Built-in Workflows toggle, pinning Issue Fields to Issue Types): use Priority 2 web fallback per [ui-only-web-fallback.md](references/ui-only-web-fallback.md).

### Direct REST & GraphQL Calls (`gh api`)
- Always check [api-gotchas-and-patterns.md](references/api-gotchas-and-patterns.md) before writing custom `gh api` or GraphQL queries (especially `statusCheckRollup` on `... on Commit`, per-repo merge settings, and REST API version headers).
- Use `--paginate` for list endpoints and `-F` (typed JSON) vs `-f` (string) carefully.

## 3. References

Load these references on demand whenever the task involves plan limits, API mutations, or UI-only settings:
- [Tier Matrix & Official Workarounds](references/tier-matrix-and-workarounds.md)
- [Verified API Gotchas & Safe Patterns](references/api-gotchas-and-patterns.md)
- [UI-Only Operations & Web-Control Fallback](references/ui-only-web-fallback.md)
