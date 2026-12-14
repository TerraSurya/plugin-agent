# OpenPLC Runtime v4 Lifecycle & Debugging Reference

## 1. Local Docker Compose Runtime (`/home/surya/Workspace/tools/openplc-runtime`)

- **Service ports:**
  - `8443/tcp` (HTTPS): Runtime v4 API used by `openplc-cli upload` and `openplc-cli debug open`.
  - `502/tcp` (Modbus TCP Server): Used by Factory I/O `ModbusTCPClient`.
- **Start / inspect local container:**
  ```bash
  docker compose -f /home/surya/Workspace/tools/openplc-runtime/docker-compose.yml up -d
  docker logs -f openplc-runtime
  ```
- **First-time user initialization:**
  When `openplc-runtime-data` volume is empty, pass `createUserFirst: true` to `openplc_build_upload(action="upload")` or `openplc_debug(action="open")` so `openplc-cli` provisions the `OPENPLC_USER` / `OPENPLC_PASSWORD` from `config.env` automatically.

---

## 2. `openplc-cli` Exit Codes (`openplc://exit-codes`)

| Code | Meaning | Typical Remediation |
| :--- | :--- | :--- |
| `0` | Success | — |
| `2` | Usage error | Check missing/malformed CLI flags or project path |
| `3` | Not found | Verify `projectPath` or `sessionId` exists |
| `4` | Compile failed | Inspect compiler diagnostics (`external` var mismatch, missing FB instance, syntax error) |
| `5` | Connection failed/lost | Ensure `openplc-runtime` is running and reachable on `OPENPLC_RUNTIME_HOST:8443` |
| `6` | Auth refused | Verify `OPENPLC_USER` / `OPENPLC_PASSWORD` in `~/.config/openplc-factoryio/config.env` |
| `7` | Target error | Check Runtime v4 target state (`devices/configuration.json`) |
| `8` | Timeout | Runtime busy or unreachable; retry with clean build |
| `70` | Internal CLI error | Inspect `stderrSummary` and `~/.config/open-plc-editor/logs` |
| `130` | Interrupted | Bounded simulate or CLI terminated via signal |

---

## 3. Live Debug Symbol Naming & NDJSON Workflow

- **Global I/O & Config Variables:** `Config0:<VariableName>` (e.g., `Config0:Conveyor_Run`, `Config0:Vision_Val`).
- **Local POU Variables / FB State:** `<pouName>:<VariableName>` (e.g., `main:Timer_Delay`, `main:Step_Index`).
- **Session Storage:** Metadata and Unix domain sockets live in `${OPENPLC_USER_DATA}/User/cli-sessions/<sessionId>.{json,sock}`.
- **Safe Session Lifecycle:**
  1. `openplc_debug(action="open", projectPath="...", host="127.0.0.1")`
  2. `openplc_debug(action="list_vars")` to confirm exact symbol spellings
  3. `openplc_debug(action="watch", names=[...], intervalMs=100)` → `openplc_debug(action="poll", since=0)`
  4. `openplc_debug(action="close", releaseForces=true)` on completion or error.
