---
name: openplc-factoryio
description: Use when a local Codex session needs to inspect an OpenPLC project, read Factory I/O simulation status or I/O tags, or capture the simulator window.
---

# OpenPLC and Factory I/O simulation

Use the `openplc_factoryio` MCP server from the local Codex executor. Ask which project or scene is in scope when several are available.

1. Inspect the current simulator through `factoryio_control` with `action: "status"`. For project inspection, use `openplc_project` with `summary` or `list_pous`. Report observed status and identify missing dependencies or unreachable endpoints.
2. Read simulation signals through `factoryio_tags` with `action: "list"` or `"read"`. Keep the first check to status, project metadata and tag reads. Start a simulator or change a scene only when requested. Keep this workflow away from live control hardware, project uploads, and forced I/O.
3. If Factory I/O is running, use the package script `scripts/capture-simulator-window.sh` and write its PNG output to a new file. It requires exactly one visible simulator window. The upstream MCP screenshot tool can fall back to the full desktop, so use the scoped script for a simulator screenshot.
4. Report what was observed and what remains unverified. This workflow targets simulator verification in a local lab.
