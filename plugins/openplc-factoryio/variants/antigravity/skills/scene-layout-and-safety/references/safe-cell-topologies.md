# Safe & Unique Cell Topologies (Anchor-and-Chain Blueprints)

All coordinates are in **voxel units** (`1 m = 8 units`). Always set unique `pinRenames` on every multi-instance prefab.

## Topology 1: L-Cell (90° Inspection & Transfer)
Best for separating raw feed from inspected output:
- **Feed Leg (`yaw: 0`, `+Z`):** `RollerConveyor4M` at `(240, 2, 120)` → `Emitter` at `(240, 6, 124)` → `Turntable` at `(240, 2, 152)` (center `120 + 32`).
- **Exit Leg (`yaw: 90`, `+X`):** `RollerConveyor4M` at `(248, 2, 152)` → `VisionSensor` at `(264, 11, 152)` → `Remover` at `(278, 1, 152)`.
- **Safety & Operator:** `SafeguardL` framing the `Turntable` corner; `ElectricSwitchboard` + `EmergencyStopButton` + `StartPushButton` + `StopPushButton` + `VisualStatusIndicator` at `(224, 12..34, 144)` outside the fence.

## Topology 2: U-Cell (Operator-Centric Loop)
Best for compact cells where one operator monitors both entry and exit:
- **Entry Lane (`yaw: 0`, `+Z`):** `BeltConveyor4M` at `(240, 3, 120)` → `Emitter` at `(240, 6, 124)`.
- **Cross Transfer (`yaw: 90`, `+X`):** `ChainTransfer` at `(240, 2, 152)` → `BeltConveyor2M` at `(248, 3, 152)` → `ChainTransfer` at `(264, 2, 152)`.
- **Return Lane (`yaw: 180`, `-Z`):** `BeltConveyor4M` at `(264, 3, 144)` → `Remover` at `(264, 1, 114)`.
- **Safety & Operator:** `Safeguard` along the outer `Z=164` edge; `ElectricSwitchboard` + `DigitalDisplay` + `EmergencyStopButton` at `(252, 12, 104)` facing `+Z`.

## Topology 3: Multi-Lane Diverter (2-Way or 3-Way Sort)
Best for color/size/weight sorting:
- **Trunk (`yaw: 90`, `+X`):** `RollerConveyor4M` at `(220, 2, 140)` → `VisionSensor` at `(244, 11, 140)` → `PopUpWheelSorter` at `(256, 5, 140)`.
- **Forward Lane (`yaw: 90`):** `RollerConveyor4M` at `(268, 2, 140)` + `Remover`.
- **Side Lane (`yaw: 0` / `180`):** `ChuteConveyor` or `BeltConveyor4M` at `(256, 3, 152)` + `Remover` (or `Pusher` pushing perpendicular into `ChuteConveyor`).
- **Safety & Operator:** `Safeguard` enclosing the diverter zone (`z=126` and `z=166`); `ElectricSwitchboard` + `VisualStatusIndicator` at `(232, 12, 116)`.

## Topology 4: Elevated Mezzanine Cell
Best for multi-level transfer or compact footprint:
- **Ground Feed:** `RollerConveyor4M` → `Elevator` (`y=33`).
- **Upper Deck:** `PlatformM` (`y=11`) + `Stairs` (`y=10`) + `StairsHandrail` (`y=11`) + `HandrailM` (`y=28`) + upper `BeltConveyor4M` + `Remover`.
- **Safety:** `LightCurtainEmitter` + `LightCurtainReceiver` (`y=9`) at the `Elevator` entry, `WarningLight` (`y=24`) on a `Column` (`y=8`).

## Topology 5: AS/RS Buffer Cell
Best for automated storage/retrieval:
- **Infeed/Outfeed:** `LoadingConveyor` (`y=2`) + `RetroreflectivePhotoelectricSensor` + `RetroreflectiveMirror` (`y=5`).
- **Storage Core:** `StackerCrane` (`y=33`) centered between `Rack` (`y=25`) rows.
- **Safety:** Full `SafeguardL`/`SafeguardI` perimeter around `StackerCrane` travel envelope (`>= 10u` clearance) with `EmergencyStopButton` and `VisualStatusIndicator` at the operator gate.
