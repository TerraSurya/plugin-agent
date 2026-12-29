# Building and Releasing Plugin Agent on GitHub

## PR Checks and Previews

Submit all source changes through a Pull Request targeting `main` (public repository with the active `Protect main` ruleset). The **Plugin checks** workflow requires `builders` and `rust`. Ensure both checks and any additional packaging jobs pass on the latest PR revision, review the diff, and merge using merge commits (`gh pr merge --merge`; branch deletion is optional).

PR runs archive built packages as `plugin-packages-preview`. PRs touching release packaging also build `plugin-release-assets` through [Linux release assets](../.github/workflows/linux-assets.yml). Test those files against the PR merge revision. The final pre-tag check still uses the preview on `main`. Merging a same-repository `chore/release-vX.Y.Z` PR into `main` automatically requests one `Plugin release` preview. The dispatch job never checks out PR code. It checks the merge SHA before dispatch and the preview rejects a different SHA. Other dispatches and retries require explicit owner approval. A preview produces `plugin-release-assets` and skips the draft job.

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

The OpenPLC & Factory I/O package does not bundle third-party MCP server source code. Follow the [Factory I/O guide](https://github.com/TerraSurya/plugin-agent-catalog/blob/main/plugins/openplc-factoryio/files/README.md) to clone and build that server locally and configure the simulator.

Use the CLI and workspace layout from the same revision. The v0.5.0 tag uses top-level native directories. See the [workspace migration guide](../platforms/README.md#migrate-a-checkout-from-v050) when upgrading.

Install [Zotero Cite](https://github.com/TerraSurya/zotero-cite) and [Orchestra Platform](https://github.com/TerraSurya/orchestra-platform) separately from the [tested native revisions](https://github.com/TerraSurya/plugin-agent-catalog#native-projects). Follow the [migration steps](application-catalog.md#native-installations) before changing an existing installation.

## SemVer Policy & Release Process

Project tags follow **`vMAJOR.MINOR.PATCH`** (`vX.Y.Z`) independently of individual plugin versions in `plugin-source.json`:

- **MAJOR (`x`):** Breaking changes to public contracts (manifest/lockfile/CLI/MCP schemas without migration) or graduating to `1.0.0`.
- **MINOR (`y`):** Backwards-compatible features mapped to a **Feature Milestone** (`v0.4.0`, `v0.5.0`, ...).
- **PATCH (`z`):** Bug fixes, security patches, regressions, and minor polish **batched into a Patch Milestone** (never per PR).

### Steps to Cut a Milestone Release

1. **Confirm scope.** Check each included Charter for the [6-Point Milestone Intent, Gap & Release Audit](../.agents/skills/plugin-agent-workflow/SKILL.md#6-point-milestone-intent-gap--release-audit) against current `main`. Require the posted gap table, owner decisions on findings and verification of required fixes before Release-Prep. If several milestones are open, record the owner's sequential or cumulative decision and artifact scope in their Charters. Separate verified technical work from pending access checks. List any explicitly approved carry-over under **Pending Human Verification** in the release notes and keep those checks open in Project #1. Record release-only steps as pending until tested.
2. **Check redistribution.** Verify the source and notices for all included files and confirm [the policy](../.github/release-policy) still applies.
3. **Prepare one release PR.** After owner approval of the scope and readiness audit, branch `chore/release-vX.Y.Z` from current `main`. Update English release notes and `[workspace.package] version` in `Cargo.toml`. Run `cargo update --workspace`, inspect the `Cargo.lock` diff and run `cargo test --workspace --locked`. Commit both files and the notes as `chore(release): prepare vX.Y.Z`. Use `Refs` for each Charter. Wait for both required checks and any packaging jobs and owner approval before merging.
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

The [v0.9.0 release notes](releases/v0.9.0.md) cover responsive editing, keyboard navigation, theme contrast and host-specific inventory guidance.

The [v0.8.1 release notes](releases/v0.8.1.md) cover OpenCode inventory fixes and read-only inspection in Cockpit on Linux.

The [v0.8.0 release notes](releases/v0.8.0.md) explain how to replace the retired Python builder commands, inspect OpenCode registrations on Linux and switch Cockpit themes.

The [v0.7.2 release notes](releases/v0.7.2.md) cover local overlay ownership, multi-folder recovery, target selection, Claude Code marketplace checks and Cockpit status reports.

The [v0.7.1 release notes](releases/v0.7.1.md) explain how to recover interrupted plugin updates and describe the workspace safety and Cockpit fixes.

The [v0.7.0 release notes](releases/v0.7.0.md) cover Linux user registrations, scope selection and recovery.

The [v0.6.0 release notes](releases/v0.6.0.md) cover the split distribution and upgrade from the combined marketplace. Include the notes for the matching version when reviewing a generated draft.

The [v0.5.0 release notes](releases/v0.5.0.md) cover all five milestones from `v0.2.0` through `v0.5.0` without retroactive tags. Confirm artifact scope again for every subsequent release.

### Distribution inventory

Keep each repository's artifacts in a separate empty directory. Check `COMMIT_SHA` against that build's checked-out commit (the merge ref for a PR) and run `sha256sum --check --strict SHA256SUMS` there. PR and main artifacts are test builds. Publication requires separate owner approval.

| Owner | Version source | Payload |
| --- | --- | --- |
| [Core](../.github/workflows/linux-assets.yml) | Cargo workspace and lockfile | Two Linux binaries and five `plugin-agent-<target>.tar.gz` archives for `antigravity`, `claude-code`, `codex-local`, `cursor` and `opencode` |
| [Application catalog](https://github.com/TerraSurya/plugin-agent-catalog) | Snapshot commit and each wrapper's `plugin-source.json` | One catalog archive containing 19 generated profiles for eight applications, a version inventory and licenses |
| [Zotero Cite](https://github.com/TerraSurya/zotero-cite) | `plugin.json` | `zotero-cite-vX.Y.Z.tar.gz` with runtime requirements and launchers. Install the pinned dependency separately |
| [Orchestra Platform](https://github.com/TerraSurya/orchestra-platform) | `plugin/plugin.json`, `pyproject.toml` and `uv.lock` | `orchestra-platform-vX.Y.Z.tar.gz` with source and an unrendered template. Sync the locked environment and render at the final path |

The catalog and native projects run their own checks. Both native callers pin the [shared packaging workflow](../.github/workflows/native-assets.yml) by commit. It exports tracked files, enforces manifest identity and tag consistency, and validates the extracted payload with a pinned builder. When upgrading, verify the workflow commit and its builder revision independently. No native checkouts, external server sources, rendered user paths or wrapper bundles belong in core assets.

The historical v0.5.0 archives combine six targets. [Migrate the catalog and native plugins](application-catalog.md) before replacing those installations. The core workflow builds `pa` first and `pa-cockpit` from the same locked workspace. Preview filenames reflect the workspace version until release preparation.

| Archive | Contents and requirements |
| --- | --- |
| `pa-vX.Y.Z-linux-x86_64.tar.gz` | `pa` for headless use, including the authoring and gateway MCP servers |
| `pa-cockpit-vX.Y.Z-linux-x86_64.tar.gz` | `pa-cockpit` for Wayland or X11. Install `pa` on PATH for operations that invoke the CLI. |

Each archive expands to its own versioned directory with the executable, `LICENSE-MIT`, `LICENSE-APACHE` and `THIRD-PARTY.txt`. The inventory includes Cargo build dependencies, nested notices and [supplemental upstream licenses](../tools/linux-notices/) for crates missing their repository license. Packaging stops on unrecognized missing license files. Review the inventory and upstream terms after dependency updates and before publication. The project is licensed under MIT or Apache-2.0. Third-party licenses apply separately.

### Runtime and installation

The build baseline is the GitHub-hosted `ubuntu-24.04` x86_64 image, stable Rust and `x86_64-unknown-linux-gnu`. These are dynamically linked GNU/Linux binaries. Use a compatible glibc and libgcc runtime. Check `ldd` on the trusted extracted files and verify `--version` on each. Other architectures, musl and older distributions are unverified.

Cockpit uses Iced with software rendering. Provide fonts, libxkbcommon and a working display. For Wayland provide the client and cursor libraries. For X11 or XWayland provide Xlib, XCB, XKB and their input and display extensions. CI checks X11 startup under Xvfb. Record actual Wayland rendering and interaction separately. Follow the [per-user instructions](../README.md#linux-x86_64-installation) to link each verified binary under `~/.local/bin` and put that directory on PATH.

### Repeat the build

Run from a clean checkout on the target architecture. Use the build libraries and X11 test tools listed in the Linux workflow. The packaging helpers also use Python 3, GNU tar, gzip, coreutils and binutils.

```bash
set -euo pipefail
out=$(mktemp -d)
cargo fetch --locked --target x86_64-unknown-linux-gnu
cargo build --release --locked -p pa-cli
target/release/pa build-all --output-root "$out/plugins"
cargo build --release --locked -p pa-cockpit
bash tools/package-release.sh "$out/plugins" "$out/assets" target/release
bash tools/package-release.sh "$out/plugins" "$out/repeat" target/release
cmp "$out/assets/SHA256SUMS" "$out/repeat/SHA256SUMS"
xvfb-run -a bash tools/verify-linux-release.sh "$out/assets" "$(git rev-parse HEAD)"
```

The verifier checks all digests, the commit and architecture, both versions, standalone CLI creation, validation and build, then waits for a visible Cockpit window. Run it only on trusted assets. The package script normalizes file ordering, modes, ownership, gzip headers and timestamps using the commit time. Identical inputs should yield identical archives on the same tooling. Independent builds can still differ with the compiler, system libraries, paths or runner image. Record the tested revision and runtime environment. A checksum confirms integrity relative to the supplied manifest. Verify its origin separately.

## Rollback

Keep the previous verified directories until the upgrade is tested. Set `previous` to the earlier tag, close Cockpit and stop dependent hosts. For each installed tool, switch the link and confirm the version.

```bash
tool=pa  # Repeat with pa-cockpit if installed.
binary="$HOME/.local/opt/plugin-agent/$tool-$previous-linux-x86_64/$tool"
test -x "$binary" && ln -sfn "$binary" "$HOME/.local/bin/$tool"
"$HOME/.local/bin/$tool" --version
```

Reinstall matching plugin archives from that release. Restart the hosts and verify MCP connectivity. Revert regressions through a normal PR and ship corrections under a new approved patch tag.
