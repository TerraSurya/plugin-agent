import { randomUUID } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname } from 'node:path'
import { XMLParser } from 'fast-xml-parser'
import { getPrefabEntry } from './catalog.js'

export type YawDegrees = 0 | 90 | 180 | 270

export interface SceneObjectSpec {
  id?: string
  prefabName: string
  position: { x: number; y?: number; z: number }
  yaw?: YawDegrees
  pinRenames?: Record<string, string>
  locked?: boolean
}

export interface ModbusBindingSpec {
  kind: 'BitInput' | 'BitOutput' | 'NumericInput' | 'NumericOutput'
  index: number
  /** Matches `pinName` on an object in the scene (e.g. "Conveyor", "Sensor"). */
  pinName: string
}

export interface SceneBuildSpec {
  description?: string
  baseScenePath?: string
  emitterParts?: Record<string, boolean>
  clearForcedValues?: boolean
  objects: SceneObjectSpec[]
  modbusBindings?: ModbusBindingSpec[]
  pointIoOffset?: {
    bitInput?: number
    bitOutput?: number
    numericInput?: number
    numericOutput?: number
  }
  readCoils?: boolean
  readHoldingRegisters?: boolean
  scaleFactor?: number
  camera?: {
    position: { x: number; y: number; z: number }
    pivot: { x: number; y: number; z: number }
  }
}

const xmlParser = new XMLParser({
  ignoreAttributes: false,
  attributeNamePrefix: '@_',
  preserveOrder: false,
  isArray: (name) =>
    [
      'Object',
      'GroupIO',
      'OperatingMode',
      'BinaryInput',
      'BinaryOutput',
      'AnalogueInput',
      'AnalogueOutput',
      'IntInput',
      'IntOutput',
      'FloatInput',
      'FloatOutput',
    ].includes(name),
})

const YAW_TRANSFORMS: Record<
  YawDegrees,
  {
    rot: { X: string; Y: string; Z: string; W: string }
    fwd: { X: string; Y: string; Z: string }
    up: { X: string; Y: string; Z: string }
    right: { X: string; Y: string; Z: string }
  }
> = {
  0: {
    rot: { X: '0', Y: '0', Z: '0', W: '1' },
    fwd: { X: '0', Y: '0', Z: '1' },
    up: { X: '0', Y: '1', Z: '0' },
    right: { X: '1', Y: '0', Z: '0' },
  },
  90: {
    rot: { X: '0', Y: '0.7071068', Z: '0', W: '0.7071068' },
    fwd: { X: '1', Y: '0', Z: '0' },
    up: { X: '0', Y: '1', Z: '0' },
    right: { X: '0', Y: '0', Z: '-1' },
  },
  180: {
    rot: { X: '0', Y: '-1', Z: '0', W: '0' },
    fwd: { X: '0', Y: '0', Z: '-1' },
    up: { X: '0', Y: '1', Z: '0' },
    right: { X: '-1', Y: '0', Z: '0' },
  },
  270: {
    rot: { X: '0', Y: '-0.7071068', Z: '0', W: '0.7071068' },
    fwd: { X: '-1', Y: '0', Z: '0' },
    up: { X: '0', Y: '1', Z: '0' },
    right: { X: '0', Y: '0', Z: '1' },
  },
}

const DEFAULT_DRIVERS_HEADER = `  <Drivers CurrentDriver="64" RunInputKey="1c6d4043-4ecc-4946-a0b4-3e0dd35962ae" PauseInputKey="37a8b0a0-76ca-4bd8-9ab4-c8698416cd09" ResetInputKey="2e2113ab-73ed-4ee1-b5ed-d0a9cdd60b59" TimeScaleInputKey="6b88f411-e650-43fe-90c6-0ea74ada76ce" RunOutputKey="7754fab1-ed21-4fca-9ab9-45e844cd4766" PauseOutputKey="41b90af6-25d1-4fa8-aaec-724f79701be1" ResetOutputKey="01936c60-0201-4d54-aad2-0734eb391d35" CameraIndexOutputKey="f0855715-c7e4-48b3-8174-0fc06299798c">
    <Advantech4750 />
    <Advantech4704 />
    <AllenBradleyLogix5000 />
    <AllenBradleyMicro800 />
    <AllenBradleyMicroLogix />
    <AllenBradleySLC5 />
    <Automgen />
    <ControlIO />
    <MHJ />
    <ModbusTCPClient>
      __MODBUS_CLIENT_BODY__
    </ModbusTCPClient>
    <ModbusTCPServer />
    <OPCClientDA>
      <Server Url="" Name="" ItemCount="0" MaxItemCount="32" StartsWithFilter="" ContainsFilter="" />
    </OPCClientDA>
    <SiemensLOGOTCP />
    <SiemensS7300S7400TCP />
    <SiemensS71200S71500TCP />
    <SiemensS7PLCSIM />
  </Drivers>`

function escapeXmlAttr(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
}

function resolvePinRename(pinRenames: Record<string, string> | undefined, oldName: string): string {
  if (!pinRenames) return oldName
  if (pinRenames[oldName] !== undefined) return pinRenames[oldName]
  const norm = (s: string) => s.toLowerCase().replace(/[\s_-]+/g, '')
  const target = norm(oldName)
  for (const [k, v] of Object.entries(pinRenames)) {
    if (norm(k) === target) return v
  }
  return pinRenames['*'] ?? oldName
}

/** Instantiate an `<Object>` XML block from a catalog prefab with fresh UUIDs, sequential IO addresses, and clean flags. */
function buildObjectXmlFromCatalog(
  spec: SceneObjectSpec,
  addressCounters: Map<string, number>,
): {
  xml: string
  pins: Array<{ tag: string; name: string; key: string }>
} {
  const prefab = getPrefabEntry(spec.prefabName)
  if (!prefab.rawSampleXml) {
    throw new Error(`Prefab "${spec.prefabName}" has no raw template XML in catalog.`)
  }

  let xml = prefab.rawSampleXml
  const newProxyKey = randomUUID()
  const y = spec.position.y ?? prefab.defaultPositionY
  const t = spec.yaw !== undefined ? YAW_TRANSFORMS[spec.yaw] : {
    rot: prefab.defaultRotation,
    fwd: prefab.defaultForward,
    up: prefab.defaultUp,
    right: prefab.defaultRight,
  }

  // Update Locked, Proxy Key, Position, Rotation, Forward, Up, Right.
  xml = xml.replace(/<Object\b[^>]*>/, `<Object Locked="${spec.locked ? 'True' : 'False'}" GroupKey="00000000-0000-0000-0000-000000000000">`)
  xml = xml.replace(/(<Proxy\b[^>]*\bKey=")[^"]+(")/, `$1${newProxyKey}$2`)
  xml = xml.replace(/<Position\b[^/]*\/>/, `<Position X="${spec.position.x}" Y="${y}" Z="${spec.position.z}" />`)
  xml = xml.replace(/<Rotation\b[^/]*\/>/, `<Rotation X="${t.rot.X}" Y="${t.rot.Y}" Z="${t.rot.Z}" W="${t.rot.W}" />`)
  xml = xml.replace(/<FineRotation>[^<]*<\/FineRotation>/, '<FineRotation>0</FineRotation>')
  xml = xml.replace(/<FinePosition>[^<]*<\/FinePosition>/, '<FinePosition>0</FinePosition>')
  xml = xml.replace(/<Forward\b[^/]*\/>/, `<Forward X="${t.fwd.X}" Y="${t.fwd.Y}" Z="${t.fwd.Z}" />`)
  xml = xml.replace(/<Up\b[^/]*\/>/, `<Up X="${t.up.X}" Y="${t.up.Y}" Z="${t.up.Z}" />`)
  xml = xml.replace(/<Right\b[^/]*\/>/, `<Right X="${t.right.X}" Y="${t.right.Y}" Z="${t.right.Z}" />`)

  // Re-key, assign unique sequential Address per IO tag kind, reset inherited force flags, and rename pins.
  const pins: Array<{ tag: string; name: string; key: string }> = []
  const ioTagRegex = /<(BinaryInput|BinaryOutput|AnalogueInput|AnalogueOutput|IntInput|IntOutput|FloatInput|FloatOutput)\b([^>]*)\/>/g
  xml = xml.replace(ioTagRegex, (_full, tag: string, attrs: string) => {
    const nameMatch = /\bName="([^"]*)"/.exec(attrs)
    const oldName = nameMatch ? nameMatch[1] : tag
    const newName = resolvePinRename(spec.pinRenames, oldName)
    const newKey = randomUUID()
    const addr = addressCounters.get(tag) ?? 0
    addressCounters.set(tag, addr + 1)
    pins.push({ tag, name: newName, key: newKey })

    let updated = attrs
      .replace(/\bKey="[^"]*"/, `Key="${newKey}"`)
      .replace(/\bName="[^"]*"/, `Name="${escapeXmlAttr(newName)}"`)
      .replace(/\bAddress="[^"]*"/, `Address="${addr}"`)
      .replace(/\bUseForcedValue="[^"]*"/, 'UseForcedValue="False"')
      .replace(/\bForcedValue="[^"]*"/, 'ForcedValue="False"')
    if (!/\bKey="/.test(updated)) updated += ` Key="${newKey}"`
    if (!/\bAddress="/.test(updated)) updated += ` Address="${addr}"`
    return `<${tag}${updated}/>`
  })

  return { xml, pins }
}

function buildModbusClientBody(
  bindings: ModbusBindingSpec[],
  pinLookup: Map<string, string>,
  duplicatePins: Set<string>,
  spec: Pick<SceneBuildSpec, 'pointIoOffset' | 'readCoils' | 'readHoldingRegisters' | 'scaleFactor'>,
): string {
  const counts = { BitInput: 0, BitOutput: 0, NumericInput: 0, NumericOutput: 0 }
  const seenSlots = new Set<string>()
  const lines: string[] = []

  const sorted = [...bindings].sort((a, b) => a.index - b.index)
  for (const b of sorted) {
    const slotKey = `${b.kind}:${b.index}`
    if (seenSlots.has(slotKey)) {
      throw new Error(`Duplicate Modbus binding slot "${b.kind}${b.index}". Each kind+index slot must be unique.`)
    }
    seenSlots.add(slotKey)
    if (duplicatePins.has(b.pinName)) {
      throw new Error(
        `Modbus binding references ambiguous pin "${b.pinName}" (present on multiple objects). Disambiguate with pinRenames.`,
      )
    }
    const key = pinLookup.get(b.pinName)
    if (!key) {
      throw new Error(`Modbus binding references unknown pin "${b.pinName}". Available pins: ${[...pinLookup.keys()].join(', ')}`)
    }
    counts[b.kind] = Math.max(counts[b.kind], b.index + 1)
    lines.push(`      <${b.kind}${b.index} PointIOKey="${key}" />`)
  }

  const off = spec.pointIoOffset ?? {}
  const bitInOff = off.bitInput ?? 32
  const bitOutOff = off.bitOutput ?? 0
  const numInOff = off.numericInput ?? 16
  const numOutOff = off.numericOutput ?? 0
  const readCoils = spec.readCoils === false ? 'False' : 'True'
  const readHold = spec.readHoldingRegisters === false ? 'False' : 'True'

  return [
    `<PointIOCount BitInputCount="${counts.BitInput}" BitOutputCount="${counts.BitOutput}" FloatInputCount="0" FloatOutputCount="0" IntInputCount="0" IntOutputCount="0" NumericInputCount="${counts.NumericInput}" NumericOutputCount="${counts.NumericOutput}" />`,
    `      <PointIOOffset BitInputOffset="${bitInOff}" BitOutputOffset="${bitOutOff}" FloatInputOffset="0" FloatOutputOffset="0" IntInputOffset="0" IntOutputOffset="0" NumericInputOffset="${numInOff}" NumericOutputOffset="${numOutOff}" />`,
    ...lines,
    `      <Properties ReadCoils="${readCoils}" ReadHoldingRegisters="${readHold}" ScaleFactor="${spec.scaleFactor ?? 100}" />`,
  ].join('\n')
}

const IO_TAG_RE = /<(BinaryInput|BinaryOutput|AnalogueInput|AnalogueOutput|IntInput|IntOutput|FloatInput|FloatOutput)\b([^>]*)\/>/g

function normalizeClonedObjectXml(
  rawObjXml: string,
  addressCounters: Map<string, number>,
  emitterParts?: Record<string, boolean>,
  clearForcedValues?: boolean,
): { xml: string; pins: Array<{ tag: string; name: string; key: string }> } {
  const pins: Array<{ tag: string; name: string; key: string }> = []
  let xml = rawObjXml.replace(IO_TAG_RE, (_full, tag: string, attrs: string) => {
    const nameMatch = /\bName="([^"]*)"/.exec(attrs)
    const keyMatch = /\bKey="([^"]*)"/.exec(attrs)
    const name = nameMatch ? nameMatch[1] : tag
    const key = keyMatch ? keyMatch[1] : randomUUID()
    const addr = addressCounters.get(tag) ?? 0
    addressCounters.set(tag, addr + 1)
    pins.push({ tag, name, key })

    let updated = attrs.replace(/\bAddress="[^"]*"/, `Address="${addr}"`)
    if (!/\bAddress="/.test(updated)) updated += ` Address="${addr}"`
    if (!/\bKey="/.test(updated)) updated += ` Key="${key}"`
    if (clearForcedValues) {
      updated = updated
        .replace(/\bUseForcedValue="[^"]*"/, 'UseForcedValue="False"')
        .replace(/\bForcedValue="[^"]*"/, 'ForcedValue="False"')
    }
    return `<${tag}${updated}/>`
  })

  if (emitterParts && /<Emitter\b/.test(xml)) {
    xml = xml.replace(/<Parts\b([^>]*)\/>/, (_m, partsAttrs: string) => {
      let updated = partsAttrs
      for (const [partName, enabled] of Object.entries(emitterParts)) {
        const val = enabled ? 'True' : 'False'
        const attrRe = new RegExp(`\\b${partName}="[^"]*"`)
        if (attrRe.test(updated)) {
          updated = updated.replace(attrRe, `${partName}="${val}"`)
        } else {
          updated += ` ${partName}="${val}"`
        }
      }
      return `<Parts${updated}/>`
    })
  }

  return { xml, pins }
}

/** Create or overwrite a `.factoryio` XML scene with 3D objects and Modbus TCP Client mappings. */
export function buildAndWriteScene(
  outputPath: string,
  spec: SceneBuildSpec,
): { outputPath: string; objectsCount: number; pins: Array<{ tag: string; name: string; key: string }>; bindingsCount: number } {
  const allPins: Array<{ tag: string; name: string; key: string }> = []
  const objectXmlBlocks: string[] = []
  const addressCounters = new Map<string, number>()

  let baseCameraXml: string | undefined
  if (spec.baseScenePath) {
    if (!existsSync(spec.baseScenePath)) {
      throw new Error(`Base scene file not found: ${spec.baseScenePath}`)
    }
    const baseRaw = readFileSync(spec.baseScenePath, 'utf-8').replace(/^\uFEFF/, '')
    baseCameraXml = baseRaw.match(/<Camera\b[\s\S]*?<\/Camera>/)?.[0]
    const rawObjects = baseRaw.match(/<Object\b[\s\S]*?<\/Object>/g) ?? []
    for (const rawObj of rawObjects) {
      const cloned = normalizeClonedObjectXml(rawObj, addressCounters, spec.emitterParts, spec.clearForcedValues)
      objectXmlBlocks.push(`  ${cloned.xml}`)
      allPins.push(...cloned.pins)
    }
  }

  for (const objSpec of spec.objects) {
    const built = buildObjectXmlFromCatalog(objSpec, addressCounters)
    objectXmlBlocks.push(`  ${built.xml}`)
    allPins.push(...built.pins)
  }

  const pinLookup = new Map<string, string>()
  const duplicatePins = new Set<string>()
  for (const p of allPins) {
    if (pinLookup.has(p.name)) {
      duplicatePins.add(p.name)
    }
    pinLookup.set(p.name, p.key)
  }

  const modbusBody = buildModbusClientBody(spec.modbusBindings ?? [], pinLookup, duplicatePins, spec)
  const driversXml = DEFAULT_DRIVERS_HEADER.replace('__MODBUS_CLIENT_BODY__', modbusBody)

  let cameraXml = spec.camera ? undefined : baseCameraXml
  if (!cameraXml) {
    let camX: number
    let camY: number
    let camZ: number
    let pivotX: number
    let pivotY: number
    let pivotZ: number
    if (spec.camera) {
      camX = +spec.camera.position.x.toFixed(3)
      camY = +spec.camera.position.y.toFixed(3)
      camZ = +spec.camera.position.z.toFixed(3)
      pivotX = +spec.camera.pivot.x.toFixed(3)
      pivotY = +spec.camera.pivot.y.toFixed(3)
      pivotZ = +spec.camera.pivot.z.toFixed(3)
    } else {
      // Object coordinates are in 0.125m (1/8m) voxel units; Camera positions are in meters.
      const xs = spec.objects.map((o) => o.position.x)
      const ys = spec.objects.map((o) => o.position.y ?? 2)
      const zs = spec.objects.map((o) => o.position.z)
      const minX = xs.length ? Math.min(...xs) : 0
      const maxX = xs.length ? Math.max(...xs) : 0
      const maxY = ys.length ? Math.max(...ys) : 2
      const minZ = zs.length ? Math.min(...zs) : 0
      const maxZ = zs.length ? Math.max(...zs) : 0
      const spanMeters = Math.max((maxX - minX) * 0.125, (maxZ - minZ) * 0.125, 4.0)
      pivotX = +(((minX + maxX) / 2) * 0.125).toFixed(3)
      pivotY = +((maxY * 0.5) * 0.125 + 0.4).toFixed(3)
      pivotZ = +(((minZ + maxZ) / 2) * 0.125).toFixed(3)
      camX = +(pivotX - spanMeters * 0.75).toFixed(3)
      camY = +(pivotY + spanMeters * 0.55 + 1.0).toFixed(3)
      camZ = +(pivotZ + spanMeters * 0.75).toFixed(3)
    }
    cameraXml = [
      `  <Camera>`,
      `    <CameraPosition Name="Camera 0" Type="OrbitCamera">`,
      `      <Data>`,
      `        <CameraPosition X="${camX}" Y="${camY}" Z="${camZ}" />`,
      `        <PivotPosition X="${pivotX}" Y="${pivotY}" Z="${pivotZ}" />`,
      `      </Data>`,
      `    </CameraPosition>`,
      `    <CameraPosition Name="Current" Type="OrbitCamera">`,
      `      <Data>`,
      `        <CameraPosition X="${camX}" Y="${camY}" Z="${camZ}" />`,
      `        <PivotPosition X="${pivotX}" Y="${pivotY}" Z="${pivotZ}" />`,
      `      </Data>`,
      `    </CameraPosition>`,
      `  </Camera>`,
    ].join('\n')
  } else {
    cameraXml = `  ${cameraXml}`
  }

  const now = new Date()
  const header = `<FactoryIO Type="PreBuiltSavedScene" Year="${now.getUTCFullYear()}" Month="${now.getUTCMonth() + 1}" Day="${now.getUTCDate()}" Hour="${now.getUTCHours()}" Minute="${now.getUTCMinutes()}" Second="${now.getUTCSeconds()}" Version="2.5.10" GUID="${randomUUID()}">`

  const xmlDoc = [
    header,
    `  <Description Data="${escapeXmlAttr(spec.description ?? 'Generated by openplc-factoryio-mcp')}" />`,
    cameraXml,
    ...objectXmlBlocks,
    `  <Instructor Password="" LockCurrentParts="False" RunModeOnly="False" HideFailures="False" />`,
    driversXml,
    `</FactoryIO>\n`,
  ].join('\n')

  mkdirSync(dirname(outputPath), { recursive: true })
  writeFileSync(outputPath, '\uFEFF' + xmlDoc, 'utf-8')

  return {
    outputPath,
    objectsCount: objectXmlBlocks.length,
    pins: allPins,
    bindingsCount: spec.modbusBindings?.length ?? 0,
  }
}

/** Return a concise summary of an existing `.factoryio` scene (strips base64 Screenshot & verbose XML). */
export function inspectSceneFile(scenePath: string): Record<string, unknown> {
  if (!existsSync(scenePath)) {
    throw new Error(`Scene file not found: ${scenePath}`)
  }
  const raw = readFileSync(scenePath, 'utf-8').replace(/^\uFEFF/, '')
  const parsed = xmlParser.parse(raw) as { FactoryIO?: Record<string, unknown> }
  const root = parsed.FactoryIO ?? {}
  const objects = (root.Object as Array<Record<string, unknown>> | undefined) ?? []

  const keyToPin = new Map<string, { prefab: string; tag: string; name: string }>()
  const summaryObjects = objects.map((obj) => {
    const proxy = (obj.Proxy ?? {}) as Record<string, unknown>
    const pos = (proxy.Position ?? {}) as Record<string, unknown>
    const prefab = String(proxy['@_PrefabName'] ?? '')
    const pins: Array<{ tag: string; name: string; key: string }> = []
    const omList = (obj.OperatingMode as Array<Record<string, unknown>> | undefined) ?? []
    for (const om of omList) {
      const groups = (om.GroupIO as Array<Record<string, unknown>> | undefined) ?? []
      for (const g of groups) {
        for (const tag of ['BinaryInput', 'BinaryOutput', 'AnalogueInput', 'AnalogueOutput', 'IntInput', 'IntOutput', 'FloatInput', 'FloatOutput']) {
          const items = (g[tag] as Array<Record<string, unknown>> | undefined) ?? []
          for (const item of items) {
            const name = String(item['@_Name'] ?? tag)
            const key = String(item['@_Key'] ?? '')
            pins.push({ tag, name, key })
            if (key) keyToPin.set(key, { prefab, tag, name })
          }
        }
      }
    }
    return {
      prefab,
      key: proxy['@_Key'],
      position: { x: Number(pos['@_X'] ?? 0), y: Number(pos['@_Y'] ?? 0), z: Number(pos['@_Z'] ?? 0) },
      pins,
    }
  })

  const drivers = (root.Drivers ?? {}) as Record<string, unknown>
  const modbusClient = (drivers.ModbusTCPClient ?? {}) as Record<string, unknown>
  const modbusBindings: Array<{ slot: string; key: string; resolvedPin?: { prefab: string; tag: string; name: string } }> = []
  for (const [k, v] of Object.entries(modbusClient)) {
    if (/^(BitInput|BitOutput|NumericInput|NumericOutput|IntInput|IntOutput|FloatInput|FloatOutput)\d+$/.test(k)) {
      const key = String((v as Record<string, unknown>)['@_PointIOKey'] ?? '')
      modbusBindings.push({ slot: k, key, resolvedPin: keyToPin.get(key) })
    }
  }

  return {
    scenePath,
    description: (root.Description as Record<string, unknown> | undefined)?.['@_Data'] ?? '',
    objectCount: summaryObjects.length,
    objects: summaryObjects,
    modbusClientCount: modbusClient.PointIOCount ?? null,
    modbusBindings,
  }
}
