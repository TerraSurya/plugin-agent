---
name: factory-io
description: >-
  Build, clone, inspect, and automate Factory I/O v2.5.10 3D industrial scenes
  under Wine, configure Modbus TCP/IP client bindings and auto.cfg, read/force
  live tags via HTTP Web API :7410, and capture window screenshots for visual
  verification. Use for any Factory I/O scene or simulation task.
---

# Factory I/O 3D Simulation Operator (`factory-io`)

Design, inspect, launch, and commission **Factory I/O v2.5.10** scenes connected to **OpenPLC Runtime v4** via Modbus TCP/IP (`127.0.0.1:502`).

## Local Wine & Path Layout

- **Launcher:** `/home/surya/Workspace/tools/factory-io/run-factory-io.sh` (`FACTORYIO_BIN`)
- **App & Built-in Scenes:** `/home/surya/Workspace/tools/factory-io/app/Factory IO/Scenes` (`FACTORYIO_DIR`)
- **User Docs & `auto.cfg`:** `/home/surya/Workspace/tools/factory-io/pfx/drive_c/users/$USER/Documents/Factory IO` (`FACTORYIO_PREFIX_DOCS`)
- **Custom Writes (`My Scenes` or `OPENPLC_WORKSPACE_ROOT`):** Never overwrite built-in `Scenes/`; write cloned or newly built `.factoryio` files to `My Scenes/` or your project directory.

## Standard Commissioning Workflow

### 1. Discover Scenes & 3D Prefabs (`factoryio_catalog`)
- List built-in and user scenes: `factoryio_catalog(action="list_scenes")`.
- Search the 67 extracted 3D prefabs: `factoryio_catalog(action="list_prefabs", filter="conveyor")` and `factoryio_catalog(action="prefab_detail", prefabName="RollerConveyor4M")`.

### 2. Inspect, Build, or Clone Scenes (`factoryio_scene`)
- Inspect any scene concisely: `factoryio_scene(action="inspect", scenePath="...")` (lists objects, pin names, `EmitterParts`, `Camera`, and `ModbusTCPClient` bindings).
- **Clone & extend a built-in scene (Recommended for standard scenarios like Sorting Station or Automated Warehouse):**
  - Pass `baseScenePath` pointing to a built-in `.factoryio` scene, optionally append objects (e.g., `DigitalDisplay`), toggle `emitterParts`, set `clearForcedValues: true` (clears stale `UseForcedValue="True"` flags), and declare `modbusBindings` with `pointIoOffset: { bitOutput: 0, bitInput: 32, numericOutput: 0, numericInput: 16 }`, `readCoils: true`, `readHoldingRegisters: true`.
- **Build from scratch:** Supply `objects[]` (`prefabName`, `position`, `yaw` in `{0, 90, 180, 270}`, `pinRenames`) and `modbusBindings[]`.

### 3. Launch / Restart with `auto.cfg` (`factoryio_control`)
- Check process & Web API status: `factoryio_control(action="status")`.
- Start or restart with a target scene in Run mode and Modbus auto-connect:
  ```text
  factoryio_control(
    action="restart_scene",
    scenePath="...",
    startInRunMode=true,
    enableWebServer=true,
    modbusHost="127.0.0.1",
    modbusPort=502
  )
  ```
- Writes `auto.cfg` (converting Linux paths to Wine `Z:\...`) and waits up to `15s` for `http://127.0.0.1:7410`.

### 4. Interact with Live Tags & Visual Verification (`factoryio_tags` & `factoryio_screenshot`)
- List/read tags: `factoryio_tags(action="list")` or `action="read", items=[{name: "Start"}]`.
- Pulse/force/release/fault tags: `write`, `force`, `release`, `fault_off`, `fault_on`.
  - **Trial/Edition fallback:** If Web API returns `HTTP 403` (Ultimate license required for Web API writes), inspect and force I/O via `openplc_debug` instead.
- Capture live screenshot: `factoryio_screenshot()` (automatically uses `maim`, ImageMagick `import`, or Wayland `grim`).
- **Always release forced tags** before finishing: `factoryio_tags(action="release", items=[...])`.

## Detailed Reference

- Modbus offset mapping (`BitOutput=0`, `BitInput=32`, `NumericOutput=0`, `NumericInput=16`), `auto.cfg` directives, and scene cloning tips: [scene-prefabs-and-commissioning.md](./references/scene-prefabs-and-commissioning.md)
