## Local CLI Client Channel Details (Codex / OpenCode)

- **Priority 1A (Remote GitHub MCP):** Uses `https://api.githubcopilot.com/mcp/` authenticated via `GITHUB_PERSONAL_ACCESS_TOKEN` in your shell environment.
- **Priority 1B (`gh` CLI / `gh api`):** Execute `gh` directly in the workspace shell for PR review, issue triage, Actions debugging, Projects V2 REST views, and org preflight checks.
- **Priority 2 (AI-to-Web-Control Fallback):** When a UI-only GitHub operation is required and a browser automation MCP (such as Playwright or Chrome DevTools MCP) is available in the session, audit the settings page read-only first and ask for explicit confirmation before mutating. Otherwise, provide the exact URL and manual steps from [ui-only-web-fallback.md](references/ui-only-web-fallback.md).
