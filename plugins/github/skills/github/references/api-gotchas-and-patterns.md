# Verified GitHub API Gotchas & Safe Patterns

Consult this reference before mutating issue fields, creating Projects V2 views, auditing org repository merge settings, or querying commit status checks in GraphQL.

---

## 1. `issue_field_values` PATCH Is a FULL REPLACE

**Trap:** Calling `PATCH /repos/<o>/<r>/issues/<n>` with `issue_field_values` **replaces the entire array**. Any existing issue field not included in the payload is **silently deleted**.

**Mandatory Safe Pattern (GET → Merge → Full PATCH):**
```bash
# Step 1: Read current issue_field_values first
gh api repos/<o>/<r>/issues/<n> --jq '.issue_field_values'

# Step 2: Merge your updated field(s) with ALL existing fields in JSON
# Step 3: Send the complete array back in one PATCH
gh api --method PATCH repos/<o>/<r>/issues/<n> --input merged-fields.json
```
Never send a partial `issue_field_values` array containing only the single field you want to change.

---

## 2. Creating ProjectV2 Views Requires REST + `X-GitHub-Api-Version: 2026-03-10`

**Trap:** There is no GraphQL mutation to create a ProjectV2 View. Calling the REST endpoint without the required API version header fails or returns an unsupported-endpoint error.

**Safe Pattern:**
```bash
gh api --method POST \
  -H "Accept: application/vnd.github+json" \
  -H "X-GitHub-Api-Version: 2026-03-10" \
  /orgs/<o>/projectsV2/<project-number>/views \
  -f name="Triage Board" \
  -f layout="board"
```
Verify the created view with `GET /orgs/<o>/projectsV2/<project-number>/views` using the same version header.

---

## 3. `GET /orgs/<o>/repos` Returns `null` for Merge Settings

**Trap:** Listing repositories via `GET /orgs/<o>/repos` returns `null` for repository merge settings such as `allow_merge_commit`, `allow_squash_merge`, `allow_rebase_merge`, and `delete_branch_on_merge`. Treating `null` as `false` leads to false audit findings and wrong mutations.

**Safe Pattern (Fetch Per Repository):**
```bash
# List repo names first, then query each repo individually
for repo in $(gh api --paginate "orgs/<o>/repos?per_page=100" --jq '.[].name'); do
  gh api "repos/<o>/$repo" --jq '{name, private, allow_merge_commit, allow_squash_merge, allow_rebase_merge, delete_branch_on_merge}'
done
```

---

## 4. GraphQL `statusCheckRollup` Lives Under `... on Commit`

**Trap:** Requesting `statusCheckRollup` directly on a `GitObject` (such as `defaultBranchRef.target` or `ref.target`) fails GraphQL schema validation because `statusCheckRollup` is defined on the `Commit` type, not on the `GitObject` interface.

**Safe Pattern:**
```bash
gh api graphql -f owner='<o>' -f name='<r>' -f query='
query($owner: String!, $name: String!) {
  repository(owner: $owner, name: $name) {
    defaultBranchRef {
      name
      target {
        ... on Commit {
          oid
          statusCheckRollup {
            state
          }
        }
      }
    }
  }
}'
```

---

## 5. General `gh api` Discipline

- Use `--paginate` whenever listing org repos, issues, PRs, labels, or workflow runs so results are not silently truncated at 30 items.
- Use `-F key=true` / `-F count=10` for booleans, numbers, and `null`; `-f key=value` always sends strings.
- Check remaining rate limit before large batch loops: `gh api rate_limit --jq '.resources | {core, graphql}'`.
- Never log or print `GITHUB_PERSONAL_ACCESS_TOKEN` or `gh auth token` output in terminal transcripts.
