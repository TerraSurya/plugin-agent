# OpenPLC & Factory I/O Plugin (`openplc-factoryio`)

Google Antigravity plugin for end-to-end industrial automation engineering across **OpenPLC Editor v4.4.0** (Ladder `.ld` & Structured Text `.st`), **OpenPLC Runtime v4** (HTTPS `:8443` + Modbus TCP `:502`), and **Factory I/O v2.5.10** (3D simulation + Web API `:7410` + live window screenshot capture).

Powered by [`setyanoegraha/openplc-factoryio-mcp`](https://github.com/setyanoegraha/openplc-factoryio-mcp) (`11` MCP tools, `3` MCP resources).

---

## Included Components

- **Bundled MCP Server (`mcp-server/` + `mcp_config.json` + `scripts/run-mcp.sh`):**
  - **OpenPLC Tools (6):** `openplc_project`, `openplc_ladder`, `openplc_st`, `openplc_io_contract`, `openplc_build_upload`, `openplc_debug`
  - **Factory I/O Tools (5):** `factoryio_catalog`, `factoryio_scene`, `factoryio_control`, `factoryio_tags`, `factoryio_screenshot` (supports X11 `maim`, XWayland ImageMagick `import`, and Wayland `grim`)
  - **MCP Resources (3):** `openplc://exit-codes`, `openplc://addressing-rules`, `factoryio://prefab-summary`
- **Skills (`skills/`):**
  - `openplc-editor` — Project scaffolding, `%QX`/`%QW` contract sync, Ladder DSL & ST authoring, headless compile
  - `openplc-runtime` — Runtime v4 Docker/native lifecycle, upload (`:8443`), bounded simulate, live NDJSON socket debug
  - `factory-io` — 67-prefab catalog, `.factoryio` XML scene builder/cloner, `auto.cfg` launch, live Web API tags, visual PNG verification
- **Guardrails (`rules/AGENTS.md`):** Modbus `%QX`/`%QW` addressing rules, Normally-Closed (`Stop`/`Emergency stop`) safety polarity, token-safe inspection, and credential hygiene.
- **Subagent (`agents/plc-commissioning-auditor.md`):** Read-only I/O parity and safety logic auditor.

---

## Quick Setup

1. **Check local stack readiness:**
   ```bash
   sh /home/surya/Workspace/projects/plugin-agent/antigravity/openplc-factoryio/scripts/check-stack.sh
   ```
2. **Configure OpenPLC Runtime v4 credentials (for `upload` & `openplc_debug`):**
   ```bash
   mkdir -p ~/.config/openplc-factoryio
   cp /home/surya/Workspace/projects/plugin-agent/antigravity/openplc-factoryio/config.env.example \
      ~/.config/openplc-factoryio/config.env
   # Edit ~/.config/openplc-factoryio/config.env with your OPENPLC_USER and OPENPLC_PASSWORD
   ```
3. **Start OpenPLC Runtime v4 (if using local Docker Compose):**
   ```bash
   docker compose -f /home/surya/Workspace/tools/openplc-runtime/docker-compose.yml up -d
   ```
4. **Manage in Antigravity:** Open [openplc-factoryio](customization://openplc-factoryio).

---

## Runtime v4 ↔ Factory I/O Modbus Addressing Cheat-Sheet

| Factory I/O Role | Modbus Offset | OpenPLC Address | Direction |
| :--- | :--- | :--- | :--- |
| `BitOutput` (Actuators, Conveyors, Lights) | `0..31` | `%QX0.0` .. `%QX3.7` | PLC → Factory I/O |
| `BitInput` (Sensors, Buttons, Selectors) | `32..63` | `%QX4.0` .. `%QX7.7` | Factory I/O → PLC |
| `NumericOutput` (Displays, Target Pos) | `0..15` | `%QW0` .. `%QW15` | PLC → Factory I/O |
| `NumericInput` (Vision, Analog Sensors) | `16..31` | `%QW16` .. `%QW31` | Factory I/O → PLC |
