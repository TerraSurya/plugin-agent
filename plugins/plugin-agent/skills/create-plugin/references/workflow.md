# Create a Plugin

Run `plan-plugin` first to confirm scope, component mix, upstream strategy, and target platforms. Check the destination and ID before writing files. Use the application catalog for shared wrappers, a dedicated repository for independent runtimes and a local directory for private work. Preserve existing IDs and MCP keys.

## 1. Scaffold the Source

Use the `init` MCP tool or CLI:

**From the selected application catalog root**
```sh
pa init <plugin-id> \
  --app-name "<App Name>" \
  --display-name "<Plugin Name>" \
  --target antigravity --target codex-local --target opencode --target claude-code --target cursor \
  --license "MIT OR Apache-2.0"
```

**For a standalone repository**
```sh
pa init <plugin-id> \
  --output-dir /absolute/path/to/your-repo \
  --app-name "<App Name>" \
  --display-name "<Plugin Name>" \
  --target antigravity --target claude-code --target cursor \
  --license "MIT"
```

For upstream-backed plugins (including **Augment & Wrap** wrappers), include `--upstream-provider` (`git`, `local`, `npm`, `pypi`, `cargo`, `go`, `java`, `homebrew`, `release-asset`, `remote-http`), `--upstream-url`, optional `--upstream-ref`, `--upstream-mode`, `--upstream-runner` (`npx`, `uvx`, `brew`, `cargo`, `go`, `java`, `pipx`), and `--risk-tier` (`0`, `1`, or `2`).

Example wrapping a Homebrew CLI / MCP tool:
```sh
pa init <plugin-id> \
  --output-dir /absolute/path/to/your-repo \
  --app-name "<App Name>" \
  --display-name "<Plugin Name>" \
  --target antigravity --target claude-code --target cursor \
  --upstream-provider homebrew --upstream-url "homebrew/core/<formula>" \
  --upstream-mode package --upstream-runner brew --risk-tier 2
```

## 2. Author Components & Declare the Handoff Contract

Populate the planned files (`skills/`, `rules/`, `agents/`, `commands/`, `hooks/`, or `files/scripts/`) and declare every component in `plugin-source.json`:

- Keep `license` accurate (SPDX identifier or explicit redistribution note).
- Keep `supported_platforms` aligned with `targets`.
- Record each cherry-pickable item under `components[]` with `{ id, kind, path, platforms }`.
- When combining multiple external tools in one plugin (**Augment & Wrap**), declare a top-level `upstreams[]` list (each entry with a unique kebab-case `id`, `provider`, `url`, `riskTier`, and optional `ref`, `mode`, `runner`), then attach `"upstream": "<id>"` (or an inline upstream object) on the relevant `components[]` entries. The legacy single `upstream` object remains supported for single-source plugins.
- Use `variants/<target>/` for platform-specific overrides (`append.md`, `frontmatter.json`, or `files/`).
- Never vendor third-party code without explicit license permission; never commit secrets, tokens, or machine-local home paths.

## 3. Validate & Build

```sh
pa validate-contract <plugin-id-or-standalone-path>
pa doctor <path-to-plugin>
pa check --strict <plugin-id> --target <target>
pa build <plugin-id> --target <target>
```

Once `validate-contract` passes, run `doctor` (or the `doctor` MCP tool / `pa doctor`) to verify required local runners (`npx`, `uvx`, `brew`, `cargo`) and env var presence (without exposing secret values). The plugin is then ready to be indexed and managed inside `pa-cockpit`.

## Standalone DevKit

See the [Plugin DevKit](https://github.com/TerraSurya/plugin-agent/blob/main/docs/plugin-devkit.md) for the full walkthrough. In a new project use `pa init hello --standalone --target cursor --license MIT --mcp-lang go --hook-lang sh` if MIT is the intended license. From `hello/` run `pa check . --target cursor --strict`. Executable starters require explicit host registration.
