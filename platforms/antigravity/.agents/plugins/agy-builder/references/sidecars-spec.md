# Antigravity UI Sidecars Specification

> **Verification Status Note:**
> - **Verified empirically** against `agy` CLI `1.5.25` (`agy plugin validate --strict --json`) and local working plugin `orchestra-platform` (`2026-12-08`).
> - Public web docs for `sidecars.md` describe managed background daemons & auxiliary UI sidecars; fields not explicitly enumerated in a published JSON Schema are marked below so agents avoid guessing undocumented options.

---

## 1. Directory & Placement

- Place each sidecar in its own subdirectory under `sidecars/`:
  ```text
  <plugin-root>/
  └── sidecars/
      └── <sidecar-id>/
          ├── sidecar.json    # Required sidecar manifest
          ├── index.html      # If has_web_ui: true
          ├── preload.js      # Optional preload script
          ├── styles.css
          └── app.js
  ```
- **Do NOT add a `sidecars` key in `plugin.json`:** `plugin.json` enforces `additionalProperties: false`. Sidecars are discovered automatically from `sidecars/<sidecar-id>/sidecar.json`.

---

## 2. Verified `sidecar.json` Fields

Observed in production Antigravity plugins validated with `agy plugin validate --strict --json` (`findings: []`):

```json
{
  "command": "python3",
  "args": ["-m", "http.server", "0"],
  "restart_policy": "on-failure",
  "display_name": "My Sidecar",
  "description": "Aux pane status dashboard for My Plugin.",
  "has_web_ui": true,
  "agent_permissions": {
    "allows_user_interactions": false
  },
  "sandbox": {
    "read_only_paths": [
      "${HOME}/.local/share/my-plugin"
    ]
  },
  "ui_config": {
    "display_name": "My Sidecar",
    "views": [
      {
        "path": "/",
        "entrypoint": "SIDECAR_UI_ENTRYPOINT_AUX_PANE",
        "title": "My Sidecar",
        "show_in_toolbar": true
      }
    ]
  }
}
```

### Field Notes & Compatibility Boundaries
- `command` (string, required): Executable path or binary name.
- `args` (string[], optional): CLI arguments.
- `restart_policy` (string, verified values: `"always"`, `"on-failure"`, `"never"` — treat other enum values as *unverified*).
- `display_name` / `description` (string): Human-readable metadata.
- `has_web_ui` (boolean): Enables Aux Pane / Web UI hosting.
- `ui_config.views[].entrypoint`: Verified value `SIDECAR_UI_ENTRYPOINT_AUX_PANE` (additional entrypoint enum variants beyond `AUX_PANE` are *unverified* unless confirmed in `https://antigravity.google/docs/sidecars.md`).
- **Chat Deep Link:** `[Label](sidecar://<plugin-dir>/<sidecar-id>/)` opens the Aux Pane view.
- **Note on MCP Apps vs Sidecars:** Prefer **MCP Apps (`ui://`)** when you only need interactive UI driven by MCP tool calls (zero daemon management). Use **Sidecars** only when you need a persistent background daemon or continuous local watcher.
