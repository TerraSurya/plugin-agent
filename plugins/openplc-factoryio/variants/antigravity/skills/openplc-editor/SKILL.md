---
name: openplc-editor
description: >-
  Create, configure, and compile IEC 61131-3 PLC projects (Ladder Diagram .ld
  and Structured Text .st) with OpenPLC Editor v4.4.0 CLI and Modbus TCP I/O
  contracts. Use when scaffolding OpenPLC projects, writing Ladder rungs or ST
  code, syncing %QX/%QW global variables, or validating compilation.
---

# OpenPLC Editor v4 Operator (`openplc-editor`)

Design, edit, and compile IEC 61131-3 automation projects (`ld`, `st`, `fbd`, `sfc`, `il`) using **OpenPLC Editor v4.4.0** (`openplc-cli`) and the `openplc-factoryio` MCP server.

## Prerequisites & Local Discovery

- **CLI Binary:** `/home/surya/.local/bin/openplc-cli` (or `OPENPLC_APPIMAGE_PATH` with `--cli`).
- **Editor User Data:** `~/.config/open-plc-editor` (`OPENPLC_USER_DATA`).
- **Workspace Containment:** All `projectPath` arguments must stay inside `OPENPLC_WORKSPACE_ROOT` (defaults to `~/Workspace`).
- Run `sh <plugin-root>/scripts/check-stack.sh` if CLI discovery fails.

## Standard Project Workflow

1. **Create or Inspect Project (`openplc_project`):**
   - Create a Ladder or ST project: `openplc_project(action="create", projectPath="...", name="my_plc", language="ld", interval="T#20ms")`.
   - Note: `openplc-cli create <name> --path <parentDir>` writes `<parentDir>/<name>/project.json`.
   - Inspect existing projects concisely via `openplc_project(action="summary")` or `action="list_pous"` (never dump huge `.ld` files directly with `read_file`).

2. **Synchronize Modbus I/O Contract (`openplc_io_contract`):**
   - Validate and write `project.json` globals + `devices/configuration.json` (`OpenPLC Runtime v4`) + `devices/servers/modbus_tcp.json` (`0.0.0.0:502`, `qxBits: 64`, `qwCount: 32`).
   - Reserve `%QX0.0..%QX3.7` for `BitOutput` (actuators), `%QX4.0..%QX7.7` for `BitInput` (sensors/buttons), `%QW0..%QW15` for `NumericOutput`, and `%QW16..%QW31` for `NumericInput`.

3. **Author PLC Logic (`openplc_ladder` / `openplc_st`):**
   - **Ladder (`.ld`):** Use `openplc_ladder(action="write_dsl", validateCompile=true)` with declarative `variables` (`external` for global `%QX`/`%QW` tags, `local` for internal BOOLs/INTs and FB instances like `TON`, `TOF`, `CTU`, `CTUD`, `R_TRIG`, `F_TRIG`) and `rungs`.
   - Read existing Ladder logic concisely with `openplc_ladder(action="read_dsl")`.
   - **Structured Text (`.st`):** Use `openplc_st(action="write", pouKind="program", pouName="main", ext="st", content="...")`, followed by `openplc_build_upload(action="compile")`.

4. **Verify Compilation & I/O Image:**
   - Run `openplc_build_upload(action="compile", projectPath="...", target="OpenPLC Runtime v4")`.
   - Check mapped memory buffers with `openplc_project(action="inspect_image", verbose=true)`.
   - Consult `openplc://exit-codes` and `openplc://addressing-rules` if compilation or addressing fails.

## Critical Authoring Rules

- **Declare `external` variables inside the POU** for every global variable defined in `project.json`.
- **Single-Writer Coil Rule:** Never drive the same `%QX` output coil with multiple normal `( )` coils across separate rungs (last rung wins and overwrites earlier rungs). Combine conditions with `parallel` OR branches or use explicit `set`/`reset` latching coils with well-ordered priority.
- **Safety Polarity:** Model Factory I/O `Stop` and `Emergency stop` buttons as **Normally Closed (`default` contact)** in series with latch logic.

## Detailed Reference

- Ladder DSL schema (`contact`, `coil`, `parallel`, `block`), supported IEC function blocks, and ST template patterns: [ladder-dsl-and-st-guide.md](./references/ladder-dsl-and-st-guide.md)
