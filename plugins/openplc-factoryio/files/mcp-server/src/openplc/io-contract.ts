import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

export type IoDirection = 'IX' | 'QX' | 'IW' | 'QW'

export interface IoMappingEntry {
  name: string
  type: 'BOOL' | 'INT' | 'UINT' | 'WORD' | 'DINT' | 'REAL'
  location: string
  initialValue?: string
  documentation?: string
}

export interface ParsedLocation {
  prefix: IoDirection
  byteOrWord: number
  bit?: number
}

const VALID_LOCATION_RE = /^%(IX|QX|IW|QW)(\d+)(?:\.(\d+))?$/i
const FORBIDDEN_MEMORY_RE = /^%M[XBWDL]?\d+/i

/**
 * Parse and validate an IEC address for OpenPLC Runtime v4 + Factory I/O Modbus TCP Server mode.
 * Note: In Runtime v4.4.0, a Modbus TCP Server exposes Coils (%QX) and Holding Registers (%QW) as
 * master-writable slots; %IX/%IW are read-only and unbacked unless a hardware/master producer exists.
 */
export function parseAndValidateLocation(location: string, allowUnbackedInputs = false): ParsedLocation {
  const trimmed = location.trim().toUpperCase()
  if (FORBIDDEN_MEMORY_RE.test(trimmed)) {
    throw new Error(
      `Address "${location}" uses %M memory. Use %QX (e.g. %QX0.0-%QX3.7 outputs, %QX4.0-%QX7.7 Factory I/O inputs) or %QW (%QW0-%QW15 outputs, %QW16-%QW31 inputs).`,
    )
  }
  const m = VALID_LOCATION_RE.exec(trimmed)
  if (!m) {
    throw new Error(
      `Invalid address "${location}". Expected %QX<byte>.<bit> or %QW<index> (or %IX/%IW when hardware producer exists).`,
    )
  }
  const prefix = m[1] as IoDirection
  const byteOrWord = Number(m[2])
  const bit = m[3] !== undefined ? Number(m[3]) : undefined

  if (!allowUnbackedInputs && (prefix === 'IX' || prefix === 'IW')) {
    throw new Error(
      `Address "${location}" (${prefix}) is read-only to a Modbus TCP Client and has no producer on standalone Runtime v4. Map Factory I/O sensors to %QX4.0..%QX7.7 (Coil offset 32+) or %QW16..%QW31 (Holding Reg 16+), or pass allowUnbackedInputs=true if backed by hardware/EtherCAT.`,
    )
  }

  if (prefix === 'IX' || prefix === 'QX') {
    if (bit === undefined || bit < 0 || bit > 7) {
      throw new Error(`Bit address "${location}" must specify .0 through .7 (e.g. %${prefix}0.0).`)
    }
    const linearBitIndex = byteOrWord * 8 + bit
    if (linearBitIndex >= 64) {
      throw new Error(
        `Bit address "${location}" (index ${linearBitIndex}) exceeds default 64-bit buffer (%${prefix}0.0-%${prefix}7.7).`,
      )
    }
  } else {
    if (bit !== undefined) {
      throw new Error(`Word address "${location}" must not include a bit suffix.`)
    }
    if (byteOrWord >= 32) {
      throw new Error(`Word address "${location}" exceeds default 32-register buffer (0..31).`)
    }
  }

  return { prefix, byteOrWord, bit }
}

/** Validate a full I/O contract table (names, types, locations, duplicates). */
export function validateIoContract(
  entries: IoMappingEntry[],
  options: { allowUnbackedInputs?: boolean } = {},
): { modbusMapping: Array<IoMappingEntry & { modbusKind: string; modbusOffset: number }> } {
  const seenNames = new Set<string>()
  const seenLocations = new Set<string>()
  const modbusMapping: Array<IoMappingEntry & { modbusKind: string; modbusOffset: number }> = []

  for (const entry of entries) {
    const keyName = entry.name.trim().toLowerCase()
    if (!/^[A-Za-z_]\w*$/.test(entry.name)) {
      throw new Error(`Invalid IEC variable name "${entry.name}".`)
    }
    if (seenNames.has(keyName)) {
      throw new Error(`Duplicate I/O variable name "${entry.name}".`)
    }
    seenNames.add(keyName)

    const parsed = parseAndValidateLocation(entry.location, Boolean(options.allowUnbackedInputs))
    const normLoc = entry.location.trim().toUpperCase()
    if (seenLocations.has(normLoc)) {
      throw new Error(`Duplicate IEC location "${normLoc}".`)
    }
    seenLocations.add(normLoc)

    if ((parsed.prefix === 'IX' || parsed.prefix === 'QX') && entry.type !== 'BOOL') {
      throw new Error(`Location "${normLoc}" requires type BOOL (got ${entry.type}).`)
    }
    if ((parsed.prefix === 'IW' || parsed.prefix === 'QW') && entry.type === 'BOOL') {
      throw new Error(`Word location "${normLoc}" cannot use type BOOL (use INT/UINT/WORD).`)
    }

    const modbusOffset =
      parsed.prefix === 'IX' || parsed.prefix === 'QX'
        ? parsed.byteOrWord * 8 + (parsed.bit ?? 0)
        : parsed.byteOrWord
    const modbusKind =
      parsed.prefix === 'QX'
        ? 'Coil'
        : parsed.prefix === 'QW'
          ? 'HoldingRegister'
          : parsed.prefix === 'IX'
            ? 'DiscreteInput'
            : 'InputRegister'

    modbusMapping.push({ ...entry, location: normLoc, modbusKind, modbusOffset })
  }

  return { modbusMapping }
}

export interface SyncIoOptions {
  projectPath: string
  entries: IoMappingEntry[]
  runtimeHost?: string
  modbusPort?: number
  slaveId?: number
  board?: string
  allowUnbackedInputs?: boolean
}

/**
 * Write Global Variables (`project.json`), `OpenPLC Runtime v4` board config (`devices/configuration.json`),
 * and Modbus/TCP Server (`devices/servers/modbus_tcp.json`) with explicit bufferMapping.
 */
export function syncOpenPlcIoContract(opts: SyncIoOptions): {
  globalVariablesCount: number
  modbusServerPath: string
  modbusMapping: Array<IoMappingEntry & { modbusKind: string; modbusOffset: number }>
} {
  const { modbusMapping } = validateIoContract(opts.entries, { allowUnbackedInputs: opts.allowUnbackedInputs })
  const projectJsonPath = join(opts.projectPath, 'project.json')
  if (!existsSync(projectJsonPath)) {
    throw new Error(`project.json not found at ${projectJsonPath}`)
  }

  const project = JSON.parse(readFileSync(projectJsonPath, 'utf-8')) as {
    meta?: Record<string, unknown>
    data?: {
      configuration?: {
        resource?: {
          tasks?: unknown[]
          instances?: unknown[]
          globalVariables?: unknown[]
        }
      }
    }
  }

  project.data ??= {}
  project.data.configuration ??= {}
  project.data.configuration.resource ??= { tasks: [], instances: [], globalVariables: [] }
  project.data.configuration.resource.globalVariables = modbusMapping.map((entry) => ({
    name: entry.name,
    type: { definition: 'base-type', value: entry.type },
    location: entry.location,
    ...(entry.initialValue !== undefined ? { initialValue: entry.initialValue } : {}),
    documentation: entry.documentation ?? '',
    debug: false,
  }))
  writeFileSync(projectJsonPath, JSON.stringify(project, null, 2))

  const devicesDir = join(opts.projectPath, 'devices')
  mkdirSync(devicesDir, { recursive: true })
  const devCfgPath = join(devicesDir, 'configuration.json')
  const devCfg = existsSync(devCfgPath)
    ? (JSON.parse(readFileSync(devCfgPath, 'utf-8')) as Record<string, unknown>)
    : {}
  devCfg.deviceBoard = opts.board ?? 'OpenPLC Runtime v4'
  if (opts.runtimeHost) {
    devCfg.runtimeIpAddress = opts.runtimeHost
  }
  writeFileSync(devCfgPath, JSON.stringify(devCfg, null, 2))

  const serversDir = join(devicesDir, 'servers')
  mkdirSync(serversDir, { recursive: true })
  const modbusServerPath = join(serversDir, 'modbus_tcp.json')
  const serverDoc = {
    name: 'modbus_tcp',
    protocol: 'modbus-tcp',
    modbusSlaveConfig: {
      enabled: true,
      transports: ['tcp'],
      networkInterface: '0.0.0.0',
      port: opts.modbusPort ?? 502,
      slaveId: opts.slaveId ?? 1,
      bufferMapping: {
        coils: { qxBits: 64 },
        holdingRegisters: { qwCount: 32 },
      },
    },
  }
  writeFileSync(modbusServerPath, JSON.stringify(serverDoc, null, 2))

  return {
    globalVariablesCount: modbusMapping.length,
    modbusServerPath,
    modbusMapping,
  }
}
