# OpenCode v1 vs v2 Migration & Verified Host Notes (`opencode v2.4.5`)

## 1. v1 vs v2 API Differences
- **Plugin Package:** Modern OpenCode v2 plugins use **`@opencode/plugin`** with `Plugin.define({ id, setup })`. Older v1 plugins used `@opencode-ai/plugin`; flag `@opencode-ai/plugin` when targeting OpenCode v2.
- **Config Plugins Key:** OpenCode v2 uses plural **`"plugins": [...]`** in `opencode.json` (v1 used singular `"plugin"`).

## 2. Verified `opencode v2.4.5` Runtime Behavior (2026-12-08)
- **Headless `*.env*` `ask` Trap:** Built-in `build` and `plan` agents default `read` on `*.env*` to `"ask"`, which hangs non-interactive `opencode run` calls. Always configure explicit `"*.env*": "deny"` rules in `permission.read` for automated/headless bundles.
- **`opencode run` Flags:** No `--quiet` or `--dir` flag; set process `cwd` directly and pass `--standalone --archived --agent <name> --format json` for isolated runs.
- **Sandbox Note:** Running `opencode` in a read-only filesystem sandbox fails on `~/.local/share/opencode/log` unless `XDG_DATA_HOME`, `XDG_STATE_HOME`, and `XDG_CONFIG_HOME` point to writable paths (and background service port binding requires network/localhost bind access).
