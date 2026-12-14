---
name: openplc-runtime
description: >-
  Manage OpenPLC Runtime v4 (Docker or native), upload compiled PLC programs
  over HTTPS :8443, run bounded headless simulations, and operate live NDJSON
  Unix-socket debugging sessions (list_vars, read, force, unforce, watch, poll).
  Use when deploying, starting/stopping, or live-debugging PLC programs.
---

# OpenPLC Runtime v4 Operator (`openplc-runtime`)

Deploy, run, and live-debug IEC 61131-3 programs on **OpenPLC Runtime v4** (`https://127.0.0.1:8443` + Modbus TCP `:502`) via `openplc_build_upload` and `openplc_debug`.

## Runtime Startup & Credentials

- **Local Docker Compose Runtime:** Usually located at `/home/surya/Workspace/tools/openplc-runtime/docker-compose.yml` exposing `8443:8443` (HTTPS Runtime API) and `502:502` (Modbus TCP Server).
- Check readiness with `sh <plugin-root>/scripts/check-stack.sh` or `openplc_build_upload(action="devices")`.
- **Credentials:** Configure `OPENPLC_USER` and `OPENPLC_PASSWORD` in `~/.config/openplc-factoryio/config.env` (see `config.env.example`). Never pass credentials inline on CLI commands.
- For a brand-new Runtime v4 container with no user created yet, pass `createUserFirst: true` on the first `upload` or `debug open` call.

## Standard Runtime & Debug Workflows

### 1. Upload & Run on OpenPLC Runtime v4
```text
openplc_build_upload(
  action="upload",
  projectPath="/home/surya/Workspace/<plc_project>",
  target="OpenPLC Runtime v4",
  host="127.0.0.1",
  stopRunning=true
)
```
- `stopRunning: true` passes `--yes` so a currently running PLC is stopped cleanly before flashing the new program.

### 2. Bounded Offline Simulation (`simulate`)
When Runtime v4 is offline or you want to sanity-check logic standalone without Modbus I/O:
- Call `openplc_build_upload(action="simulate", projectPath="...", durationMs=5000)` (capped `500..30000` ms so it never hangs).

### 3. Live NDJSON Debug Session (`openplc_debug`)
1. **Open session:** `openplc_debug(action="open", projectPath="...", host="127.0.0.1", uploadIfNeeded=false)` → returns `sessionId`.
2. **Discover debug symbols:** `openplc_debug(action="list_vars", filter="...")`.
   - **Naming convention:** Global variables use `Config0:<VarName>`; POU local variables use `<pouName>:<VarName>` (e.g., `main:Step_State`).
3. **Read / Watch / Poll:**
   - One-shot read: `openplc_debug(action="read", names=["Config0:Conveyor_Run", "main:T_Delay"])`.
   - Continuous watch: `openplc_debug(action="watch", names=[...], intervalMs=100)` followed by `openplc_debug(action="poll", since=0)`.
4. **Force / Unforce (Commissioning Only):**
   - Force: `openplc_debug(action="force", name="Config0:Conveyor_Run", value="true")`.
   - Release: `openplc_debug(action="unforce", name="Config0:Conveyor_Run")`.
5. **Always close cleanly:** `openplc_debug(action="close", releaseForces=true)` when done.

## Detailed Reference

- Runtime v4 Docker troubleshooting, CLI exit codes (`0, 2..8, 70, 130`), and NDJSON socket protocol details: [runtime-lifecycle-and-debugging.md](./references/runtime-lifecycle-and-debugging.md)
