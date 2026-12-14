/**
 * Extracts a structured prefab catalog from Factory I/O built-in `.factoryio` XML scenes.
 * Run: `npm run extract:prefabs`
 */

import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { XMLParser } from 'fast-xml-parser'

export interface PrefabIoPin {
  tag: string
  defaultName: string
  address: string
}

export interface PrefabOperatingMode {
  description: string
  pins: PrefabIoPin[]
}

export interface PrefabEntry {
  prefabName: string
  sampleCount: number
  sampleScene: string
  defaultPositionY: number
  defaultRotation: { X: string; Y: string; Z: string; W: string }
  defaultForward: { X: string; Y: string; Z: string }
  defaultUp: { X: string; Y: string; Z: string }
  defaultRight: { X: string; Y: string; Z: string }
  modes: PrefabOperatingMode[]
  rawSampleXml: string
}

const parser = new XMLParser({
  ignoreAttributes: false,
  attributeNamePrefix: '@_',
  preserveOrder: false,
  isArray: (name) => ['Object', 'GroupIO', 'BinaryInput', 'BinaryOutput', 'AnalogueInput', 'AnalogueOutput', 'IntInput', 'IntOutput', 'FloatInput', 'FloatOutput'].includes(name),
})

function extractIoPins(om: Record<string, unknown>): PrefabIoPin[] {
  const pins: PrefabIoPin[] = []
  const groups = (om.GroupIO as Record<string, unknown>[] | undefined) ?? []
  const ioTags = [
    'BinaryInput',
    'BinaryOutput',
    'AnalogueInput',
    'AnalogueOutput',
    'IntInput',
    'IntOutput',
    'FloatInput',
    'FloatOutput',
  ]
  for (const group of groups) {
    for (const tag of ioTags) {
      const items = (group[tag] as Record<string, unknown>[] | undefined) ?? []
      for (const item of items) {
        pins.push({
          tag,
          defaultName: String(item['@_Name'] ?? tag),
          address: String(item['@_Address'] ?? '0'),
        })
      }
    }
  }
  return pins
}

function main(): void {
  const scenesDir = process.env.FACTORYIO_SCENES_DIR || '/home/setyanoegraha/Applications/Factory IO/Scenes'
  const outPath = resolve('src/factoryio/prefab-catalog.json')
  mkdirSync(resolve('src/factoryio'), { recursive: true })

  const files = readdirSync(scenesDir).filter((f) => f.endsWith('.factoryio')).sort()
  const catalog = new Map<string, PrefabEntry>()
  const modeSeen = new Map<string, Set<string>>()

  for (const file of files) {
    const raw = readFileSync(join(scenesDir, file), 'utf-8').replace(/^\uFEFF/, '')
    const doc = parser.parse(raw) as { FactoryIO?: { Object?: Record<string, unknown>[] } }
    const objects = doc.FactoryIO?.Object ?? []

    // Also keep raw <Object> snippets via regex for faithful default cloning.
    const rawObjects = raw.match(/<Object\b[\s\S]*?<\/Object>/g) ?? []

    objects.forEach((obj, idx) => {
      const proxy = obj.Proxy as Record<string, unknown> | undefined
      if (!proxy) return
      const prefabName = String(proxy['@_PrefabName'] ?? '')
      if (!prefabName) return

      const pos = (proxy.Position ?? {}) as Record<string, unknown>
      const rot = (proxy.Rotation ?? {}) as Record<string, unknown>
      const fwd = (proxy.Forward ?? {}) as Record<string, unknown>
      const up = (proxy.Up ?? {}) as Record<string, unknown>
      const right = (proxy.Right ?? {}) as Record<string, unknown>

      const omList = Array.isArray(obj.OperatingMode)
        ? (obj.OperatingMode as Record<string, unknown>[])
        : obj.OperatingMode
          ? [obj.OperatingMode as Record<string, unknown>]
          : []

      let entry = catalog.get(prefabName)
      if (!entry) {
        entry = {
          prefabName,
          sampleCount: 0,
          sampleScene: file,
          defaultPositionY: Number(pos['@_Y'] ?? 0),
          defaultRotation: {
            X: String(rot['@_X'] ?? '0'),
            Y: String(rot['@_Y'] ?? '0'),
            Z: String(rot['@_Z'] ?? '0'),
            W: String(rot['@_W'] ?? '1'),
          },
          defaultForward: {
            X: String(fwd['@_X'] ?? '0'),
            Y: String(fwd['@_Y'] ?? '0'),
            Z: String(fwd['@_Z'] ?? '1'),
          },
          defaultUp: {
            X: String(up['@_X'] ?? '0'),
            Y: String(up['@_Y'] ?? '1'),
            Z: String(up['@_Z'] ?? '0'),
          },
          defaultRight: {
            X: String(right['@_X'] ?? '1'),
            Y: String(right['@_Y'] ?? '0'),
            Z: String(right['@_Z'] ?? '0'),
          },
          modes: [],
          rawSampleXml: rawObjects[idx] ?? '',
        }
        catalog.set(prefabName, entry)
        modeSeen.set(prefabName, new Set())
      }
      entry.sampleCount += 1

      const seen = modeSeen.get(prefabName)!
      for (const om of omList) {
        const desc = String(om['@_Description'] ?? 'default')
        const pins = extractIoPins(om)
        const sig = `${desc}:${pins.map((p) => p.tag).join(',')}`
        if (!seen.has(sig)) {
          seen.add(sig)
          entry.modes.push({ description: desc, pins })
        }
      }
    })
  }

  const sorted = [...catalog.values()].sort((a, b) => a.prefabName.localeCompare(b.prefabName))
  writeFileSync(outPath, JSON.stringify({ generatedAt: new Date().toISOString(), count: sorted.length, prefabs: sorted }, null, 2))
  console.log(`Extracted ${sorted.length} prefabs from ${files.length} scenes -> ${outPath}`)
}

main()
