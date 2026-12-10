import { randomUUID } from 'node:crypto'

export type ContactVariant = 'default' | 'negated' | 'risingEdge' | 'fallingEdge'
export type CoilVariant = 'default' | 'negated' | 'risingEdge' | 'fallingEdge' | 'set' | 'reset'

export type LadderStep =
  | { kind: 'contact'; var: string; variant?: ContactVariant }
  | { kind: 'coil'; var: string; variant?: CoilVariant }
  | { kind: 'parallel'; branches: LadderStep[][] }
  | {
      kind: 'block'
      type: string
      instance?: string
      executionControl?: boolean
      wireInPin?: string
      wireOutPin?: string
      inputs?: Record<string, string>
      outputs?: Record<string, string>
    }

export interface LadderRungDsl {
  comment?: string
  flow: LadderStep[]
}

export interface LadderVariableDecl {
  name: string
  type: string
  class?: 'local' | 'input' | 'output' | 'inOut' | 'external'
  initialValue?: string
}

export interface LadderPouSpec {
  name: string
  kind?: 'program' | 'function-block'
  documentation?: string
  variables: LadderVariableDecl[]
  rungs: LadderRungDsl[]
}

interface PinDef {
  name: string
  class: 'input' | 'output'
  type: string
}

interface BlockTemplate {
  kind: 'function-block' | 'function'
  executionControl: boolean
  wireInPin: string
  wireOutPin: string
  pins: PinDef[]
}

const BLOCK_TEMPLATES: Record<string, BlockTemplate> = {
  TON: {
    kind: 'function-block',
    executionControl: false,
    wireInPin: 'IN',
    wireOutPin: 'Q',
    pins: [
      { name: 'IN', class: 'input', type: 'BOOL' },
      { name: 'PT', class: 'input', type: 'TIME' },
      { name: 'Q', class: 'output', type: 'BOOL' },
      { name: 'ET', class: 'output', type: 'TIME' },
    ],
  },
  TOF: {
    kind: 'function-block',
    executionControl: false,
    wireInPin: 'IN',
    wireOutPin: 'Q',
    pins: [
      { name: 'IN', class: 'input', type: 'BOOL' },
      { name: 'PT', class: 'input', type: 'TIME' },
      { name: 'Q', class: 'output', type: 'BOOL' },
      { name: 'ET', class: 'output', type: 'TIME' },
    ],
  },
  TP: {
    kind: 'function-block',
    executionControl: false,
    wireInPin: 'IN',
    wireOutPin: 'Q',
    pins: [
      { name: 'IN', class: 'input', type: 'BOOL' },
      { name: 'PT', class: 'input', type: 'TIME' },
      { name: 'Q', class: 'output', type: 'BOOL' },
      { name: 'ET', class: 'output', type: 'TIME' },
    ],
  },
  CTU: {
    kind: 'function-block',
    executionControl: false,
    wireInPin: 'CU',
    wireOutPin: 'Q',
    pins: [
      { name: 'CU', class: 'input', type: 'BOOL' },
      { name: 'R', class: 'input', type: 'BOOL' },
      { name: 'PV', class: 'input', type: 'INT' },
      { name: 'Q', class: 'output', type: 'BOOL' },
      { name: 'CV', class: 'output', type: 'INT' },
    ],
  },
  CTD: {
    kind: 'function-block',
    executionControl: false,
    wireInPin: 'CD',
    wireOutPin: 'Q',
    pins: [
      { name: 'CD', class: 'input', type: 'BOOL' },
      { name: 'LD', class: 'input', type: 'BOOL' },
      { name: 'PV', class: 'input', type: 'INT' },
      { name: 'Q', class: 'output', type: 'BOOL' },
      { name: 'CV', class: 'output', type: 'INT' },
    ],
  },
  CTUD: {
    kind: 'function-block',
    executionControl: false,
    wireInPin: 'CU',
    wireOutPin: 'QU',
    pins: [
      { name: 'CU', class: 'input', type: 'BOOL' },
      { name: 'CD', class: 'input', type: 'BOOL' },
      { name: 'R', class: 'input', type: 'BOOL' },
      { name: 'LD', class: 'input', type: 'BOOL' },
      { name: 'PV', class: 'input', type: 'INT' },
      { name: 'QU', class: 'output', type: 'BOOL' },
      { name: 'QD', class: 'output', type: 'BOOL' },
      { name: 'CV', class: 'output', type: 'INT' },
    ],
  },
  R_TRIG: {
    kind: 'function-block',
    executionControl: false,
    wireInPin: 'CLK',
    wireOutPin: 'Q',
    pins: [
      { name: 'CLK', class: 'input', type: 'BOOL' },
      { name: 'Q', class: 'output', type: 'BOOL' },
    ],
  },
  F_TRIG: {
    kind: 'function-block',
    executionControl: false,
    wireInPin: 'CLK',
    wireOutPin: 'Q',
    pins: [
      { name: 'CLK', class: 'input', type: 'BOOL' },
      { name: 'Q', class: 'output', type: 'BOOL' },
    ],
  },
  SR: {
    kind: 'function-block',
    executionControl: false,
    wireInPin: 'S1',
    wireOutPin: 'Q1',
    pins: [
      { name: 'S1', class: 'input', type: 'BOOL' },
      { name: 'R', class: 'input', type: 'BOOL' },
      { name: 'Q1', class: 'output', type: 'BOOL' },
    ],
  },
  RS: {
    kind: 'function-block',
    executionControl: false,
    wireInPin: 'S',
    wireOutPin: 'Q1',
    pins: [
      { name: 'S', class: 'input', type: 'BOOL' },
      { name: 'R1', class: 'input', type: 'BOOL' },
      { name: 'Q1', class: 'output', type: 'BOOL' },
    ],
  },
  MOVE: {
    kind: 'function',
    executionControl: true,
    wireInPin: 'EN',
    wireOutPin: 'ENO',
    pins: [
      { name: 'EN', class: 'input', type: 'BOOL' },
      { name: 'IN', class: 'input', type: 'ANY' },
      { name: 'ENO', class: 'output', type: 'BOOL' },
      { name: 'OUT', class: 'output', type: 'ANY' },
    ],
  },
}

for (const fn of ['ADD', 'SUB', 'MUL', 'DIV', 'MOD']) {
  BLOCK_TEMPLATES[fn] = {
    kind: 'function',
    executionControl: true,
    wireInPin: 'EN',
    wireOutPin: 'ENO',
    pins: [
      { name: 'EN', class: 'input', type: 'BOOL' },
      { name: 'IN1', class: 'input', type: 'ANY_NUM' },
      { name: 'IN2', class: 'input', type: 'ANY_NUM' },
      { name: 'ENO', class: 'output', type: 'BOOL' },
      { name: 'OUT', class: 'output', type: 'ANY_NUM' },
    ],
  }
}

for (const cmp of ['EQ', 'NE', 'GT', 'GE', 'LT', 'LE']) {
  BLOCK_TEMPLATES[cmp] = {
    kind: 'function',
    executionControl: true,
    wireInPin: 'EN',
    wireOutPin: 'ENO',
    pins: [
      { name: 'EN', class: 'input', type: 'BOOL' },
      { name: 'IN1', class: 'input', type: 'ANY_ELEMENTARY' },
      { name: 'IN2', class: 'input', type: 'ANY_ELEMENTARY' },
      { name: 'ENO', class: 'output', type: 'BOOL' },
      { name: 'OUT', class: 'output', type: 'BOOL' },
    ],
  }
}

// Legacy layout constants matching src/middleware/shared/utils/ladder-layout/legacy-style.ts
const RAIL_W = 3
const RAIL_H = 40
const CONTACT_W = 24
const CONTACT_H = 24
const COIL_W = 28
const COIL_H = 24
const PARALLEL_W = 4
const PARALLEL_H = 2
const BLOCK_W = 216
const BLOCK_CONNECTOR_Y = 36
const BLOCK_CONNECTOR_Y_OFFSET = 40
const VAR_W = 80
const VAR_H = 32
const STEP_GAP_X = 90
const BRANCH_GAP_Y = 90
const START_X = 20
const BASE_Y = 80

interface HandleObj {
  id: string
  position: string
  type: 'source' | 'target'
  isConnectable: boolean
  glbPosition: { x: number; y: number }
  relPosition: { x: number; y: number }
  style?: Record<string, unknown>
}

interface RfNode {
  id: string
  type: string
  position: { x: number; y: number }
  width: number
  height: number
  measured: { width: number; height: number }
  draggable: boolean
  selectable: boolean
  selected?: boolean
  data: Record<string, unknown>
}

interface RfEdge {
  id: string
  source: string
  sourceHandle: string
  target: string
  targetHandle: string
  type: string
}

let numericSeq = 1000
function nextNumericId(): string {
  return String(numericSeq++)
}

function mkHandle(
  id: string,
  position: string,
  type: 'source' | 'target',
  glbX: number,
  glbY: number,
  relX: number,
  relY: number,
  style?: Record<string, unknown>,
): HandleObj {
  return {
    id,
    position,
    type,
    isConnectable: false,
    glbPosition: { x: glbX, y: glbY },
    relPosition: { x: relX, y: relY },
    ...(style ? { style } : {}),
  }
}

function createPowerRail(id: string, x: number, y: number, side: 'left' | 'right'): RfNode {
  // Matches buildPowerRailNode in buildNodes.tsx: left rail has connector on right ('left-rail'), right rail on left ('right-rail').
  const isLeftRail = side === 'left'
  const handle = mkHandle(
    isLeftRail ? 'left-rail' : 'right-rail',
    isLeftRail ? 'right' : 'left',
    isLeftRail ? 'source' : 'target',
    x + RAIL_W,
    y + RAIL_H / 2,
    RAIL_W,
    RAIL_H / 2,
  )
  return {
    id,
    type: 'powerRail',
    position: { x, y },
    width: RAIL_W,
    height: RAIL_H,
    measured: { width: RAIL_W, height: RAIL_H },
    draggable: false,
    selectable: false,
    data: {
      handles: [handle],
      inputHandles: isLeftRail ? [] : [handle],
      outputHandles: isLeftRail ? [handle] : [],
      inputConnector: isLeftRail ? undefined : handle,
      outputConnector: isLeftRail ? handle : undefined,
      numericId: nextNumericId(),
      variant: side,
      variable: { name: '' },
      executionOrder: 0,
      draggable: false,
      selectable: false,
      deletable: false,
    },
  }
}

function createContact(id: string, x: number, y: number, variableName: string, variant: ContactVariant): RfNode {
  const inH = mkHandle('input', 'left', 'target', x, y + CONTACT_H / 2, 0, CONTACT_H / 2)
  const outH = mkHandle('output', 'right', 'source', x + CONTACT_W, y + CONTACT_H / 2, CONTACT_W, CONTACT_H / 2)
  return {
    id,
    type: 'contact',
    position: { x, y },
    width: CONTACT_W,
    height: CONTACT_H,
    measured: { width: CONTACT_W, height: CONTACT_H },
    draggable: true,
    selectable: true,
    data: {
      handles: [inH, outH],
      inputHandles: [inH],
      outputHandles: [outH],
      inputConnector: inH,
      outputConnector: outH,
      numericId: nextNumericId(),
      variant,
      variable: { name: variableName },
      executionOrder: 0,
      draggable: true,
      selectable: true,
      deletable: true,
    },
  }
}

function createCoil(id: string, x: number, y: number, variableName: string, variant: CoilVariant): RfNode {
  const inH = mkHandle('input', 'left', 'target', x, y + COIL_H / 2, 0, COIL_H / 2)
  const outH = mkHandle('output', 'right', 'source', x + COIL_W, y + COIL_H / 2, COIL_W, COIL_H / 2)
  return {
    id,
    type: 'coil',
    position: { x, y },
    width: COIL_W,
    height: COIL_H,
    measured: { width: COIL_W, height: COIL_H },
    draggable: true,
    selectable: true,
    data: {
      handles: [inH, outH],
      inputHandles: [inH],
      outputHandles: [outH],
      inputConnector: inH,
      outputConnector: outH,
      numericId: nextNumericId(),
      variant,
      variable: { name: variableName },
      executionOrder: 0,
      draggable: true,
      selectable: true,
      deletable: true,
    },
  }
}

function createParallel(id: string, x: number, y: number, type: 'open' | 'close'): RfNode {
  const inLeft = mkHandle('input', 'left', 'target', x, y + PARALLEL_H / 2, 0, PARALLEL_H / 2)
  const outRight = mkHandle('output-right', 'right', 'source', x + PARALLEL_W, y + PARALLEL_H / 2, PARALLEL_W, PARALLEL_H / 2)
  const down = mkHandle(
    type === 'open' ? 'output-down' : 'input-down',
    'bottom',
    type === 'open' ? 'source' : 'target',
    x + PARALLEL_W / 2,
    y + PARALLEL_H,
    PARALLEL_W / 2,
    PARALLEL_H,
  )
  const top = mkHandle(
    type === 'close' ? 'output-top' : 'input-top',
    'top',
    type === 'close' ? 'source' : 'target',
    x + PARALLEL_W / 2,
    y,
    PARALLEL_W / 2,
    0,
  )
  const handles = [inLeft, outRight, down, top]
  return {
    id,
    type: 'parallel',
    position: { x, y },
    width: PARALLEL_W,
    height: PARALLEL_H,
    measured: { width: PARALLEL_W, height: PARALLEL_H },
    draggable: false,
    selectable: false,
    data: {
      handles,
      inputHandles: type === 'open' ? [inLeft, top] : [inLeft, down],
      outputHandles: type === 'open' ? [outRight, down] : [outRight, top],
      inputConnector: inLeft,
      outputConnector: outRight,
      parallelInputConnector: type === 'close' ? down : top,
      parallelOutputConnector: type === 'open' ? down : top,
      numericId: nextNumericId(),
      type,
      variable: { name: '' },
      executionOrder: 0,
      draggable: false,
      selectable: false,
      deletable: false,
    },
  }
}

function createVariableNode(
  id: string,
  x: number,
  y: number,
  variant: 'input' | 'output',
  exprOrVar: string,
  blockId: string,
  handleId: string,
  varType: string,
): RfNode {
  const h = mkHandle(
    variant,
    variant === 'input' ? 'right' : 'left',
    variant === 'input' ? 'source' : 'target',
    variant === 'input' ? x + VAR_W : x,
    y + VAR_H / 2,
    variant === 'input' ? VAR_W : 0,
    VAR_H / 2,
  )
  return {
    id,
    type: 'variable',
    position: { x, y },
    width: VAR_W,
    height: VAR_H,
    measured: { width: VAR_W, height: VAR_H },
    draggable: false,
    selectable: true,
    data: {
      handles: [h],
      inputHandles: variant === 'output' ? [h] : [],
      outputHandles: variant === 'input' ? [h] : [],
      inputConnector: variant === 'output' ? h : undefined,
      outputConnector: variant === 'input' ? h : undefined,
      numericId: nextNumericId(),
      variant,
      variable: { name: exprOrVar },
      executionOrder: 0,
      draggable: false,
      selectable: true,
      deletable: true,
      block: {
        id: blockId,
        handleId,
        variableType: { type: { definition: 'base-type', value: varType } },
      },
    },
  }
}

function resolveBlockTemplate(step: Extract<LadderStep, { kind: 'block' }>): BlockTemplate {
  const key = step.type.toUpperCase()
  const base = BLOCK_TEMPLATES[key]
  if (base) {
    if (step.executionControl === undefined || step.executionControl === base.executionControl) {
      return {
        ...base,
        wireInPin: step.wireInPin ?? base.wireInPin,
        wireOutPin: step.wireOutPin ?? base.wireOutPin,
      }
    }
    // Override executionControl if caller toggled EN/ENO explicitly.
    const others = base.pins.filter((p) => p.name !== 'EN' && p.name !== 'ENO')
    const pins = step.executionControl
      ? [{ name: 'EN', class: 'input' as const, type: 'BOOL' }, { name: 'ENO', class: 'output' as const, type: 'BOOL' }, ...others]
      : others
    return {
      kind: base.kind,
      executionControl: step.executionControl,
      wireInPin: step.wireInPin ?? (step.executionControl ? 'EN' : others.find((p) => p.class === 'input')?.name ?? 'IN'),
      wireOutPin: step.wireOutPin ?? (step.executionControl ? 'ENO' : others.find((p) => p.class === 'output')?.name ?? 'OUT'),
      pins,
    }
  }
  // Custom / user-defined FB or function inferred from inputs/outputs
  const pins: PinDef[] = []
  const useExec = step.executionControl ?? !step.instance
  if (useExec) pins.push({ name: 'EN', class: 'input', type: 'BOOL' })
  for (const inPin of Object.keys(step.inputs ?? {})) {
    if (inPin !== 'EN') pins.push({ name: inPin, class: 'input', type: 'ANY' })
  }
  if (useExec) pins.push({ name: 'ENO', class: 'output', type: 'BOOL' })
  for (const outPin of Object.keys(step.outputs ?? {})) {
    if (outPin !== 'ENO') pins.push({ name: outPin, class: 'output', type: 'ANY' })
  }
  const wireInPin = step.wireInPin ?? (useExec ? 'EN' : pins.find((p) => p.class === 'input')?.name ?? 'IN')
  const wireOutPin = step.wireOutPin ?? (useExec ? 'ENO' : pins.find((p) => p.class === 'output')?.name ?? 'OUT')
  return {
    kind: step.instance ? 'function-block' : 'function',
    executionControl: useExec,
    wireInPin,
    wireOutPin,
    pins,
  }
}

interface Endpoint {
  nodeId: string
  handleId: string
}

interface LayoutResult {
  entries: Endpoint[]
  exits: Endpoint[]
  maxX: number
  maxY: number
}

function buildStepsLayout(
  steps: LadderStep[],
  startX: number,
  centerY: number,
  nodes: RfNode[],
  edges: RfEdge[],
  incomingEnds: Endpoint[],
): LayoutResult {
  let cursorX = startX
  let prevExits = incomingEnds
  let maxX = startX
  let maxY = centerY + 60
  const allEntries: Endpoint[] = []

  const link = (from: Endpoint, to: Endpoint) => {
    edges.push({
      id: `e_${from.nodeId}_${from.handleId}_${to.nodeId}_${to.handleId}_${randomUUID().slice(0, 6)}`,
      source: from.nodeId,
      sourceHandle: from.handleId,
      target: to.nodeId,
      targetHandle: to.handleId,
      type: 'smoothstep',
    })
  }

  for (const step of steps) {
    if (step.kind === 'contact') {
      const id = `contact_${randomUUID().slice(0, 8)}`
      const node = createContact(id, cursorX, centerY - CONTACT_H / 2, step.var, step.variant ?? 'default')
      nodes.push(node)
      const entry = { nodeId: id, handleId: 'input' }
      const exit = { nodeId: id, handleId: 'output' }
      if (allEntries.length === 0) allEntries.push(entry)
      for (const p of prevExits) link(p, entry)
      prevExits = [exit]
      cursorX += CONTACT_W + STEP_GAP_X
      maxX = Math.max(maxX, cursorX)
    } else if (step.kind === 'coil') {
      const id = `coil_${randomUUID().slice(0, 8)}`
      const node = createCoil(id, cursorX, centerY - COIL_H / 2, step.var, step.variant ?? 'default')
      nodes.push(node)
      const entry = { nodeId: id, handleId: 'input' }
      const exit = { nodeId: id, handleId: 'output' }
      if (allEntries.length === 0) allEntries.push(entry)
      for (const p of prevExits) link(p, entry)
      prevExits = [exit]
      cursorX += COIL_W + STEP_GAP_X
      maxX = Math.max(maxX, cursorX)
    } else if (step.kind === 'block') {
      const tpl = resolveBlockTemplate(step)
      const inPins = tpl.pins.filter((p) => p.class === 'input')
      const outPins = tpl.pins.filter((p) => p.class === 'output')
      const rows = Math.max(inPins.length, outPins.length, 1)
      const blockH = Math.max(128, BLOCK_CONNECTOR_Y + (rows - 1) * BLOCK_CONNECTOR_Y_OFFSET + 32)
      const blockId = `block_${randomUUID().slice(0, 8)}`
      const blockX = cursorX + (Object.keys(step.inputs ?? {}).length > 0 ? VAR_W + 40 : 0)
      const blockY = centerY - BLOCK_CONNECTOR_Y

      const leftHandles = inPins.map((p, idx) =>
        mkHandle(p.name, 'left', 'target', blockX, blockY + BLOCK_CONNECTOR_Y + idx * BLOCK_CONNECTOR_Y_OFFSET, 0, BLOCK_CONNECTOR_Y + idx * BLOCK_CONNECTOR_Y_OFFSET),
      )
      const rightHandles = outPins.map((p, idx) =>
        mkHandle(p.name, 'right', 'source', blockX + BLOCK_W, blockY + BLOCK_CONNECTOR_Y + idx * BLOCK_CONNECTOR_Y_OFFSET, BLOCK_W, BLOCK_CONNECTOR_Y + idx * BLOCK_CONNECTOR_Y_OFFSET),
      )

      const connectedVariables: Array<{ handleId: string; type: 'input' | 'output'; variable: { name: string } }> = []

      const blockNode: RfNode = {
        id: blockId,
        type: 'block',
        position: { x: blockX, y: blockY },
        width: BLOCK_W,
        height: blockH,
        measured: { width: BLOCK_W, height: blockH },
        draggable: true,
        selectable: true,
        data: {
          handles: [...leftHandles, ...rightHandles],
          inputHandles: leftHandles,
          outputHandles: rightHandles,
          inputConnector: leftHandles[0],
          outputConnector: rightHandles[0],
          numericId: nextNumericId(),
          variant: {
            name: step.type.toUpperCase(),
            type: tpl.kind,
            variables: tpl.pins.map((p) => ({
              name: p.name,
              class: p.class,
              type: { definition: p.type.startsWith('ANY') ? 'generic-type' : 'base-type', value: p.type },
            })),
            documentation: '',
            extensible: false,
          },
          variable: { name: step.instance ?? '' },
          executionOrder: 0,
          executionControl: tpl.executionControl,
          lockExecutionControl: tpl.kind === 'function',
          connectedVariables,
          draggable: true,
          selectable: true,
          deletable: true,
        },
      }
      nodes.push(blockNode)

      // Wire incoming rung signal to wireInPin.
      const entry = { nodeId: blockId, handleId: tpl.wireInPin }
      if (allEntries.length === 0) allEntries.push(entry)
      for (const p of prevExits) link(p, entry)

      // Attach variable nodes for non-wire input pins.
      for (const [pinName, expr] of Object.entries(step.inputs ?? {})) {
        const idx = inPins.findIndex((p) => p.name === pinName)
        if (idx === -1) continue
        const pinDef = inPins[idx]
        const pinY = blockY + BLOCK_CONNECTOR_Y + idx * BLOCK_CONNECTOR_Y_OFFSET
        const varId = `var_${randomUUID().slice(0, 8)}`
        const varNode = createVariableNode(varId, blockX - VAR_W - 24, pinY - VAR_H / 2, 'input', expr, blockId, pinName, pinDef.type)
        nodes.push(varNode)
        link({ nodeId: varId, handleId: 'input' }, { nodeId: blockId, handleId: pinName })
        connectedVariables.push({ handleId: pinName, type: 'input', variable: { name: expr } })
      }

      // Attach variable nodes for non-wire output pins.
      let hasOutVars = false
      for (const [pinName, varName] of Object.entries(step.outputs ?? {})) {
        const idx = outPins.findIndex((p) => p.name === pinName)
        if (idx === -1) continue
        hasOutVars = true
        const pinDef = outPins[idx]
        const pinY = blockY + BLOCK_CONNECTOR_Y + idx * BLOCK_CONNECTOR_Y_OFFSET
        const varId = `var_${randomUUID().slice(0, 8)}`
        const varNode = createVariableNode(varId, blockX + BLOCK_W + 24, pinY - VAR_H / 2, 'output', varName, blockId, pinName, pinDef.type)
        nodes.push(varNode)
        link({ nodeId: blockId, handleId: pinName }, { nodeId: varId, handleId: 'output' })
        connectedVariables.push({ handleId: pinName, type: 'output', variable: { name: varName } })
      }

      prevExits = [{ nodeId: blockId, handleId: tpl.wireOutPin }]
      cursorX = blockX + BLOCK_W + (hasOutVars ? VAR_W + 60 : STEP_GAP_X)
      maxX = Math.max(maxX, cursorX)
      maxY = Math.max(maxY, blockY + blockH + 40)
    } else if (step.kind === 'parallel') {
      if (step.branches.length < 2) {
        throw new Error('Parallel block must contain at least 2 branches.')
      }
      const openId = `p_open_${randomUUID().slice(0, 8)}`
      const openNode = createParallel(openId, cursorX, centerY - PARALLEL_H / 2, 'open')
      nodes.push(openNode)
      if (allEntries.length === 0) allEntries.push({ nodeId: openId, handleId: 'input' })
      for (const p of prevExits) link(p, { nodeId: openId, handleId: 'input' })

      const branchStartX = cursorX + 50
      let branchMaxX = branchStartX
      let branchY = centerY
      const branchExits: Endpoint[] = []

      for (let bIdx = 0; bIdx < step.branches.length; bIdx++) {
        const branch = step.branches[bIdx]
        if (branch.length === 0) {
          throw new Error(`Parallel branch ${bIdx} cannot be empty.`)
        }
        const sourceHandle = bIdx === 0 ? 'output-right' : 'output-down'
        const res = buildStepsLayout(
          branch,
          branchStartX,
          branchY,
          nodes,
          edges,
          [{ nodeId: openId, handleId: sourceHandle }],
        )
        branchMaxX = Math.max(branchMaxX, res.maxX)
        maxY = Math.max(maxY, res.maxY)
        branchExits.push(...res.exits)
        branchY = Math.max(branchY + BRANCH_GAP_Y, res.maxY + 20)
      }

      const closeId = `p_close_${randomUUID().slice(0, 8)}`
      const closeNode = createParallel(closeId, branchMaxX + 20, centerY - PARALLEL_H / 2, 'close')
      nodes.push(closeNode)

      branchExits.forEach((exit, idx) => {
        link(exit, { nodeId: closeId, handleId: idx === 0 ? 'input' : 'input-down' })
      })

      prevExits = [{ nodeId: closeId, handleId: 'output-right' }]
      cursorX = branchMaxX + 20 + PARALLEL_W + STEP_GAP_X
      maxX = Math.max(maxX, cursorX)
    }
  }

  return { entries: allEntries, exits: prevExits, maxX, maxY }
}

/** Build a complete `.ld` rung object matching `zodRungLadderStateSchema`. */
function buildRung(index: number, rungDsl: LadderRungDsl): Record<string, unknown> {
  if (rungDsl.flow.length === 0) {
    throw new Error(`Rung ${index + 1} has empty flow.`)
  }
  const nodes: RfNode[] = []
  const edges: RfEdge[] = []

  const leftRailId = `rail_left_${index}`
  const leftRail = createPowerRail(leftRailId, START_X, BASE_Y - RAIL_H / 2, 'left')
  nodes.push(leftRail)

  const layout = buildStepsLayout(
    rungDsl.flow,
    START_X + RAIL_W + 60,
    BASE_Y,
    nodes,
    edges,
    [{ nodeId: leftRailId, handleId: 'left-rail' }],
  )

  const rightRailX = Math.max(layout.maxX + 40, 800)
  const rightRailId = `rail_right_${index}`
  const rightRail = createPowerRail(rightRailId, rightRailX, BASE_Y - RAIL_H / 2, 'right')
  nodes.push(rightRail)

  for (const ex of layout.exits) {
    edges.push({
      id: `e_${ex.nodeId}_${ex.handleId}_${rightRailId}_${randomUUID().slice(0, 6)}`,
      source: ex.nodeId,
      sourceHandle: ex.handleId,
      target: rightRailId,
      targetHandle: 'right-rail',
      type: 'smoothstep',
    })
  }

  const boundsW = Math.max(1200, rightRailX + 120)
  const boundsH = Math.max(240, layout.maxY + 40)

  return {
    id: `rung_${index}_${randomUUID().slice(0, 8)}`,
    comment: rungDsl.comment ?? '',
    defaultBounds: [boundsW, boundsH],
    reactFlowViewport: [boundsW, boundsH],
    nodes,
    edges,
  }
}

function serializeVariablesSection(vars: LadderVariableDecl[]): string {
  const groups: Array<{ cls: NonNullable<LadderVariableDecl['class']>; header: string }> = [
    { cls: 'input', header: 'VAR_INPUT' },
    { cls: 'output', header: 'VAR_OUTPUT' },
    { cls: 'inOut', header: 'VAR_IN_OUT' },
    { cls: 'external', header: 'VAR_EXTERNAL' },
    { cls: 'local', header: 'VAR' },
  ]
  const blocks: string[] = []
  for (const g of groups) {
    const items = vars.filter((v) => (v.class ?? 'local') === g.cls)
    if (items.length === 0 && g.cls !== 'local') continue
    if (items.length === 0 && g.cls === 'local' && blocks.length > 0) continue
    const lines = items.map((v) => {
      const init = v.initialValue !== undefined ? ` := ${v.initialValue}` : ''
      return `    ${v.name} : ${v.type}${init};`
    })
    blocks.push([`  ${g.header}`, ...lines, '  END_VAR'].join('\n'))
  }
  return blocks.join('\n')
}

/** Generate complete hybrid `.ld` file content (header + VAR declarations + JSON body + END keyword). */
export function buildLadderPouFile(spec: LadderPouSpec): { content: string; rungCount: number } {
  if (!/^[A-Za-z_]\w*$/.test(spec.name)) {
    throw new Error(`Invalid POU name "${spec.name}".`)
  }
  const kind = spec.kind ?? 'program'
  const openKw = kind === 'function-block' ? 'FUNCTION_BLOCK' : 'PROGRAM'
  const closeKw = kind === 'function-block' ? 'END_FUNCTION_BLOCK' : 'END_PROGRAM'

  const rungs = spec.rungs.map((r, i) => buildRung(i, r))
  const bodyJson = JSON.stringify({ name: spec.name, rungs }, null, 2)
  const docComment = spec.documentation ? `(* ${spec.documentation} *)\n` : ''
  const varsSection = serializeVariablesSection(spec.variables)

  const content = `${docComment}${openKw} ${spec.name}\n${varsSection}\n\n${bodyJson}\n${closeKw}\n`
  return { content, rungCount: rungs.length }
}

/** Produce a compact, low-token summary of an existing `.ld` file without dumping raw coordinates. */
export function summarizeLadderPouFile(rawContent: string): {
  header: string
  variablesSection: string
  rungs: Array<{ index: number; comment: string; summary: string[] }>
} {
  const bodyMatch = rawContent.match(/^\{[\s\S]*^\}/m)
  const headerIdx = rawContent.search(/^(PROGRAM|FUNCTION_BLOCK)\b/m)
  const header = headerIdx >= 0 ? rawContent.slice(headerIdx, rawContent.indexOf('\n', headerIdx)).trim() : ''
  const bodyStart = bodyMatch?.index ?? rawContent.length
  const variablesSection = rawContent.slice(Math.max(0, headerIdx), bodyStart).trim()

  if (!bodyMatch) {
    return { header, variablesSection, rungs: [] }
  }

  const body = JSON.parse(bodyMatch[0]) as {
    rungs?: Array<{
      comment?: string
      nodes?: Array<{ type?: string; data?: Record<string, unknown> }>
    }>
  }

  const rungs = (body.rungs ?? []).map((r, index) => {
    const items: string[] = []
    for (const node of r.nodes ?? []) {
      const data = node.data ?? {}
      const varName = (data.variable as { name?: string } | undefined)?.name ?? ''
      if (node.type === 'contact') {
        items.push(`CONTACT(${String(data.variant ?? 'default')} ${varName})`)
      } else if (node.type === 'coil') {
        items.push(`COIL(${String(data.variant ?? 'default')} ${varName})`)
      } else if (node.type === 'block') {
        const typeName = (data.variant as { name?: string } | undefined)?.name ?? '?'
        items.push(`BLOCK(${typeName}${varName ? `:${varName}` : ''})`)
      } else if (node.type === 'parallel') {
        items.push(`PARALLEL(${String(data.type ?? '?')})`)
      }
    }
    return {
      index,
      comment: r.comment ?? '',
      summary: items,
    }
  })

  return { header, variablesSection, rungs }
}
