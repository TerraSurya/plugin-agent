---
name: industrial-design
description: >-
  Design high-craft, realistic Factory I/O 3D industrial cells and modular
  OpenPLC IEC 61131-3 control architectures without AI slop (floating parts,
  clipping conveyors, empty voids, or spaghetti Ladder/ST). Use before building
  new Factory I/O scenes from scratch or architecting multi-step PLC programs.
---

# Industrial Automation Design (`industrial-design`)

Follow this discipline whenever designing a **Factory I/O 3D scene** or **OpenPLC IEC 61131-3 program** so the result looks engineered, grounded, and maintainable rather than generated from arbitrary guesses.

## 1. Factory I/O 3D Layout Discipline (Anti-AI-Slop)

### A. Anchor-and-Chain Voxel Math (`1 unit = 0.125 m`, `1 m = 8 units`)
- Never guess `x, y, z` coordinates independently for each object. Pick one **origin anchor** (e.g. `x: 240, z: 120`) and chain every downstream object using exact prefab lengths and `yaw` direction vectors:
  - `yaw: 0` → `+Z` (`dx = 0, dz = +length`)
  - `yaw: 90` → `+X` (`dx = +length, dz = 0`)
  - `yaw: 180` → `-Z` (`dx = 0, dz = -length`)
  - `yaw: 270` → `-X` (`dx = -length, dz = 0`)
- Always check `factoryio_catalog(action="prefab_detail", prefabName="...")` for `defaultPositionY` before setting `y`. Omit `y` (or use `defaultPositionY`) for floor-mounted machines; add belt elevation only for mounted sensors, emitters, and boxes.

### B. Complete Industrial Cell Anatomy (No Floating Conveyor in a Void)
Every custom scene must include **five functional zones** before it is considered complete:
1. **Material Flow Loop:** `Emitter` (centered over entry belt, `y` above belt surface) → processing/sorting/transfer conveyors → `Remover` (or buffer/rack) at exit so parts never pile infinitely on the floor.
2. **Operator Control Station:** `ElectricSwitchboard` positioned outside the conveyor footprint (`offset >= 14u` / `1.75m` perpendicular to flow, facing the operator) with `StartPushButton`, `StopPushButton` (NC), `ResetPushButton`, `EmergencyStopButton` (NC), `Selector`, and `VisualStatusIndicator`.
3. **Safety & Perimeter:** `Safeguard` / `SafeguardI` / `SafeguardL` or `LightCurtainEmitter` + `LightCurtainReceiver` framing hazardous zones (pushers, elevators, palletizers) with clear operator access to the control panel. See `scene-layout-and-safety` for full BOM selection, clearances, and 5 non-cookie-cutter topologies.
4. **Visual Telemetry:** At least one `DigitalDisplay` (production count, step state, or cycle time) mounted near the station + `VisualStatusIndicator` (Green = Run, Yellow = Idle/Manual, Red = Fault/E-Stop).
5. **Intentional Camera Framing:** Pass `camera: { position, pivot }` to `factoryio_scene` for a clean 3/4 isometric overview showing entry, process, exit, and operator panel without clipping behind walls or cabinets.

### C. Unique Pin Naming & Visual Critique Loop
- Always pass `pinRenames` on **every** multi-instance prefab (`Conveyor_Entry`, `Conveyor_Sort`, `Sensor_Entry`, `Display_Count`) — `factoryio_scene` rejects ambiguous pin names bound to Modbus.
- After `factoryio_control(action="restart_scene")`, capture `factoryio_screenshot()` and audit for:
  - Floating or sunk objects (`y` mismatch)
  - Overlapping/clipping geometry or misaligned conveyor joints
  - Sensors pointing away from the belt or placed inside boxes
  - Fix any visual defect before declaring the scene ready.

---

## 2. OpenPLC IEC 61131-3 Control Architecture (Anti-Spaghetti)

Structure every non-trivial PLC program into **four explicit layers** (in ST sections or commented Ladder rung groups):

1. **Layer 1 — Safety & Mode Manager:**
   - Latch `System_Ready` using fail-safe NC series contacts (`In_EStop_NC AND In_Stop_NC AND NOT Fault_Latched`).
   - Handle `Start_PB`, `Reset_PB`, and `Auto_Mode` cleanly.
2. **Layer 2 — Sequencer / State Machine:**
   - Use an explicit `Step_State` (`INT`: `0 = IDLE`, `10 = FEED`, `20 = PROCESS`, `30 = DISPATCH`, `90 = FAULT`) in ST `CASE`, or clearly commented sequential Ladder step bits.
   - Never rely on implicit race conditions between timers and sensors.
3. **Layer 3 — Fault & Jam Detection:**
   - Pair every material transfer step with a `TON` jam timer (`T_Jam_Timeout`, e.g. `T#5s`). If a part fails to arrive at the downstream sensor in time, transition to `FAULT` and require `Reset_PB`.
4. **Layer 4 — Single-Writer Output & Telemetry Arbitration:**
   - Drive each `%QX` actuator coil and `%QW` display **from exactly one place** at the bottom of the POU (e.g. `Out_Conv_Entry := (Step_State = 10) OR (Step_State = 20);`). Never scatter multiple `( )` coils for the same `%QX` across rungs.

### Naming Convention
- Inputs (`%QX4.0..%QX7.7`, `%QW16..%QW31`): `In_<Device>` (e.g. `In_Start_PB`, `In_EStop_NC`, `In_Sensor_Entry`)
- Outputs (`%QX0.0..%QX3.7`, `%QW0..%QW15`): `Out_<Device>` (e.g. `Out_Conv_Entry`, `Out_Lamp_Fault`, `Out_Disp_Count`)
- Internal FBs & state: `T_<Purpose>`, `C_<Purpose>`, `R_<Trigger>`, `Step_State`, `Fault_Code`

## Detailed Reference

- Voxel conversion tables, prefab lengths/offsets, 4-layer ST/Ladder templates, and screenshot audit checklist: [design-patterns-and-voxel-math.md](./references/design-patterns-and-voxel-math.md)
