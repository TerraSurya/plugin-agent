# GitHub Tier × Visibility Matrix & Official Workarounds

Always run the read-only preflight before proposing or executing governance, security, or org-level changes:

```bash
# 1. Repository visibility & settings (personal or org repo)
gh api repos/<owner>/<repo> --jq '{full_name, private, visibility, default_branch, allow_merge_commit, allow_squash_merge, allow_rebase_merge, delete_branch_on_merge}'

# 2. Organization plan (org-owned repos only; skip for personal user accounts)
gh api orgs/<org> --jq '{login, plan: .plan.name}'
```

---

## 1. Included Free on GitHub Free + Private Repository

These features work on **Free** plan even for **private** repositories (no upgrade required):

| Feature | API / Surface | Notes |
| --- | --- | --- |
| Custom Properties | `GET/PATCH /orgs/<o>/properties/*` | Org-level custom metadata & repo property values |
| Issue Types | `GET /orgs/<o>/issue-types` | Up to **25** org issue types |
| Issue Fields | `GET /orgs/<o>/issue-fields` | Custom structured fields on org issues |
| Projects V2 + Views + Built-in Workflows | GraphQL + REST (`2026-03-10` for views) | Built-in workflow toggle is UI-only |
| Draft Pull Requests | GitHub MCP / `gh pr create --draft` | Available on Free private repos |
| Dependency Graph & Dependabot | Alerts, Security Updates, Version Updates | Configurable via `.github/dependabot.yml` |
| Fine-grained PAT Policy | Org settings | Approval & access controls |
| Basic Audit Log | View & export | Streaming/settings require Enterprise |
| GitHub Actions | `2,000` minutes/month | Standard runners |
| GitHub Packages | `500 MB` storage | Standard free quota |

---

## 2. Locked on Free + Private Repo (Free Only on Public)

If `plan.name == "free"` and `private == true`, **STOP** immediately when these features are requested. Do **not** retry `403` responses or loop through the web UI — report the tier constraint and offer the verified workaround below.

| Feature | Observed Behavior on Free Private | Required Plan | Verified Official Workaround on Free Private |
| --- | --- | --- | --- |
| **Org Rulesets** | HTTP `403` | Team | Combine local `.githooks/pre-push`, CI workflow checks on PRs, and repo policy docs (`AGENTS.md` / `CONTRIBUTING.md`). |
| **Repo Rulesets / Branch Protection / Required Status Checks / CODEOWNERS** | HTTP `403` | Pro (personal) / Team (org) | Enforce via `.githooks/pre-push` + GitHub Actions CI gate + explicit PR/review rules in `AGENTS.md` and `CONTRIBUTING.md` (or make repo public if appropriate). |
| **Org Actions Secrets & Variables** | Blocked for private repos | Team | Define secrets and variables at the **repository level** (`gh secret set -R <o>/<r>`, `gh variable set -R <o>/<r>`). |
| **GitHub Pages (Private Repo)** | Unavailable on Free private | Team (public site from private repo); Enterprise (private visibility access control) | Host preview/docs artifacts via Actions artifacts or external static hosting until upgraded. |
| **Secret Scanning, Push Protection, CodeQL** | Unavailable on Free private | Paid GitHub Advanced Security (GHAS, per active committer) | Run open-source scanners in GitHub Actions (e.g., `gitleaks` / `trufflehog` / `semgrep` / `bandit`) on PRs and pushes. |

---

## 3. Enterprise-Only Features

Never attempt API mutations or web-UI loops for these on Free, Pro, or Team plans:

- **Custom Organization & Repository Roles**
- **Ruleset Insights**
- **SAML SSO**
- **IP Allow List**
- **Audit Log Streaming & Audit Log Settings** (API returns `404` on non-Enterprise)
- **SOC 2 Compliance Reports**

If requested on a non-Enterprise org, state clearly that the feature requires **GitHub Enterprise** and suggest the closest non-Enterprise alternative (e.g., periodic manual Basic Audit Log export for Free/Team).
