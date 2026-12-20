import assert from 'node:assert/strict'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { assertContainedPath } from '../src/config.js'
import { buildAndWriteScene, inspectSceneFile } from '../src/factoryio/scene-builder.js'
import { sendDebugSocketRequest } from '../src/openplc/debug-socket.js'
import { validateIoContract } from '../src/openplc/io-contract.js'
import { buildLadderPouFile, summarizeLadderPouFile } from '../src/openplc/ladder-builder.js'

test('assertContainedPath allows inside root and blocks traversal', () => {
  const root = '/home/setyanoegraha/Projects'
  const ok = assertContainedPath('/home/setyanoegraha/Projects/demo', [root])
  assert.equal(ok, '/home/setyanoegraha/Projects/demo')
  assert.throws(() => assertContainedPath('/home/setyanoegraha/Projects/../.ssh/id_rsa', [root]), /outside allowed/)
})

test('validateIoContract enforces Runtime v4 %QX/%QW rules and rejects %M and unbacked %IX', () => {
  const valid = validateIoContract([
    { name: 'SensorBox', type: 'BOOL', location: '%QX4.0' },
    { name: 'ConveyorRun', type: 'BOOL', location: '%QX0.0' },
    { name: 'TankLevel', type: 'INT', location: '%QW16' },
  ])
  assert.equal(valid.modbusMapping.length, 3)
  assert.equal(valid.modbusMapping[0].modbusKind, 'Coil')
  assert.equal(valid.modbusMapping[0].modbusOffset, 32)
  assert.equal(valid.modbusMapping[1].modbusKind, 'Coil')
  assert.equal(valid.modbusMapping[1].modbusOffset, 0)
  assert.equal(valid.modbusMapping[2].modbusKind, 'HoldingRegister')
  assert.equal(valid.modbusMapping[2].modbusOffset, 16)

  assert.throws(() => validateIoContract([{ name: 'Flag', type: 'BOOL', location: '%MX0.0' }]), /%M memory/)
  assert.throws(() => validateIoContract([{ name: 'Unbacked', type: 'BOOL', location: '%IX0.0' }]), /read-only/)
  assert.throws(() => validateIoContract([{ name: 'BadType', type: 'INT', location: '%QX0.0' }]), /requires type BOOL/)
  assert.throws(() => validateIoContract([{ name: 'TooHigh', type: 'BOOL', location: '%QX8.0' }]), /exceeds default 64-bit/)
})

test('buildLadderPouFile generates valid Ladder JSON and round-trips summary', () => {
  const { content, rungCount } = buildLadderPouFile({
    name: 'main',
    variables: [
      { name: 'StartBtn', type: 'BOOL', class: 'external' },
      { name: 'StopBtn', type: 'BOOL', class: 'external' },
      { name: 'ConveyorRun', type: 'BOOL', class: 'external' },
      { name: 'DelayTimer', type: 'TON', class: 'local' },
    ],
    rungs: [
      {
        comment: 'Start/Stop latch with timer',
        flow: [
          {
            kind: 'parallel',
            branches: [
              [{ kind: 'contact', var: 'StartBtn' }],
              [{ kind: 'contact', var: 'ConveyorRun' }],
            ],
          },
          { kind: 'contact', var: 'StopBtn', variant: 'negated' },
          { kind: 'block', type: 'TON', instance: 'DelayTimer', inputs: { PT: 'T#500ms' } },
          { kind: 'coil', var: 'ConveyorRun' },
        ],
      },
    ],
  })

  assert.equal(rungCount, 1)
  assert.match(content, /^PROGRAM main/m)
  assert.match(content, /VAR_EXTERNAL/)
  assert.match(content, /"left-rail"/)
  assert.match(content, /"right-rail"/)

  const summary = summarizeLadderPouFile(content)
  assert.equal(summary.rungs.length, 1)
  assert.ok(summary.rungs[0].summary.includes('BLOCK(TON:DelayTimer)'))
  assert.ok(summary.rungs[0].summary.includes('COIL(default ConveyorRun)'))
})

test('buildAndWriteScene generates valid Factory I/O XML with ModbusTCPClient mapping', () => {
  const dir = mkdtempSync(join(tmpdir(), 'fio-scene-test-'))
  try {
    const scenePath = join(dir, 'test.factoryio')
    const built = buildAndWriteScene(scenePath, {
      description: 'Test conveyor scene',
      objects: [
        { prefabName: 'RollerConveyor4M', position: { x: 272, z: 139 }, yaw: 180, pinRenames: { Conveyor: 'Conv_Motor' } },
        { prefabName: 'RetroreflectivePhotoelectricSensor', position: { x: 268, y: 5, z: 124 }, yaw: 0, pinRenames: { Sensor: 'Box_At_End' } },
        { prefabName: 'StackableBox', position: { x: 272, y: 6, z: 152 }, yaw: 0 },
      ],
      modbusBindings: [
        { kind: 'BitInput', index: 0, pinName: 'Box_At_End' },
        { kind: 'BitOutput', index: 0, pinName: 'Conv_Motor' },
      ],
    })

    assert.equal(built.objectsCount, 3)
    assert.equal(built.bindingsCount, 2)

    const inspected = inspectSceneFile(scenePath) as {
      objectCount: number
      modbusBindings: Array<{ slot: string; resolvedPin?: { name: string } }>
    }
    assert.equal(inspected.objectCount, 3)
    assert.equal(inspected.modbusBindings[0].slot, 'BitInput0')
    assert.equal(inspected.modbusBindings[0].resolvedPin?.name, 'Box_At_End')
    assert.equal(inspected.modbusBindings[1].slot, 'BitOutput0')
    assert.equal(inspected.modbusBindings[1].resolvedPin?.name, 'Conv_Motor')
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('sendDebugSocketRequest handles NDJSON framing and id correlation', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'oplc-sock-test-'))
  const sockPath = join(dir, 'test.sock')
  const srv = createServer((conn) => {
    conn.on('data', (chunk) => {
      const req = JSON.parse(chunk.toString('utf-8').trim()) as { id: number; kind: string }
      conn.write(JSON.stringify({ id: req.id, ok: true, data: { kind: req.kind, values: [{ name: 'main:x', value: true }] } }) + '\n')
    })
  })
  await new Promise<void>((resolve) => srv.listen(sockPath, resolve))

  try {
    const res = await sendDebugSocketRequest(sockPath, { kind: 'read', names: ['main:x'] })
    assert.equal(res.ok, true)
    assert.equal(res.data?.kind, 'read')
  } finally {
    await new Promise<void>((resolve) => srv.close(() => resolve()))
    rmSync(dir, { recursive: true, force: true })
  }
})

const stockScenesDir = process.env.FACTORYIO_TEST_SCENES_DIR
const stockSceneOptions = { skip: !stockScenesDir && 'Factory I/O stock scene fixtures were not supplied' }

test('buildAndWriteScene clones baseScenePath, appends DigitalDisplay, toggles Emitter parts, and wires Modbus', stockSceneOptions, () => {
  const dir = mkdtempSync(join(tmpdir(), 'fio-clone-test-'))
  try {
    const outPath = join(dir, 'sorting_cloned.factoryio')
    const built = buildAndWriteScene(outPath, {
      baseScenePath: join(stockScenesDir!, 'Sorting Station.factoryio'),
      emitterParts: { RawMaterialMetal: true, ProductBaseMetal: true, ProductLidMetal: true },
      objects: [
        {
          prefabName: 'DigitalDisplay',
          position: { x: 272, y: 10, z: 158 },
          yaw: 0,
          pinRenames: { '*': 'Counter Total' },
        },
      ],
      modbusBindings: [
        { kind: 'BitInput', index: 0, pinName: 'At exit' },
        { kind: 'BitOutput', index: 0, pinName: 'Entry conveyor' },
        { kind: 'NumericInput', index: 0, pinName: 'Vision sensor' },
        { kind: 'NumericOutput', index: 0, pinName: 'Counter 1' },
        { kind: 'NumericOutput', index: 3, pinName: 'Counter Total' },
      ],
      scaleFactor: 1,
    })

    assert.equal(built.objectsCount, 39)
    assert.equal(built.bindingsCount, 5)
    const inspected = inspectSceneFile(outPath) as {
      objectCount: number
      modbusBindings: Array<{ slot: string; resolvedPin?: { name: string } }>
    }
    assert.equal(inspected.objectCount, 39)
    assert.ok(inspected.modbusBindings.some((b) => b.slot === 'NumericOutput3' && b.resolvedPin?.name === 'Counter Total'))
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('buildAndWriteScene clears UseForcedValue when clearForcedValues is true', stockSceneOptions, () => {
  const dir = mkdtempSync(join(tmpdir(), 'fio-wh-test-'))
  try {
    const outPath = join(dir, 'warehouse_cloned.factoryio')
    const built = buildAndWriteScene(outPath, {
      baseScenePath: join(stockScenesDir!, 'Automated Warehouse.factoryio'),
      clearForcedValues: true,
      objects: [
        {
          prefabName: 'DigitalDisplay',
          position: { x: 286, y: 10, z: 167 },
          yaw: 0,
          pinRenames: { '*': 'Display Slot' },
        },
        {
          prefabName: 'DigitalDisplay',
          position: { x: 286, y: 10, z: 169 },
          yaw: 0,
          pinRenames: { '*': 'Display Stored' },
        },
      ],
      modbusBindings: [
        { kind: 'NumericOutput', index: 0, pinName: 'Target Position' },
        { kind: 'NumericOutput', index: 1, pinName: 'Display Slot' },
        { kind: 'NumericOutput', index: 2, pinName: 'Display Stored' },
        { kind: 'BitInput', index: 0, pinName: 'At Entry' },
        { kind: 'BitOutput', index: 0, pinName: 'Emitter' },
      ],
      scaleFactor: 1,
    })

    assert.equal(built.bindingsCount, 5)
    const xml = readFileSync(outPath, 'utf-8')
    assert.equal(xml.includes('UseForcedValue="True"'), false)
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('buildAndWriteScene rejects ambiguous pin names, duplicate Modbus slots, and applies custom camera + FineRotation reset', () => {
  const dir = mkdtempSync(join(tmpdir(), 'fio-guard-test-'))
  try {
    const dupPinPath = join(dir, 'dup-pin.factoryio')
    assert.throws(
      () =>
        buildAndWriteScene(dupPinPath, {
          objects: [
            { prefabName: 'RollerConveyor4M', position: { x: 240, z: 120 }, yaw: 0 },
            { prefabName: 'RollerConveyor4M', position: { x: 240, z: 152 }, yaw: 0 },
          ],
          modbusBindings: [{ kind: 'BitOutput', index: 0, pinName: 'Conveyor' }],
        }),
      /ambiguous pin "Conveyor"/,
    )

    const dupSlotPath = join(dir, 'dup-slot.factoryio')
    assert.throws(
      () =>
        buildAndWriteScene(dupSlotPath, {
          objects: [
            { prefabName: 'RollerConveyor4M', position: { x: 240, z: 120 }, yaw: 0, pinRenames: { Conveyor: 'Conv_A' } },
            { prefabName: 'RollerConveyor4M', position: { x: 240, z: 152 }, yaw: 0, pinRenames: { Conveyor: 'Conv_B' } },
          ],
          modbusBindings: [
            { kind: 'BitOutput', index: 0, pinName: 'Conv_A' },
            { kind: 'BitOutput', index: 0, pinName: 'Conv_B' },
          ],
        }),
      /Duplicate Modbus binding slot "BitOutput0"/,
    )

    const camPath = join(dir, 'custom-cam.factoryio')
    buildAndWriteScene(camPath, {
      objects: [{ prefabName: 'RollerConveyor4M', position: { x: 240, z: 120 }, yaw: 90, pinRenames: { Conveyor: 'Conv_Main' } }],
      modbusBindings: [{ kind: 'BitOutput', index: 0, pinName: 'Conv_Main' }],
      camera: { position: { x: 10, y: 6, z: 12 }, pivot: { x: 30, y: 1, z: 15 } },
    })
    const xml = readFileSync(camPath, 'utf-8')
    assert.match(xml, /<CameraPosition X="10" Y="6" Z="12" \/>/)
    assert.match(xml, /<PivotPosition X="30" Y="1" Z="15" \/>/)
    assert.match(xml, /<FineRotation>0<\/FineRotation>/)
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})
