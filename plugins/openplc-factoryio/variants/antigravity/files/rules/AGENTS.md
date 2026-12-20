# OpenPLC & Factory I/O — Commissioning Guardrails

Follow these rules whenever designing, compiling, uploading, debugging, or verifying IEC 61131-3 PLC projects and Factory I/O 3D simulations through `openplc-factoryio`:

1. **Runtime v4 Modbus TCP Addressing Contract:**
   - OpenPLC Runtime v4 exposes writable Modbus Coils (`%QX`) and Holding Registers (`%QW`), whereas `%IX` and `%IW` are read-only to Modbus clients and `%M` is unbacked in standalone Modbus TCP Server mode.
   - Always map:
     - **Factory I/O `BitOutput` (`0..31`, Actuators/Lights/Conveyors):** `%QX0.0` .. `%QX3.7` (`ReadCoils=True`, `BitOutputOffset=0`)
     - **Factory I/O `BitInput` (`32..63`, Sensors/Buttons/Selectors):** `%QX4.0` .. `%QX7.7` (`BitInputOffset=32`)
     - **Factory I/O `NumericOutput` (`0..15`, Displays/Target Registers):** `%QW0` .. `%QW15` (`ReadHoldingRegisters=True`, `NumericOutputOffset=0`)
     - **Factory I/O `NumericInput` (`16..31`, Vision/Analog Sensors):** `%QW16` .. `%QW31` (`NumericInputOffset=16`)
   - Always run `openplc_io_contract(action="sync")` so `project.json`, `devices/configuration.json`, and `devices/servers/modbus_tcp.json` (`0.0.0.0:502`, `qxBits: 64`, `qwCount: 32`) stay synchronized.

2. **Industrial Fail-Safe Polarity (`Stop` & `Emergency stop`):**
   - Factory I/O `Stop` and `Emergency stop` pushbuttons are physically **Normally Closed (`TRUE` when healthy/unpressed, `FALSE` when pressed)**.
   - Use **normal (`default`) series contacts** in Ladder (`contact` with `variant: "default"`) and positive conditions (`Stop_Btn AND EStop_Btn`) in Structured Text. Never invert NC safety inputs with `negated` contacts unless explicitly building an inverted indicator lamp.

3. **Token-Safe Inspection & Scene Isolation:**
   - Never open raw `.ld` ReactFlow JSON files or `.factoryio` XML scenes via `read_file` unless debugging parser internals. Use `openplc_ladder(action="read_dsl")` and `factoryio_scene(action="inspect")` for compact summaries.
   - Never overwrite Factory I/O's built-in `Scenes/` directory. Write custom or cloned `.factoryio` scenes only inside `My Scenes/` or project directories under `OPENPLC_WORKSPACE_ROOT`.

4. **Credential Safety & Test Cleanup:**
   - Never pass `OPENPLC_USER` or `OPENPLC_PASSWORD` inline in shell commands; store them in `~/.config/openplc-factoryio/config.env` (or `${PLUGIN_DATA}/config.env`).
   - Always release forced tags (`factoryio_tags(action="release")` and `openplc_debug(action="close", releaseForces=true)`) after commissioning tests.

5. **Anti-AI-Slop Design & Safety Discipline (`industrial-design` & `scene-layout-and-safety`):**
   - Select **only exact prefab names** from `prefab-catalog.json` (`factoryio_catalog`), chain coordinates from a single anchor (`1 m = 8 units`) using `defaultPositionY`, and disambiguate every multi-instance pin with `pinRenames`.
   - Enclose moving actuators with `Safeguard*` or `LightCurtainEmitter`/`LightCurtainReceiver`, keep `ElectricSwitchboard` and `EmergencyStopButton` outside hazard zones, and choose varied safe topologies (L-cell, U-cell, diverter, mezzanine, AS/RS).
   - Structure non-trivial PLC logic into Safety/Mode, Sequencer/State Machine, Jam/Fault Timers, and Single-Writer Outputs, and verify every new scene visually via `factoryio_screenshot`.
