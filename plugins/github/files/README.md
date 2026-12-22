# PA - GitHub (`github`)

Unified GitHub plugin combining the **official GitHub Remote MCP server**, **`gh` CLI / `gh api`** (REST & GraphQL), tier-aware governance guardrails, verified API gotchas, and **AI-to-web-control fallback** for UI-only GitHub settings.

## Supported Targets

| Target | MCP Transport | CLI Companion | Web Fallback |
| --- | --- | --- | --- |
| Antigravity | Remote Streamable HTTP (`https://api.githubcopilot.com/mcp/`) via `GITHUB_PERSONAL_ACCESS_TOKEN` variable | `gh` CLI / `gh api` | Browser subagent / Chrome DevTools MCP |
| Codex local | Remote Streamable HTTP (`https://api.githubcopilot.com/mcp/`) via `${GITHUB_PERSONAL_ACCESS_TOKEN}` | `gh` CLI / `gh api` | Playwright / browser MCP if available |
| OpenCode | Remote Streamable HTTP (`https://api.githubcopilot.com/mcp/`) via `{env:GITHUB_PERSONAL_ACCESS_TOKEN}` | `gh` CLI / `gh api` | Playwright / browser MCP if available |

## Setup

1. **Authenticate `gh` CLI** (for local git/PR/issue/Actions/REST/GraphQL operations):
   ```bash
   gh auth status || gh auth login
   ```
   For Projects V2 or organization governance, ensure required scopes are granted (for example `gh auth refresh -s project,read:org`).
2. **Configure GitHub Remote MCP token**:
   - **Antigravity**: Enable **PA - GitHub** in **Customizations → Installed** and enter your fine-grained or classic PAT in **GitHub Personal Access Token** (`GITHUB_PERSONAL_ACCESS_TOKEN`).
   - **Codex local / OpenCode**: Export `GITHUB_PERSONAL_ACCESS_TOKEN` in your shell environment before launching the client.
3. **Keep secrets out of git and logs**: Never commit PATs or print raw tokens in command output or chat transcripts.

## Upstream

- **GitHub Remote MCP Server**
  - Upstream repository: https://github.com/github/github-mcp-server
  - Endpoint: `https://api.githubcopilot.com/mcp/`
  - Integration mode: Remote managed Streamable HTTP MCP (`antigravity`, `codex-local`, `opencode`)
  - Verified contract: Bearer PAT authentication via `Authorization` header; tested against Antigravity, Codex local, and OpenCode strict validators on 2026-12-23.
  - Rollback: Disable the `mcp` server entry in the target client or fall back to `gh` CLI / `gh api` workflows without changing the skill.
- **GitHub CLI (`gh`)**
  - Upstream repository: https://github.com/cli/cli
  - Integration mode: User-managed binary on `PATH`
  - Tested version: `gh version 2.108.0` (verify with `gh --version` and `gh auth status`).
