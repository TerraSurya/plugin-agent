---
name: scene-layout-and-safety
description: >-
  Select exact Factory I/O prefabs (BOM), design collision-free spatial layouts
  and clearances, enforce physical safety guarding (Safeguard, LightCurtain,
  reachable E-Stop), and craft unique-yet-safe industrial cell topologies. Use
  when planning part lists, machine placement, or safety zones for new scenes.
---

# Factory I/O Placement, Part Selection & Safety (`scene-layout-and-safety`)

Use this skill **before** writing `factoryio_scene` JSON so every custom scene has the right Bill of Materials (BOM), ergonomic placement, physical safety guarding, and a distinct industrial topology instead of a repetitive straight-line layout.

## 1. 4-Step Part Selection & BOM Reasoning

Determine required parts from the process specification using **only exact prefab names** from the 67-item `prefab-catalog.json`:

1. **Material Source & Sink:**
   - Entry: `Emitter` (`y=6`) over an entry conveyor (or `LoadingConveyor` for pallets).
   - Exit / Buffer: `Remover` (`y=1`) at every terminal lane so parts never pile on the floor, or `Rack` (`y=25`) + `StackerCrane` (`y=33`) for storage.
2. **Transport & Flow Shaping:**
   - Boxes / Pallets: `RollerConveyor2M` / `4M` / `6M` (`y=2`), `ChainTransfer` (`y=2`) for 90° pallet/box transfers, `Turntable` (`y=2`) for 90° rotation.
   - Lids / Light Parts / Precision: `BeltConveyor2M` / `4M` / `6M` (`y=3`).
   - Gravity / Reject Lanes: `ChuteConveyor` (`y=4`) or `ChuteConveyorLow` (`y=2`).
   - Alignment & Flow Control: `WheelAligner` (`y=8`), `Aligner2` (`y=21`), `Aligner3` (`y=8`), `MetalCorner` (`y=7`), `StopBlade` (`y=6`), `PositioningRightBar` (`y=6`), `ConveyorScale` (`y=1`).
3. **Sensing & Actuation:**
   - Through-beam / Box detection: `RetroreflectivePhotoelectricSensor` (`y=5`) paired with `RetroreflectiveMirror` (`y=5`) across the belt, or `DiffusePhotoelectricSensor` (`y=8`) for short-range face detection.
   - Material / Color / Height: `CapacitiveSensor` (`y=5`), `InductiveSensor` (`y=3`, metal), `VisionSensor` (`y=11`), `LightCurtainEmitter` + `LightCurtainReceiver` (`y=9`, height/safety).
   - Sorting & Handling: `Pusher` (`y=6`), `PivotArmSorter` (`y=6`), `PopUpWheelSorter` (`y=5`), `PickNPlace` (`y=11`), `TwoAxisPickNPlace` (`y=10`), `MachiningCenter` (`y=9`), `Palletizer` (`y=10`), `Elevator` (`y=33`), `Tank` (`y=18`).
4. **Safety, Operator Station & Telemetry:**
   - Guarding: `Safeguard` (`y=6`), `SafeguardI` (`y=10`), `SafeguardL` (`y=10`), plus `PlatformS`/`M`/`L`/`XL` (`y=11..12`), `PlatformPillar` (`y=5`), `Stairs` (`y=10`), `StairsHandrail` (`y=11`), `HandrailS`/`M`/`XL`, `CornerHandrail` for elevated walkways.
   - Operator Station: `ElectricSwitchboard` (`y=12`) + `StartPushButton` (`y=13`), `StopPushButton` (`y=13`), `ResetPushButton` (`y=12`), `EmergencyStopButton` (`y=13`), `Selector` (`y=11`), `Potentiometer` (`y=11`).
   - Telemetry: `VisualStatusIndicator` (`y=34`), `WarningLight` (`y=24`), `DigitalDisplay` (`y=12`), `LightIndicator` (`y=11`).

## 2. Placement & Ergonomic Clearances

- **Hazard Zone Buffer (`>= 8u` / `1.0m`):** Keep at least `8u` clearance around moving actuators (`Pusher`, `PivotArmSorter`, `PickNPlace`, `TwoAxisPickNPlace`, `MachiningCenter`, `Palletizer`, `StackerCrane`) before placing `Safeguard*` perimeters.
- **Operator Stand-Off (`14u..20u` / `1.75m..2.5m`):** Place `ElectricSwitchboard` and pushbuttons (`EmergencyStopButton`, `StartPushButton`, `StopPushButton`, `ResetPushButton`) **outside** the `Safeguard*` perimeter, facing the cell so the operator has unobstructed sightlines to both entry and exit.
- **Sensor Line-of-Sight:** Offset side sensors `4u..6u` perpendicular to conveyor centerline; place `RetroreflectiveMirror` directly opposite `RetroreflectivePhotoelectricSensor` across the belt (`±8u..10u`).
- **Elevated Warning Visibility:** Place `VisualStatusIndicator` (`y=34`) and `WarningLight` (`y=24`) near the `ElectricSwitchboard` or hazard corner where they are clearly visible in the main 3/4 camera view.

## 3. Safety-by-Design Checklist

- [ ] Every high-energy actuator (`Pusher`, `PickNPlace`, `TwoAxisPickNPlace`, `MachiningCenter`, `Palletizer`, `Elevator`, `StackerCrane`) is enclosed by `Safeguard*` or gated by `LightCurtainEmitter` + `LightCurtainReceiver`.
- [ ] `EmergencyStopButton` and `StopPushButton` are outside the hazard zone, bound to Modbus `BitInput`, and wired with **fail-safe NC (`default`)** logic in OpenPLC.
- [ ] Every conveyor exit ends in a `Remover`, `Rack`, or closed-loop return — never dump parts onto the floor.
- [ ] All multi-instance pins are uniquely renamed via `pinRenames` before Modbus binding.

## 4. Unique Yet Safe Topologies (Anti-Cookie-Cutter)

Choose a topology that fits the task instead of defaulting to a single straight line:
1. **L-Cell (90° Inspection & Reject):** `Turntable` or `ChainTransfer` + `MetalCorner` separates incoming feed from sorted/processed output.
2. **U-Cell (Operator-Centric Loop):** Entry and exit run parallel in opposite directions (`yaw: 0` and `yaw: 180`), connected by `ChainTransfer` or `PickNPlace`, with `ElectricSwitchboard` centered at the open end.
3. **Multi-Lane Diverter:** Main trunk with `PopUpWheelSorter`, `PivotArmSorter`, or `Pusher` feeding parallel `BeltConveyor*` / `ChuteConveyor` reject/sort lanes.
4. **Elevated Mezzanine Cell:** `Elevator` lifts parts to `PlatformM`/`PlatformL` (`y=11`) with `Stairs` and `HandrailM` for safe operator access.
5. **AS/RS Buffer Cell:** `LoadingConveyor` + `StackerCrane` + `Rack` enclosed by `SafeguardL`/`SafeguardI` with `WarningLight` beacons.

## Detailed References

- Full 67-prefab selection matrix (`defaultPositionY`, pins, use cases): [prefab-selection-matrix.md](./references/prefab-selection-matrix.md)
- Anchor-and-chain coordinate blueprints for the 5 safe topologies: [safe-cell-topologies.md](./references/safe-cell-topologies.md)
