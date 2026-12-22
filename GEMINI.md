# Plugin Agent workspace

Use tools/plugin_builder.py to discover, build, or check the canonical sources in plugins/. A build selects one target profile and emits its native package under dist/plugins/. Edit the common skill or the relevant variant at the source.

New Plugin Agent packages use `PA - App Name - Plugin Name` as their display label. Use Meta Builder's `init` or `scaffold-native` with the app family and plugin label. Keep `name` in lowercase kebab-case and preserve existing IDs and MCP server keys when changing labels.

The Antigravity Meta Builder still exposes the platform inventory and audit commands. Platform subdirectories retain their native template scaffold commands for existing workflows. The Colab and Factory I/O pilots use the canonical source layout described in README.md.

## Git & GitHub (`gh`) Workflow Rules

- **Never edit, commit, or push directly on `main`.** Always check `git status -sb` first and work on a dedicated branch (`feat/...`, `fix/...`, `chore/...`, `docs/...`, `refactor/...`).
- **Standard PR workflow with `gh` CLI:**
  1. Create a branch from up-to-date `main`: `git checkout -b <type>/<short-description>`
  2. Make changes, run `python3 .agents/plugins/meta-builder/scripts/audit_builders.py --strict` (and relevant plugin checks/tests).
  3. Commit on the feature branch and push: `git push -u origin <branch>`
  4. Open a Pull Request targeting `main` using the repository PR template: `gh pr create --base main --template PULL_REQUEST_TEMPLATE.md`
  5. Request review/merge; only run `gh pr merge` after checks pass and approval is given. See `CONTRIBUTING.md` for full details.
