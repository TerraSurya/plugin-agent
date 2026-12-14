# OpenPLC v4 Ladder DSL & Structured Text Reference

## 1. `openplc_ladder` Declarative Rung DSL (`write_dsl`)

`openplc_ladder(action="write_dsl")` compiles structured rungs into OpenPLC Editor v4 `.ld` ReactFlow JSON + IEC variable tables.

### Variable Classes
- `external`: Global variables declared in `project.json` (e.g. `%QX0.0`, `%QX4.0`, `%QW0`, `%QW16`). Every global I/O tag used in a POU must be declared in `variables` with `class: "external"`.
- `local`: Internal POU tags (`BOOL`, `INT`, `TIME`, etc.) and function-block instances (`TON`, `TOF`, `TP`, `CTU`, `CTD`, `CTUD`, `R_TRIG`, `F_TRIG`, `SR`, `RS`).

### Step Types (`flow[]`)
1. **Contact (`kind: "contact"`):**
   - `var`: Variable name
   - `variant`: `"default"` | `"negated"` | `"risingEdge"` | `"fallingEdge"`
2. **Coil (`kind: "coil"`):**
   - `var`: Variable name
   - `variant`: `"default"` | `"negated"` | `"risingEdge"` | `"fallingEdge"` | `"set"` | `"reset"`
3. **Parallel OR Branches (`kind: "parallel"`):**
   - `branches`: Array of `>= 2` step arrays (each branch runs in parallel and joins back).
4. **Function / Function-Block (`kind: "block"`):**
   - `type`: Block name (see supported list below)
   - `instance`: Required for stateful function blocks (`TON`, `TOF`, `TP`, `CTU`, `CTD`, `CTUD`, `R_TRIG`, `F_TRIG`, `SR`, `RS`); omit for stateless functions (`MOVE`, `ADD`, `SUB`, `MUL`, `DIV`, `MOD`, `EQ`, `NE`, `GT`, `GE`, `LT`, `LE`).
   - `inputs` / `outputs`: Key-value pin bindings (literals like `"T#500ms"`, `"10"`, or variable names).

### Supported IEC Block Templates
- **Timers:** `TON` (`IN`, `PT` -> `Q`, `ET`), `TOF` (`IN`, `PT` -> `Q`, `ET`), `TP` (`IN`, `PT` -> `Q`, `ET`)
- **Counters:** `CTU` (`CU`, `R`, `PV` -> `Q`, `CV`), `CTD` (`CD`, `LD`, `PV` -> `Q`, `CV`), `CTUD` (`CU`, `CD`, `R`, `LD`, `PV` -> `QU`, `QD`, `CV`)
- **Edge & Bistable:** `R_TRIG` (`CLK` -> `Q`), `F_TRIG` (`CLK` -> `Q`), `SR` (`S1`, `R` -> `Q1`), `RS` (`S`, `R1` -> `Q1`)
- **Data / Math (EN/ENO):** `MOVE` (`IN` -> `OUT`), `ADD` / `SUB` / `MUL` / `DIV` / `MOD` (`IN1`, `IN2` -> `OUT`)
- **Comparisons (EN/ENO):** `EQ` / `NE` / `GT` / `GE` / `LT` / `LE` (`IN1`, `IN2` -> `OUT`)

---

## 2. Fail-Safe Start/Stop/E-Stop Latch Pattern

Because Factory I/O `Stop` and `Emergency stop` pushbuttons are **Normally Closed (`TRUE` when unpressed)**:

```json
{
  "comment": "Fail-safe Run latch (Stop & EStop are NC TRUE when healthy)",
  "flow": [
    {
      "kind": "parallel",
      "branches": [
        [{ "kind": "contact", "var": "Start_Btn", "variant": "default" }],
        [{ "kind": "contact", "var": "System_Run", "variant": "default" }]
      ]
    },
    { "kind": "contact", "var": "Stop_Btn", "variant": "default" },
    { "kind": "contact", "var": "EStop_Btn", "variant": "default" },
    { "kind": "coil", "var": "System_Run", "variant": "default" }
  ]
}
```

---

## 3. Structured Text (`.st`) Template (`openplc_st`)

```iecst
PROGRAM main
VAR_EXTERNAL
  Start_Btn : BOOL;
  Stop_Btn : BOOL;
  EStop_Btn : BOOL;
  System_Run : BOOL;
  Conveyor_Run : BOOL;
END_VAR
VAR
  Start_Delay : TON;
END_VAR

System_Run := (Start_Btn OR System_Run) AND Stop_Btn AND EStop_Btn;
Start_Delay(IN := System_Run, PT := T#200ms);
Conveyor_Run := Start_Delay.Q;
END_PROGRAM
```
