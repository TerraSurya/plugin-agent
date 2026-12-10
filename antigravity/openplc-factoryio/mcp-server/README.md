# OpenPLC v4 + Factory I/O MCP Server

Model Context Protocol (`stdio`) server enabling AI coding agents to design, compile, upload, debug, and visually verify full industrial automation projects across **OpenPLC Editor v4.4.0** (Ladder `.ld` & Structured Text `.st`), **OpenPLC Runtime v4** (Docker Modbus TCP Server), and **Factory I/O v2.5.10** (3D simulation + Modbus TCP Client + Web API + X11 visual capture).

---

## Demo & Visual Overview

### 1. Automated Warehouse (AS/RS 54-Slot Crane)
- **Ladder Logic (62 rungs)**: Start/Stop/E-Stop (NC) safety latch, `Auto` mode (sequential Store into rack slots `1..54`), `Manual` mode (LIFO Retrieve to `Target_Pos = 55` & `Unload Conveyor` → `Exit Conveyor` → `Remover`), strict 2-phase `Moving_X`/`Moving_Z` travel handshake, `T_Emit_Cooldown` (`TOF 6s`), `CTUD` 54-slot counter, and 2 added `DigitalDisplay`s (`Display Slot`, `Display Stored`).
- **Demo Video**: [automated_warehouse_demo.mp4](docs/media/automated_warehouse_demo.mp4) (`38s`, 1200×768 H.264)
- **Full Ladder Diagram**: [automated_warehouse_ladder_full.png](docs/media/automated_warehouse_ladder_full.png) (all 62 rungs, `1888×16798`)

![Automated Warehouse Demo](docs/media/automated_warehouse_demo.gif)

![Automated Warehouse Overview](docs/media/automated_warehouse_overview.png)

---

### 2. Sorting Station (Color/Material Sorting + Counters)
- **Ladder Logic (39 rungs)**: Start/Stop/E-Stop (NC) + Reset controls, `Vision_Val` range sorting (`1..3` Blue → Lane 1, `4..6` Green → Lane 2, `7..9` Metal → Lane 3), `T_Clear_Blade` (`450ms`), 3× `CTU` per-lane counters, `ADD` total counter, and 4 `DigitalDisplay`s (`Counter 1..3` + added `Counter Total`).
- **Demo Video**: [sorting_station_demo.mp4](docs/media/sorting_station_demo.mp4) (`24s`, 1200×768 H.264)
- **Full Ladder Diagram**: [sorting_station_ladder_full.png](docs/media/sorting_station_ladder_full.png) (all 39 rungs, `1888×6266`)

![Sorting Station Demo](docs/media/sorting_station_demo.gif)

![Sorting Station Overview](docs/media/sorting_station_overview.png)

---

### 3. OpenPLC Editor v4 Ladder Program GUI
Generated `.ld` programs open natively in OpenPLC Editor v4.4.0 with ReactFlow layout, rungs, function blocks (`TON`, `TOF`, `CTU`, `CTUD`, `ADD`, `MOVE`, `GT`, `GE`, `LE`, `EQ`), and global/external variable bindings.

![OpenPLC Editor Ladder GUI](docs/media/openplc_ladder_overview.png)

- Full captures: [Automated Warehouse Full Ladder (62 rungs)](docs/media/automated_warehouse_ladder_full.png) · [Sorting Station Full Ladder (39 rungs)](docs/media/sorting_station_ladder_full.png)

---

## Hybrid Architecture

```mermaid
flowchart LR
    Agent["AI Agent (MCP Client)"] -->|stdio JSON-RPC| MCP["openplc-factoryio-mcp"]
    MCP -->|"openplc-cli --json + NDJSON Unix sock"| Editor["OpenPLC Editor v4.4.0 CLI / Debugger"]
    MCP -->|".ld / .st / project.json"| PLCFiles["PLC Project Workspace"]
    Editor -->|"Compile + Upload (:8443 HTTPS)"| Runtime["OpenPLC Runtime v4 (Docker)\nModbus TCP Server :502"]
    MCP -->|".factoryio XML (67 Prefabs + Cloner)"| FIO["Factory I/O v2.5.10 (Wine + DXVK)\nModbus TCP/IP Client"]
    MCP -->|"HTTP API (:7410)"| FIO
    MCP -->|"xdotool + maim (X11 PNG)"| FIO
    FIO <-->|"Modbus TCP/IP :502\nCoils %QX0..7 + Registers %QW0..31"| Runtime
```

See [docs/architecture.md](docs/architecture.md) for protocol rules and I/O buffer layout, and [docs/experiments.md](docs/experiments.md) for test logs.

---

## MCP Tools & Resources

### OpenPLC Tools (6)
| Tool | Purpose |
| :--- | :--- |
| `openplc_project` | Create, inspect I/O image, summarize, or list POUs in an OpenPLC v4 project |
| `openplc_ladder` | Compile declarative rung DSL (`TON`, `TOF`, `CTU`, `CTUD`, `ADD`, `MOVE`, `EQ`/`GE`/`LE`/`GT`, `SET`/`RESET`, parallel branches) → `.ld` (`validateCompile` supported) + low-token summary |
| `openplc_st` | Read/write Structured Text (`.st`) POUs and compile-validate |
| `openplc_io_contract` | Validate and sync `%QX`/`%QW` globals + `modbus_tcp.json` (`0.0.0.0:502`, `qxBits: 64`, `qwCount: 32`) |
| `openplc_build_upload` | Compile, upload via Runtime v4 HTTPS API (`:8443`), discover devices, or run bounded headless simulation |
| `openplc_debug` | Live PLC debug session over NDJSON Unix socket (`open`, `list_vars`, `read`, `force`, `unforce`, `watch`, `poll`, `close`) |

### Factory I/O Tools (5)
| Tool | Purpose |
| :--- | :--- |
| `factoryio_catalog` | List and inspect the 67 built-in object prefabs extracted from Factory I/O scenes |
| `factoryio_scene` | Inspect `.factoryio` XML or create/clone scenes (`baseScenePath`, `emitterParts`, `clearForcedValues`, `ModbusTCPClient` bindings) |
| `factoryio_control` | Manage `auto.cfg` and launch/restart/stop Factory I/O cleanly with Modbus auto-connect |
| `factoryio_tags` | Read, force, release, and write live tags via Factory I/O Web API (`http://127.0.0.1:7410`) |
| `factoryio_screenshot` | Capture live Factory I/O X11 window screenshot (`image/png`) for visual verification |

### MCP Resources (3)
- `openplc://exit-codes` — OpenPLC CLI exit codes
- `openplc://addressing-rules` — OpenPLC Runtime v4 Modbus `%QX` / `%QW` addressing rules
- `factoryio://prefab-summary` — Summary of the 67 Factory I/O prefabs

---

## Runtime v4 Modbus Addressing Contract

OpenPLC Runtime v4 compiler requires Modbus-backed variables to reside in writable segments (`%QX`, `%QW`) rather than unbacked `%IX`/`%IW` or `%M`. Factory I/O (`ModbusTCPClient`) exchanges I/O via:

| Factory I/O Role | Modbus Offset | OpenPLC Segment | Direction |
| :--- | :--- | :--- | :--- |
| `BitOutput` (Actuators, Conveyors, Lights) | `BitOutputOffset = 0` (`0..31`) | `%QX0.0 .. %QX3.7` | PLC → Factory I/O (`ReadCoils=True`) |
| `BitInput` (Sensors, Buttons, Selectors) | `BitInputOffset = 32` (`32..63`) | `%QX4.0 .. %QX7.7` | Factory I/O → PLC |
| `NumericOutput` (Displays, Crane Target) | `NumericOutputOffset = 0` (`0..15`) | `%QW0 .. %QW15` | PLC → Factory I/O (`ReadHoldingRegisters=True`) |
| `NumericInput` (Vision, Analog Sensors) | `NumericInputOffset = 16` (`16..31`) | `%QW16 .. %QW31` | Factory I/O → PLC |

---

## Quick Start

### Prerequisites
- Linux x86_64 with X11 (`xdotool`, `maim` for screenshots), Node.js 22+
- OpenPLC Editor v4.4.0 AppImage + `openplc-cli` wrapper
- OpenPLC Runtime v4 Docker container (`0.0.0.0:502->502/tcp`, `0.0.0.0:8443->8443/tcp`)
- Factory I/O v2.5.10 (Portable via Wine + DXVK)

### Install & Build
```bash
git clone https://github.com/setyanoegraha/openplc-factoryio-mcp.git
cd openplc-factoryio-mcp
npm install
npm run build
npm test
```

### Configure Environment & MCP Client
Copy `.env.example` and register the `stdio` server in your MCP client config:

```json
{
  "mcpServers": {
    "openplc-factoryio": {
      "command": "node",
      "args": ["/path/to/openplc-factoryio-mcp/dist/index.js"],
      "env": {
        "OPENPLC_USER": "your_runtime_user",
        "OPENPLC_PASSWORD": "your_runtime_password",
        "OPENPLC_RUNTIME_HOST": "127.0.0.1",
        "OPENPLC_WORKSPACE_ROOT": "/home/your_user/Projects"
      }
    }
  }
}
```

> Security note: Credentials (`OPENPLC_USER`, `OPENPLC_PASSWORD`) are passed strictly via child-process environment variables to `openplc-cli`, never via CLI `--credentials` flags or shell interpolation.

### Why OpenPLC Runtime v4 Docker (vs Built-in Simulator)?
- **Built-in `OpenPLC Simulator`** runs **in-process** inside OpenPLC Editor/CLI (`openplc-cli simulate`), lacks the `:8443` HTTPS Runtime API (`upload`, `START`/`STOP`, runtime debug), and on Linux a non-root desktop process cannot bind privileged Modbus TCP port `502` (`< 1024`) by default.
- **OpenPLC Runtime v4** (`ghcr.io/autonomy-logic/openplc-runtime:latest`) runs persistently in the background, exposes HTTPS `:8443` + Modbus TCP `:502` (`0.0.0.0:502->502/tcp`) for Factory I/O even when the Editor is closed, and uses `--cap-add=SYS_NICE --cap-add=SYS_RESOURCE` for real-time scan cycles.
- **Docker is not strictly mandatory**: any reachable OpenPLC Runtime v4 (e.g., native Linux install or another host/VM) works by pointing `OPENPLC_RUNTIME_HOST` and Factory I/O `ModbusTCPClient` to that host.

### MCP Client & Harness Compatibility
- Built on standard `@modelcontextprotocol/sdk` `StdioServerTransport` (`node dist/index.js`) with no client-specific lock-in. Any MCP client supporting `stdio` servers (`Antigravity / agy`, `OpenCode`, `oh-my-pi / omp`, `Claude Code`, `Cursor`, etc.) can connect using its `stdio` config format and `.env` overrides (`OPENPLC_WORKSPACE_ROOT`, `FACTORYIO_PREFIX_DOCS`, `OPENPLC_CLI_BIN`, `FACTORYIO_DIR`).
- **Multimodal & Resources notes**: `factoryio_screenshot` returns `image/png` (`type: "image"`), which requires vision support; the other 10 text/JSON tools work on text-only clients. Clients that ignore MCP `resources` still work normally via `openplc_io_contract` and `factoryio_catalog`.
- **Tested scope**: Live E2E has been verified on **Linux x86_64 (X11)** with **Antigravity (`agy`)**; other harnesses (`opencode`, `omp`) and Windows hosts are not yet live-tested.

---

## Repository Structure

```text
.
├── src/
│   ├── config.ts                  # Env config + path traversal containment
│   ├── index.ts                   # MCP server (11 tools, 3 resources)
│   ├── openplc/                   # CLI wrapper, NDJSON debugger, I/O contract, Ladder DSL compiler
│   └── factoryio/                 # 67-prefab catalog, scene XML builder/cloner, Web API & X11 capture
├── scripts/extract-prefabs.ts     # Prefab extractor from built-in Factory I/O scenes
├── tests/mcp.test.ts              # Unit tests (node:test)
├── examples/
│   ├── plc/                       # conveyor_mcp_demo, sorting_station_plc, automated_warehouse_plc
│   ├── scenes/                    # mcp_live_demo, sorting_station_full, automated_warehouse_full
│   └── scripts/                   # Portable E2E verification scripts
└── docs/
    ├── architecture.md
    ├── experiments.md
    └── media/                     # Recorded MP4 demos, GIF previews, screenshots
```

## Verification Summary
- **MCP Unit Tests**: `npm test` — **7/7 pass** (`assertContainedPath`, `validateIoContract`, `buildLadderPouFile`, `buildAndWriteScene`, `sendDebugSocketRequest`, `baseScenePath` cloning, `clearForcedValues`).
- **Sorting Station E2E**: Start/Stop (NC)/Emergency Stop (NC)/Reset, Blue/Green/Metal sorting, 3 lane counters + total counter synced between PLC and 4 `DigitalDisplay`s.
- **Automated Warehouse E2E**: **4-pallet continuous Store (`0 -> 4`) + LIFO Retrieve (`4 -> 0`) + Stop/E-Stop/Reset**, verified exit `0`.
