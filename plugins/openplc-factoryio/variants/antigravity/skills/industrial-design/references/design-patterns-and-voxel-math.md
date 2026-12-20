# Factory I/O Voxel Math, Prefab Geometry & PLC Design Patterns

## 1. Voxel Coordinate System (`1 unit = 0.125 m`)

Factory I/O stores `<Position X Y Z />` in **1/8-meter voxel units** (`1 m = 8 units`, `0.5 m = 4 units`), while `<CameraPosition>` and `<PivotPosition>` are in **meters** (`camera = voxel * 0.125`).

| Meters | Voxel Units | Typical Use |
| :--- | :--- | :--- |
| `0.125 m` | `1 u` | Fine sensor / box offset |
| `0.5 m` | `4 u` | Half-width clearance |
| `1.0 m` | `8 u` | Standard conveyor width / walkway |
| `2.0 m` | `16 u` | `RollerConveyor2M` / `BeltConveyor2M` length |
| `4.0 m` | `32 u` | `RollerConveyor4M` / `BeltConveyor4M` length |
| `6.0 m` | `48 u` | `RollerConveyor6M` / `BeltConveyor6M` length |

### Yaw Direction Vectors
| `yaw` | Forward Axis | Chaining Delta (`L` = prefab length in voxels) | Right Axis (for side-mounted sensors/panels) |
| :--- | :--- | :--- | :--- |
| `0` | `+Z` | `(x, z + L)` | `+X` |
| `90` | `+X` | `(x + L, z)` | `-Z` |
| `180` | `-Z` | `(x, z - L)` | `-X` |
| `270` | `-X` | `(x - L, z)` | `+Z` |

### Common Layout Offsets (from Conveyor Centerline)
- **Sensor mounting (`RetroreflectivePhotoelectricSensor`, `CapacitiveSensor`):** Place `4u..6u` perpendicular to the conveyor centerline on the side rail, at `y` matching conveyor deck + `1u..2u` (typically `y = 6..8` for standard conveyors), rotated `±90°` relative to conveyor `yaw` so the beam crosses the belt.
- **Emitter & Remover:** Align `x, z` with the conveyor centerline (`1u..2u` inside the start/end of the belt) and `y` above the belt surface (e.g. `y = 10..12` for `Emitter`, `y = 6..8` for `Remover`).
- **Operator Station (`ElectricSwitchboard` + Pushbuttons):** Offset `14u..20u` (`1.75m..2.5m`) from the main conveyor centerline outside `Safeguard` fencing so the operator has clear sightlines and no collision with moving boxes.

---

## 2. 4-Layer PLC Architecture Templates

### Structured Text (`CASE` State Machine Pattern)
```iecst
PROGRAM main
VAR_EXTERNAL
  In_Start_PB : BOOL;
  In_Stop_NC : BOOL;
  In_EStop_NC : BOOL;
  In_Reset_PB : BOOL;
  In_Sensor_Entry : BOOL;
  In_Sensor_Exit : BOOL;
  Out_Conv_Main : BOOL;
  Out_Lamp_Run : BOOL;
  Out_Lamp_Fault : BOOL;
  Out_Disp_Count : INT;
END_VAR
VAR
  Step_State : INT := 0;
  Fault_Latched : BOOL := FALSE;
  T_Jam : TON;
  R_Exit : R_TRIG;
  Part_Count : INT := 0;
END_VAR

(* 1. Safety & Fault Reset *)
IF (NOT In_EStop_NC) OR (NOT In_Stop_NC) THEN
  Fault_Latched := NOT In_EStop_NC;
  Step_State := 0;
END_IF;
IF In_Reset_PB AND In_EStop_NC AND In_Stop_NC THEN
  Fault_Latched := FALSE;
END_IF;

(* 2. Sequencer *)
CASE Step_State OF
  0: (* IDLE *)
    IF In_Start_PB AND In_Stop_NC AND In_EStop_NC AND (NOT Fault_Latched) THEN
      Step_State := 10;
    END_IF;
  10: (* RUNNING / TRANSPORT *)
    IF T_Jam.Q THEN
      Fault_Latched := TRUE;
      Step_State := 90;
    END_IF;
  90: (* FAULT *)
    IF NOT Fault_Latched THEN
      Step_State := 0;
    END_IF;
END_CASE;

(* 3. Jam Timer & Counter *)
T_Jam(IN := (Step_State = 10) AND In_Sensor_Entry AND (NOT In_Sensor_Exit), PT := T#5s);
R_Exit(CLK := In_Sensor_Exit);
IF R_Exit.Q THEN
  Part_Count := Part_Count + 1;
END_IF;

(* 4. Single-Writer Outputs *)
Out_Conv_Main := (Step_State = 10);
Out_Lamp_Run := (Step_State = 10);
Out_Lamp_Fault := Fault_Latched;
Out_Disp_Count := Part_Count;
END_PROGRAM
```

### Ladder Diagram (4-Group Rung Structure)
1. **Rung 1 — Safety & Mode:** `In_EStop_NC` (default) + `In_Stop_NC` (default) + `Fault_Latched` (negated) → `System_Ready` coil.
2. **Rung 2..N — Step Transitions:** `System_Ready` + `Start` / sensor triggers → `Step_*` latch coils.
3. **Rung N+1 — Jam Timer:** Active step + entry sensor + `TON(T#5s)` → `Fault_Latched` (`set` coil), cleared only by `In_Reset_PB` (`reset` coil).
4. **Final Rungs — Single-Writer Outputs:** Combine step bits with `parallel` branches into **one** normal `( )` coil per `%QX` actuator.

---

## 3. Anti-Slop Visual Critique Checklist

Before concluding any Factory I/O design task, inspect `factoryio_screenshot` and verify:
- [ ] All conveyors form continuous, aligned paths with zero unintended gaps or overlapping end-caps.
- [ ] No objects float in mid-air or sink into the floor.
- [ ] `Emitter` and `Remover` sit cleanly over belt entry/exit without blocking boxes.
- [ ] Operator control panel (`ElectricSwitchboard` + `EmergencyStopButton`) + `VisualStatusIndicator` + `DigitalDisplay` are visible and unobstructed.
- [ ] Camera angle shows the entire cell clearly in 3/4 isometric perspective.
