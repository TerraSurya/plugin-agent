# Building and Releasing Plugin Agent on GitHub

## PR Checks and Previews

Submit all source changes through a Pull Request targeting `main` (public repository with the active `Protect main` ruleset). The **Plugin checks** workflow runs four jobs: `builders`, `zotero-cite`, `orchestra`, and `rust`. Ensure all four checks pass on the latest PR revision, review the diff, and merge using merge commits (`gh pr merge --merge`; branch deletion is optional).

PR runs archive built packages as `plugin-packages-preview`. To test the same packaging layout used for releases, run **Actions → Plugin release → Run workflow → main** and download the `plugin-release-assets` artifact (the draft release job is skipped for previews).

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

1. **Pass the 5-Point Milestone Completion Audit:** Re-check the Milestone's **Charter Issue** (`[Milestone] vX.Y.Z Charter & Release Gate`), linked open Discussions, non-issue deliverables (docs, release preview), and Human Verification Gate.
   - Do **not** drop unverified items silently. If the owner explicitly chooses to release while manual checks remain pending (e.g., [issue #6](https://github.com/TerraSurya/plugin-agent/issues/6)), list every pending item under a **Pending Human Verification** section in the draft release notes and keep those Issues open in Project #1 `Needs Verification`.
2. **Verify redistribution policy:** Keep `source-redistribution-approved=true` in [`.github/release-policy`](../.github/release-policy) as long as no unapproved third-party code is committed.
3. **Open a Release-Prep PR (`chore/release-vX.Y.Z`):**
   - Bump `[workspace.package] version` in [`Cargo.toml`](../Cargo.toml) to `X.Y.Z` and run `cargo check --workspace` (or `cargo update -w`) so `Cargo.lock` workspace crate entries stay synced with `Cargo.toml` (never embed version bumps in feature PRs).
   - Commit as `chore(release): prepare vX.Y.Z`, reference the Charter (`Refs #<charter>`), wait for all 4 CI jobs, and merge with `--merge` after owner approval.
4. **Create and push the annotated tag** (owner approval required). [`tools/check-release-ref.sh`](../tools/check-release-ref.sh) verifies the tag format, `origin/main` ancestry, redistribution policy, and exact match against both `Cargo.toml`'s `[workspace.package] version` and workspace crate entries in `Cargo.lock`:
   ```sh
   git fetch origin main --tags
   git tag -a vX.Y.Z origin/main -m "Plugin Agent vX.Y.Z"
   git push origin refs/tags/vX.Y.Z
   ```
5. **Verify and publish the draft release:** The tag workflow re-runs all 4 CI jobs, builds packages, verifies `SHA256SUMS`, and creates a draft GitHub Release. Compare `COMMIT_SHA` with the tagged commit, confirm any carried-over **Pending Human Verification** items are documented in the release notes, and publish manually.
6. **Close the Milestone Charter and Milestone** only after owner confirmation.

## Release Scope & Rust Binaries

GitHub Releases (`release.yml`) currently package canonical multi-target plugin archives (`plugin-agent-<target>.tar.gz`), `COMMIT_SHA`, and `SHA256SUMS`. Native Rust binaries (`pa` and `pa-cockpit`) are built from source via `cargo build --release --workspace --locked` while cross-platform release matrix packaging (Linux GUI/Wayland/X11, macOS, Windows signing) awaits a dedicated follow-up decision.

## Rollback

Reinstall packages from the latest verified release after checking `SHA256SUMS`. For native plugins, check out the previous tag. Revert regressing changes via a normal PR against `main`, then ship a new Patch Milestone tag once CI passes.
