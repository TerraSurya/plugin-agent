## Antigravity Channel Details

- **Priority 1A (Remote GitHub MCP):** Uses `https://api.githubcopilot.com/mcp/` via `mcp_config.json`. Configure `GITHUB_PERSONAL_ACCESS_TOKEN` in **Customizations → Installed → PA - GitHub**.
- **Priority 1B (`gh` CLI / `gh api`):** Run via `run_command` for local git/PR/issue/Actions checks and REST/GraphQL calls (respecting the sandbox; escalate only when network access is required).
- **Priority 2 (AI-to-Web-Control Fallback):** Delegate UI-only GitHub operations to the built-in `browser` subagent (or Chrome DevTools MCP if connected), strictly following the read-only audit → user confirmation → mutation flow in [ui-only-web-fallback.md](references/ui-only-web-fallback.md).
