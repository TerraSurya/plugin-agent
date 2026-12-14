---
name: openplc-factoryio
description: Inspect local OpenPLC project metadata, read Factory I/O simulator status and I/O tags, or capture the simulator window.
---

# OpenPLC and Factory I/O simulation

Use the configured `openplc_factoryio` MCP server for local simulator verification. Ask which project or scene is in scope when several are available.

1. Read simulator status with `factoryio_control` and `action: "status"`. Use `openplc_project` with `action: "summary"` or `"list_pous"` for OpenPLC project metadata.
2. Read signals with `factoryio_tags` and `action: "list"` or `"read"`. Keep the scope to the simulator and the selected project.
3. For a screenshot, run the packaged `scripts/capture-simulator-window.sh` and redirect its PNG output to a new file. It requires exactly one visible Factory I/O window owned by the simulator process.
4. Report the observations, missing dependencies, and any verification that could not run.
