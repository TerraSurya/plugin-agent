# Factory I/O 67-Prefab Selection Matrix

All prefab names below match `prefab-catalog.json` exactly. Always check `factoryio_catalog(action="prefab_detail", prefabName="...")` if you need pin/mode details.

## 1. Conveyors, Transfers & Material Flow

| PrefabName | `defaultPositionY` | Default Pins | Best Used For |
| :--- | :--- | :--- | :--- |
| `RollerConveyor2M` / `4M` / `6M` | `2` | `Entry conveyor` / `Conveyor` / `Box conveyor` | Heavy boxes, pallets, general transport (16u / 32u / 48u) |
| `BeltConveyor2M` / `4M` / `6M` | `3` | `Lids conveyor 1` / `Buffer conveyor` / `Conveyor 1` | Light parts, lids, precision positioning |
| `ChuteConveyor` / `ChuteConveyorLow` | `4` / `2` | — | Gravity reject lanes or low-profile slide exits |
| `LoadingConveyor` | `2` | `Unload Conveyor` | Feeding/unloading `StackerCrane` or `Palletizer` |
| `ChainTransfer` | `2` | `Load 2`, `Unload 2`, `Transfer right 2`, `Transfer left 2` | 90° lateral box/pallet transfer (U-cell / T-merge) |
| `Turntable` | `2` | `Load`, `Unload`, `Turn`, `At load/unload/front/back` | 90° orientation-preserving L-turns |
| `ConveyorScale` | `1` | `Load scale`, `Weight` (NumericInput) | Weight-based inspection/sorting |
| `WheelAligner` / `Aligner2` / `Aligner3` | `8` / `21` / `8` | — | Centering/aligning parts before `PickNPlace` or `VisionSensor` |
| `MetalCorner` / `Bracket` | `7` / `10` | — | Curved guide rails & mounting brackets |
| `StopBlade` / `PositioningRightBar` | `6` / `6` | `Stop blade 1` / `Clamp lid`, `Lid clamped` | Mechanical stop/clamp at assembly or inspection stations |
| `Emitter` / `Remover` / `StackableBox` | `6` / `1` / `6` | `Emitter` / `Remover` / — | Part generation, clean exit sink, static/test boxes |

## 2. Sensors & Inspection

| PrefabName | `defaultPositionY` | Default Pins | Best Used For |
| :--- | :--- | :--- | :--- |
| `RetroreflectivePhotoelectricSensor` | `5` | `Sensor` | Reliable across-belt presence (pair with `RetroreflectiveMirror` `y=5`) |
| `DiffusePhotoelectricSensor` | `8` | `Lid at place` | Short-range single-sided object detection |
| `CapacitiveSensor` | `5` | `At transfer 1` | Close-range non-metallic / lid / level presence |
| `InductiveSensor` | `3` | `At 0 (low)` | Metallic part detection |
| `VisionSensor` | `11` | `Vision sensor 1` (NumericInput) | Color/type classification (Blue/Green/Metal lids & bases) |
| `LightCurtainEmitter` + `LightCurtainReceiver` | `9` / `9` | `High box`, `Low box` | Height profiling or optical safety curtain across openings |

## 3. Actuators, Robotics & Machines

| PrefabName | `defaultPositionY` | Default Pins | Best Used For |
| :--- | :--- | :--- | :--- |
| `Pusher` | `6` | `Pusher 2`, `Pusher 2 front`, `Pusher 2 back` | Side-push reject/divert onto `ChuteConveyor` or parallel belt |
| `PivotArmSorter` | `6` | `Sorter 1 turn`, `Sorter 1 belt` | Angled arm divert to side lane |
| `PopUpWheelSorter` | `5` | `Send left`, `Send right`, `Send forward` | High-throughput 3-way sorting |
| `PickNPlace` / `TwoAxisPickNPlace` | `11` / `10` | `X/Y/Z`, `Grab`, `Detected` | 2-axis or 3-axis pick-and-place assembly |
| `MachiningCenter` | `9` | `produce lids`, `start`, `stop`, `reset`, `busy`, `has error` | CNC machining cell (requires `Safeguard*`) |
| `Palletizer` | `10` | `Turn`, `Push`, `Elevator up/down`, `Clamp`, `Load belt/pallet` | End-of-line palletizing (requires `Safeguard*`) |
| `Elevator` | `33` | `Load`, `Unload`, `At entry/exit`, `Up`, `Down`, `Slow` | Vertical transfer to mezzanine `Platform*` |
| `StackerCrane` + `Rack` | `33` / `25` | `Target Position`, `Moving X/Z`, `Forks Left/Right`, `Lift` | Automated Storage & Retrieval System (AS/RS) |
| `Tank` | `18` | `Fill valve`, `Discharge valve`, `Level meter`, `Flow meter` | Analog process/level control |

## 4. Safety, Structural Platforms & Operator HMI

| PrefabName | `defaultPositionY` | Default Pins | Best Used For |
| :--- | :--- | :--- | :--- |
| `Safeguard` / `SafeguardI` / `SafeguardL` | `6` / `10` / `10` | — | Physical perimeter fencing (straight, I-post, L-corner) |
| `Column` | `8` | — | Structural support & mounting post for `WarningLight` / sensors |
| `PlatformS` / `M` / `L` / `XL` + `PlatformPillar` | `11..12` / `5` | — | Elevated operator/machine mezzanine decks |
| `Stairs` + `StairsHandrail` | `10` / `11` | — | Safe operator access to elevated platforms |
| `HandrailS` / `M` / `XL` + `CornerHandrail` | `57` / `28` / `58` / `58` | — | Fall protection on elevated platforms |
| `ElectricSwitchboard` | `12` | — | Main operator control cabinet (outside `Safeguard*`) |
| `StartPushButton` / `StopPushButton` / `ResetPushButton` | `13` / `13` / `12` | `Fill`/`Filling`, `Discharge`/`Discharging`, `Reset`/`Reset light` | Operator control pushbuttons (rename pins via `pinRenames`) |
| `EmergencyStopButton` | `13` | `Emergency stop` | Reachable NC E-Stop outside hazard perimeter |
| `Selector` / `Potentiometer` | `11` / `11` | `Auto`, `Manual` / `Buffer Vel.` | Mode selection & analog speed setpoint |
| `VisualStatusIndicator` / `WarningLight` | `34` / `24` | `Red 2`, `Yellow 2`, `Green 2` / `Warning light` | High-visibility stack light & hazard beacon |
| `DigitalDisplay` / `LightIndicator` | `12` / `11` | `Timer` / `Floor 1` | Numeric counter/telemetry & panel indicator lamp |
