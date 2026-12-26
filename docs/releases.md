# Building and Releasing Plugin Agent on GitHub

## PR Checks and Previews

Submit all source changes through a Pull Request targeting `main` (public repository with the active `Protect main` ruleset). The **Plugin checks** workflow runs four jobs: `builders`, `zotero-cite`, `orchestra`, and `rust`. Ensure all four checks pass on the latest PR revision, review the diff, and merge using merge commits (`gh pr merge --merge`; branch deletion is optional).

PR runs archive built packages as `plugin-packages-preview`. Merging a same-repository `chore/release-vX.Y.Z` PR into `main` automatically requests one `Plugin release` preview. The dispatch job never checks out PR code. It checks the merge SHA before dispatch and the preview rejects a different SHA. Other dispatches and retries require explicit owner approval. A preview produces `plugin-release-assets` and skips the draft job.

Pin external Actions to verified 40-character commit SHAs with upstream version comments. Run `python3 -m unittest discover -s tests -p test_release.py -v` offline to check pins, workspace crate coverage, dispatch behavior and archive integrity.

## Verify and Install Packages

Run the following from the extracted artifact directory or after downloading all assets from a GitHub Release:

```sh
sha256sum --check SHA256SUMS
cat COMMIT_SHA
tar -xzf plugin-agent-codex-local.tar.gz
codex plugin marketplace add ./codex-local
```

`COMMIT_SHA` must match the source commit for that run. Extract the matching `plugin-agent-<target>.tar.gz` archive and follow the installation instructions in [README.md](../README.md) (replacing `dist/plugins/` with the extracted path). The Codex marketplace lives at `.agents/plugins/marketplace.json` inside `codex-local/`.

The OpenPLC & Factory I/O package does not bundle third-party MCP server source code. Follow the [Factory I/O guide](../plugins/openplc-factoryio/files/README.md) to clone and build that server locally and configure the simulator.

For Zotero Cite, run `agy plugin install ./antigravity/zotero-cite` from the same commit or tag checkout and follow the [MCP runtime setup](../antigravity/zotero-cite/README.md#install-the-mcp-runtime). For Orchestra, follow the [native installation guide](../antigravity/orchestra-platform/docs/SKILLS_AND_PLUGIN_GUIDE.md) from that checkout (see [issue #5](https://github.com/TerraSurya/plugin-agent/issues/5) for relocatable launcher verification).

## SemVer Policy & Release Process

Project tags follow **`vMAJOR.MINOR.PATCH`** (`vX.Y.Z`) independently of individual plugin versions in `plugin-source.json`:

- **MAJOR (`x`):** Breaking changes to public contracts (manifest/lockfile/CLI/MCP schemas without migration) or graduating to `1.0.0`.
- **MINOR (`y`):** Backwards-compatible features mapped to a **Feature Milestone** (`v0.4.0`, `v0.5.0`, ...).
- **PATCH (`z`):** Bug fixes, security patches, regressions, and minor polish **batched into a Patch Milestone** (never per PR).

### Steps to Cut a Milestone Release

1. **Confirm scope.** Review the five audit points in the [workflow skill](../.agents/skills/plugin-agent-workflow/SKILL.md). If several milestones are open, record the owner's sequential or cumulative decision and artifact scope in their Charters. Separate verified technical work from pending access checks. List any explicitly approved carry-over under **Pending Human Verification** in the release notes and keep those checks open in Project #1. Record release-only steps as pending until tested.
2. **Check redistribution.** Verify the source and notices for all included files and confirm [the policy](../.github/release-policy) still applies.
3. **Prepare one release PR.** After owner approval of the scope and readiness audit, branch `chore/release-vX.Y.Z` from current `main`. Update English release notes and `[workspace.package] version` in `Cargo.toml`. Run `cargo update --workspace`, inspect the `Cargo.lock` diff and run `cargo test --workspace --locked`. Commit both files and the notes as `chore(release): prepare vX.Y.Z`. Use `Refs` for each Charter. Wait for four green jobs and owner approval before merging.
4. **Verify the merged revision.** Wait for the automatic preview. Set `PR` to the merged release-prep PR number. If the merge commit, remote HEAD, CI, preview or artifact disagree, stop and review the new revision. Get approval before retrying a failed or missing dispatch.

```bash
set -euo pipefail
git fetch origin main --tags
sha=$(git rev-parse origin/main)
test "$(gh pr view "$PR" --json mergeCommit --jq .mergeCommit.oid)" = "$sha"
ci=$(gh run list --workflow ci.yml --branch main --event push --commit "$sha" --limit 1 --json databaseId --jq '.[0].databaseId // empty')
test -n "$ci"
gh run watch "$ci" --exit-status
run=$(gh run list --workflow release.yml --branch main --event workflow_dispatch --commit "$sha" --limit 1 --json databaseId --jq '.[0].databaseId // empty')
test -n "$run"
gh run watch "$run" --exit-status
for id in "$ci" "$run"; do
  test "$(gh run view "$id" --json headSha,conclusion --jq 'select(.conclusion == "success") | .headSha')" = "$sha"
done
assets=$(mktemp -d)
gh run download "$run" -n plugin-release-assets --dir "$assets"
(cd "$assets" && sha256sum --check SHA256SUMS && test "$(cat COMMIT_SHA)" = "$sha")
```

Compare the downloaded files with the approved artifact list, test them on supported systems and record the run URL and SHA in the Charter. Complete the audit and obtain explicit owner sign-off.

5. **Tag only the verified commit.** In the same shell, set `tag` to the approved version including its `v` prefix. Recheck the remote immediately before tagging. The [tag guard](../tools/check-release-ref.sh) checks the tag format, commit, main ancestry, redistribution policy, workspace version and lockfile entries.

```bash
git fetch origin main
test "$(git rev-parse origin/main)" = "$sha" || exit 1
git tag -a "$tag" "$sha" -m "Plugin Agent $tag"
git push origin "refs/tags/$tag"
```

6. **Inspect the draft.** The tag workflow rebuilds the assets. Verify their checksums, `COMMIT_SHA` and scope again. Publication and Charter or milestone closure each require explicit owner confirmation.

## Release Scope & Rust Binaries

The first release is planned as a cumulative `v0.5.0` covering `v0.2.0` through `v0.4.1` plus the unified engine and DevKit. Document each milestone without retroactive tags. Confirm artifact scope again for every subsequent release.

Current previews contain `plugin-agent-<target>.tar.gz`, `COMMIT_SHA` and `SHA256SUMS`. Build the native tools from source with `cargo build --release --workspace --locked`. [Issue #141](https://github.com/TerraSurya/plugin-agent/issues/141) tracks separate Linux x86_64 GNU archives for `pa` first and `pa-cockpit` next. Announce downloads only after testing the actual preview binaries. Other operating systems and architectures follow separately.

## Rollback

Reinstall packages from the latest verified release after checking `SHA256SUMS`. For native plugins, check out the previous tag. Revert regressing changes via a normal PR against `main`, then ship a new Patch Milestone tag once CI passes.
