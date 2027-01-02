# Contributing to `plugin-agent`

Thank you for contributing! To keep `main` clean, traceable, and always deployable, all changes must go through a branch and Pull Request.

Open application changes in [plugin-agent-catalog](https://github.com/TerraSurya/plugin-agent-catalog). Changes to the CLI, GUI, native builders and authoring plugin belong here. Use [the independent fixture](tests/fixtures/catalog/) for core tests. See [catalog migration](docs/application-catalog.md) for both checkouts.

## 1. Branching Rules

- **Never commit or push directly to `main`.**
- Always branch off the latest `main` using a descriptive prefix:
  - `feat/<short-description>` — new plugin, skill, or capability
  - `fix/<short-description>` — bug fix
  - `chore/<short-description>` — tooling, CI, dependencies, or repo maintenance
  - `docs/<short-description>` — documentation updates
  - `design/<short-description>` — design work and assets
  - `refactor/<short-description>` — code restructuring without behavior change

```bash
git checkout main
git pull --ff-only origin main
git checkout -b feat/my-change
```

## 2. Standard Workflow with GitHub CLI (`gh`)

### External Contributors (Fork & Pull Request)

External contributors do not have direct push access to this repository or permission to set labels, milestones, or assignees.

1. **Discuss first** — For new features or architecture changes, comment on an existing Issue or open a GitHub Discussion before writing code.
2. **Fork** `TerraSurya/plugin-agent` to your own GitHub account, clone your fork, and add this repository as `upstream`:
   ```bash
   git clone https://github.com/<your-username>/plugin-agent.git
   cd plugin-agent
   git remote add upstream https://github.com/TerraSurya/plugin-agent.git
   ```
3. **Branch off latest `upstream/main`**, implement your change, and run the relevant local checks from Section 3.
4. **Commit and push** to your fork (`origin`):
   ```bash
   git add <files>
   git commit -m "Describe your change concisely"
   git push -u origin <branch-name>
   ```
5. **Open a cross-repository Pull Request** targeting `TerraSurya:main` using `.github/PULL_REQUEST_TEMPLATE.md`. **Omit** `--milestone`, `--label`, and `--assignee` (GitHub returns `403` for non-collaborators — maintainers apply triage metadata during review):
   ```bash
   gh pr create --repo TerraSurya/plugin-agent --base main \
     --template PULL_REQUEST_TEMPLATE.md
   ```
6. **CI approval & review** — Workflows on pull requests from external forks wait for a maintainer to inspect the diff and click **Approve and run**. Maintainers then review, assign labels/milestones, and merge with a merge commit once checks pass.

### Maintainers (Direct Repository Branches)

1. **Check status** before making edits:
   ```bash
   git status -sb
   ```
2. **Implement & verify** your changes locally (see Verification section below).
3. **Commit** with clear, focused commit messages:
   ```bash
   git add <files>
   git commit -m "Describe your change concisely"
   ```
4. **Push** your branch to `origin`:
   ```bash
   git push -u origin <branch-name>
   ```
5. **Open a Pull Request** targeting `main` using the PR template and setting required metadata (`--milestone`, existing `--label`, `--assignee`):
   ```bash
   gh pr create --base main \
     --milestone "<matching-milestone>" \
     --label "<existing-label>" \
     --assignee "@me" \
     --template PULL_REQUEST_TEMPLATE.md
   ```
   Use `Closes #<number>` only when merging completes the Issue. Use `Refs #<number>` for Charters, pending decisions, partial work and post-merge checks.
6. **Merge** only after owner approval and both required checks and all triggered packaging jobs pass. Use a merge commit.
   ```bash
   gh pr merge --merge
   ```

## 3. Verification Before Opening a PR

Use the [CI workflow](.github/workflows/ci.yml) as the reference. `builders` and `rust` are required on `main`. Run the relevant checks from the repository root with Bash, Python 3.11+ (CI uses 3.12), Node 24, stable Rust and uv. The Rust GUI job lists its Linux development libraries.

### Builders

```bash
bash tools/check-workspace.sh
python3 tools/check-design.py
cargo build --locked -p pa-cli
export PATH="$PWD/target/debug:$PATH"
python3 -m unittest discover -s tests -v
pa spec validate
pa validate-contract --all
pa audit-builders --strict
pa catalog --verify
STAGING="$(mktemp -d)/plugin-packages"
pa build-all --output-root "$STAGING"
python3 tools/check-core-packages.py "$STAGING"
```

The workspace check verifies both root symlinks and runs `bash -n` on each tracked script under `tools/` and `plugins/`. The Python suite checks release archives, workflow pins and workspace crate coverage. For changed plugins also run `pa check <plugin> --target <target> --strict --native --timeout 60` in a trusted checkout.

### Native projects and Rust

Check [plugin placement](docs/plugin-placement.md) first. Run native application checks in [Zotero Cite](https://github.com/TerraSurya/zotero-cite) and [Orchestra Platform](https://github.com/TerraSurya/orchestra-platform) using their own READMEs. For shared packaging changes, test the [distribution inventory](docs/releases.md#distribution-inventory) against each caller before advancing its workflow pin. Run Rust checks from the core root.

```bash
cargo fmt --all -- --check
cargo fetch --locked --target x86_64-unknown-linux-gnu
python3 tools/linux-notices.py "$(mktemp -d)"
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

The `rust` job generates the same Linux dependency notices as release packaging on every PR to `main`. Fetch the locked Linux dependencies before running the offline generator. If it reports a missing license, review that crate and version before adding a supplement.

### Workflow dependencies

Pin external actions and reusable workflows to verified 40-character commit SHAs. Keep a readable upstream version comment. Check the commit against the upstream repository, including on weekly Dependabot PRs. Review the diff, confirm toolchain compatibility and wait for both required jobs and any packaging checks. Local `./` workflow references use the checked-out revision. Ruleset changes require explicit owner approval.

## 4. Pull Request, Issue & Discussion Standards

- Use `.github/PULL_REQUEST_TEMPLATE.md` for every PR and link related issues as described above.
- Use `.github/ISSUE_TEMPLATE/` when reporting bugs, proposing features, planning tasks, or drafting RFCs.
- Keep PRs focused; avoid mixing unrelated changes or committing temporary artifacts.

### Language Policy

Write all repository documentation, commit messages, Issues, Pull Requests and Discussions in **clear, concise English** and use the user’s language in chat.

### Milestone-Centric Organization & Charter Issues

Every active Milestone acts as the central organizing hub across Discussions, Issues, non-issue deliverables, PRs, and manual verification. When opening a Milestone `vX.Y.Z - <Short Title>`, create one native `Task` **Charter Issue** titled `[Milestone] vX.Y.Z Charter & Release Gate` (`.github/ISSUE_TEMPLATE/milestone-charter.yml`, Project #1 `Order: 5`):

- Link all relevant **Discussions** (from any category) and promote agreed items either to scoped **Issues** or directly to **non-issue deliverables** in the Charter checklist.
- Reconcile tracked issues and non-issue deliverables separately. Check technical items only with evidence at the applicable revision. Keep human attestations and owner decisions separate.
- When releases overlap, record the owner's choice of sequential tags or one cumulative release in the affected Charters. List the included milestones in release notes. Keep unresolved checks and closure decisions visible.
- Track progress across Issue `Status`, `Order`, `blockedBy`, linked PRs, and Charter checkboxes.
- Start with **Milestone Goal & Intent**. Describe the user outcome, how to verify it and what stays outside scope. Relate each PR to that goal in its Cross-Surface Parity Check.
- When no work is ready, report blockers using the [6-Point Milestone Intent, Gap & Release Audit](.agents/skills/plugin-agent-workflow/SKILL.md#6-point-milestone-intent-gap--release-audit). After the last implementation merge, compare actual behavior with the goal across core, adapters, CLI, Cockpit, FigCraft and documentation. Post the report and gap table on the Charter. Obtain owner triage, track approved deferrals and verify required fixes on `main` before proposing release preparation or another milestone. Recheck release evidence before tagging or closure.

### SemVer (`x.y.z`) & Version Sync Policy

- **`x` (MAJOR):** Breaking changes to public contracts (incompatible `.plugin-agent/manifest.toml` or `lock.json` schema without migration, breaking `pa` CLI/MCP contracts, breaking `plugin-source.json` schema, or graduating to `1.0.0`).
- **`y` (MINOR):** Backwards-compatible features or capabilities. Maps 1-to-1 to a **Feature Milestone** (`v0.4.0`, `v0.5.0`, `v1.1.0`).
- **`z` (PATCH):** Bug fixes, security patches, regressions, and minor polish — **batched into a Patch Milestone (`v0.4.1`), never per PR**.
- **Commits & PR titles:** Omit version numbers on regular feature/fix commits and PR titles; target versions live in the native GitHub `--milestone` field and Project #1 `Target Release`.
- **Single sync per release:** Sync `[workspace.package] version` in `Cargo.toml` and workspace entries in `Cargo.lock` once per release via a dedicated `chore/release-vX.Y.Z` PR before pushing the annotated tag `vX.Y.Z` (`tools/check-release-ref.sh` enforces the match on tag pushes). Run `cargo update --workspace` and `cargo test --workspace --locked`. Individual plugins keep independent versions in `plugin-source.json`.
- **Pre-tag check:** Follow the [release guide](docs/releases.md). After the release-prep merge, require a successful `Plugin release` preview whose `headSha` and artifact `COMMIT_SHA` equal current `origin/main`. Check checksums and artifact scope before requesting tag approval.

### Verification and sign-off

- **Agent Verified** — Record each passed check with revision, client version, steps, expected and observed behavior, and sanitized evidence. Keep private screenshots local.
- **Needs Human Verification** — Keep outstanding access, hardware, judgment or human attestation checks open with `needs-verification` and Project #1 status `Needs Verification`. Only record human sign-off when explicitly confirmed.
- **Needs Owner Decision** — Use `needs-decision` for pending owner choices. Keep active work `In Progress` unless human checks also block it.

Split mixed checklists and preserve remaining requirements. The [workflow skill](.agents/skills/plugin-agent-workflow/SKILL.md#evidence-and-sign-off) covers completion and label changes. Only the owner may authorize carry-over, release or Charter closure. List carried checks in release notes and keep them open.

### Native Issue Types (Required)

Every Issue must have one of the repository's enabled native GitHub Issue Types: **`Bug`**, **`Feature`**, or **`Task`**.
- Issues created via `.github/ISSUE_TEMPLATE/*.yml` set the type automatically.
- Issues created via `gh` CLI or API must immediately set the type:
  ```bash
  gh api repos/TerraSurya/plugin-agent/issues/<number> -X PATCH -f type=<Bug|Feature|Task>
  ```

### Account Issue Fields (`Priority` & `Effort`)

`TerraSurya` defines two global Issue Fields shared across all repositories under the account and surfaced directly in Project #1:

| Field | Allowed Values | Purpose |
|---|---|---|
| **`Priority`** | `Critical`, `High`, `Medium`, `Low` | Cross-repository triage priority (aligned with GitHub's standard scale) |
| **`Effort`** | `XS` (`< 2 hours`), `S` (`<= 1 day`), `M` (`2-3 days`), `L` (`1 week`), `XL` (`> 1 week`) | T-shirt complexity sizing (`XL` signals splitting into sub-issues) |

Set Issue Fields on newly created issues via GitHub GraphQL (look up IDs first via `repository(owner: "TerraSurya", name: "plugin-agent").issueFields`):
```bash
gh api graphql -f query='{ repository(owner: "TerraSurya", name: "plugin-agent") { issueFields(first: 20) { nodes { ... on IssueFieldSingleSelect { id name options { id name } } } } } }'
gh api graphql -f query='mutation { setIssueFieldValue(input: { issueId: "<ISSUE_NODE_ID>", issueFields: [ { fieldId: "<PRIORITY_FIELD_ID>", singleSelectOptionId: "<PRIORITY_OPT_ID>" }, { fieldId: "<EFFORT_FIELD_ID>", singleSelectOptionId: "<EFFORT_OPT_ID>" } ] }) { issue { number } } }'
```
Keep `Priority` and `Effort` exclusively in Issue Fields — do not duplicate them as `priority:*` labels or Project-only custom fields.

### Architecture decision records

Use the [decision index](docs/decisions/README.md) and [template](docs/decisions/template.md) for durable changes such as ownership or compatibility guarantees. Keep alternatives and explicit approval in the Discussion. Link implementation and release evidence per consumer. See [ADR-0001](docs/decisions/0001-decision-ownership.md) for the pilot and an example spanning two releases. Routine fixes can stay in issues and PRs.

### Discussions & Label Policy

- **Choose the matching Discussion category** (do not put every thread in `Ideas`):
  - **`Ideas`** — Feature proposals, architecture RFCs, and design explorations.
  - **`Q&A`** — Technical or usage questions expecting a single accepted answer.
  - **`General`** — Open-ended discussions, workflow coordination, and cross-cutting topics.
  - **`Polls`** — Quick votes between concrete design or priority options.
  - **`Announcements`** — Version releases, major milestones, and breaking-change notices.
  - **`Show and tell`** — Plugin demos, `pa-cockpit` UI showcases, and experiments.
- **Discussion lifecycle & closure policy:**
  - **Keep open** while brainstorming is active, `needs-decision` / `needs-design` questions remain unanswered, or later phases of a multi-phase RFC are still undecided.
  - **Close using GitHub's native close reasons** once settled (owner approval required; post a brief summary comment linking the relevant PRs/Issues and remove stale `needs-decision` / `needs-design` labels first):
    - **`RESOLVED`** — Decisions are final and recorded (with an ADR where applicable) and either shipped in merged PRs or fully promoted into tracked Issues.
    - **`OUTDATED`** — Superseded by a newer RFC/architecture direction or no longer applicable.
    - **`DUPLICATE`** — Already covered by another Discussion (link the canonical thread).
  - **`Q&A` threads:** Use GitHub's **Mark as answer** on the accepted reply before closing (or to signal resolution).
  - Closed Discussions remain searchable as architecture decision history (ADR trail) and can be reopened if assumptions change.
- **Check existing labels first:** Run `gh label list --repo TerraSurya/plugin-agent` before labeling any Discussion, Issue, or PR.
- **Existing labels only:** Attach only labels that already exist in the repository. Discussions should use existing repository labels (rather than ad-hoc tags or creating new discussion categories).
- **Propose before creating new labels:** Never create a new label unilaterally (`gh label create`). If a relevant label does not exist, apply the closest existing label and **propose the new label** (`name`, `description`, `color`, and rationale) to the repository owner for approval first.

## 5. Contribution Licensing

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in `plugin-agent` by you, as defined in the Apache-2.0 license, shall be dual licensed under `MIT OR Apache-2.0`, without any additional terms or conditions.
