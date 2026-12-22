## Codex Local Setup

This Codex local package exposes the `figcraft` stdio MCP server through `scripts/run-figcraft-codex.sh`, which runs:

```sh
figcraft-cli mcp --when-closed headless \
  --automation-read-root "$read_root" \
  --automation-write-root "$write_root"
```

- Set `ARTCRAFT_READ_ROOT` and `ARTCRAFT_WRITE_ROOT` (or `FIGCRAFT_READ_ROOT` and `FIGCRAFT_WRITE_ROOT`) as existing absolute directories to override the confined file roots.
- When omitted, the launcher defaults to `~/Documents/ArtCraft/Agents` if that directory exists, otherwise the current working directory.
- Ensure `figcraft-cli` is available on `PATH`. If FigCraft Desktop is open with *Preferences › AI agents* enabled and its agent folders lie inside those roots, tool calls drive the live window; otherwise they run in a headless in-process session.
