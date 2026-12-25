---
name: create-plugin
description: Scaffold a canonical or standalone plugin emitting the extended plugin-source.json handoff contract for pa-cockpit and multi-platform builds.
---

# Create a Plugin

Run `plan-plugin` first to confirm scope, component mix, upstream strategy, and target platforms. This skill creates either a monorepo plugin (`plugins/<id>/`) or a **standalone plugin repository** that `pa-cockpit` can import directly.

## 1. Scaffold the Source

Use the `init` MCP tool or CLI:

**Inside the `plugin-agent` monorepo:**
```sh
python3 tools/plugin_builder.py init <plugin-id> \
  --app-name "<App Name>" \
  --display-name "<Plugin Name>" \
  --target antigravity --target codex-local --target opencode --target claude-code --target cursor \
  --license "MIT OR Apache-2.0"
```

**Inside a standalone repository:**
```sh
python3 tools/plugin_builder.py init <plugin-id> \
  --output-dir /absolute/path/to/your-repo \
  --app-name "<App Name>" \
  --display-name "<Plugin Name>" \
  --target antigravity --target claude-code --target cursor \
  --license "MIT"
```

For upstream-backed plugins (including **Augment & Wrap** wrappers), include `--upstream-provider` (`git`, `local`, `npm`, `pypi`, `cargo`, `homebrew`, `release-asset`, `remote-http`), `--upstream-url`, optional `--upstream-ref`, `--upstream-mode`, `--upstream-runner` (`npx`, `uvx`, `brew`, `cargo`, `pipx`), and `--risk-tier` (`0`, `1`, or `2`).

Example wrapping a Homebrew CLI / MCP tool:
```sh
python3 tools/plugin_builder.py init <plugin-id> \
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
python3 tools/plugin_builder.py validate-contract <plugin-id-or-standalone-path>
python3 tools/plugin_builder.py doctor <plugin-id-or-standalone-path>
python3 tools/plugin_builder.py check <plugin-id> --target <target>
python3 tools/plugin_builder.py build <plugin-id> --target <target>
```

Once `validate-contract` passes, run `doctor` (or the `doctor` MCP tool / `pa doctor`) to verify required local runners (`npx`, `uvx`, `brew`, `cargo`) and env var presence (without exposing secret values). The plugin is then ready to be indexed and managed inside `pa-cockpit`.
