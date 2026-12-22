# UI-Only GitHub Operations & AI-to-Web-Control Fallback

Use **Priority 2 (AI-to-Web-Control)** **only** when:
1. You have already verified via [tier-matrix-and-workarounds.md](tier-matrix-and-workarounds.md) that the feature is **not locked by plan tier/visibility**.
2. Neither **GitHub MCP** nor **`gh` CLI / `gh api`** supports the required operation (it is genuinely UI-only or has an API gap).
3. An AI-to-web-control tool is available in the current runtime (e.g., Antigravity `browser` subagent, Chrome DevTools MCP, or Playwright MCP).

---

## Verified UI-Only Operations

| Operation | Why UI-Only | Target GitHub URL |
| --- | --- | --- |
| **Organization Default Labels** | No REST or GraphQL endpoint to manage org-wide repository default labels | `https://github.com/organizations/<org>/settings/repository-defaults` |
| **ProjectV2 Built-in Workflows (Configure / Toggle)** | GraphQL exposes built-in workflows as **read-only**; enabling, disabling, or editing rules requires the web UI | `https://github.com/orgs/<org>/projects/<num>/workflows` (or `/users/<user>/projects/<num>/workflows`) |
| **Pinning Issue Fields to Issue Types** | Pinning/mapping org Issue Fields onto specific Issue Types is UI-only | `https://github.com/organizations/<org>/settings/issue-types` and `/settings/issue-fields` |
| **Selected Org & Security Settings** | Some toggles (e.g., granular member privilege toggles or fine-grained PAT policy panels) lack write endpoints | `https://github.com/organizations/<org>/settings/member_privileges` · `/settings/personal-access-tokens` · `/settings/security_analysis` |

---

## Mandatory Web-Control Fallback Protocol

1. **Read-Only Audit First:**
   - Open the exact target GitHub settings URL using the available web-control tool.
   - If the user is not signed in or encounters a 2FA / sudo prompt, **pause immediately** and ask the user to complete authentication in the visible browser. Never attempt to bypass authentication or CAPTCHAs.
   - Read and report the current UI state cleanly.
2. **Confirm Before Any Mutation:**
   - Before clicking Save, Toggle, Create, or Delete in the GitHub web UI, present a concise summary of the exact changes you intend to make and obtain explicit user approval (unless the user already explicitly instructed that exact UI mutation).
3. **Execute & Re-Verify:**
   - Apply the approved change, reload or re-read the page state to verify persistence, and report the final state back to the user.
4. **No Web-Control Tool Available:**
   - Do not fail silently or guess page state. Give the user the exact GitHub URL from the table above and concise click-by-click instructions.
