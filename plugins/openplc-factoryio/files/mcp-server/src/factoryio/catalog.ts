import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import type { ServerConfig } from '../config.js'

export interface PrefabIoPin {
  tag: string
  defaultName: string
  address: string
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
  modes: Array<{ description: string; pins: PrefabIoPin[] }>
  rawSampleXml: string
}

interface CatalogFile {
  generatedAt: string
  count: number
  prefabs: PrefabEntry[]
}

let cachedCatalog: CatalogFile | null = null

export function loadPrefabCatalog(): CatalogFile {
  if (cachedCatalog) return cachedCatalog
  const here = dirname(fileURLToPath(import.meta.url))
  const candidates = [
    join(here, 'prefab-catalog.json'),
    join(here, '..', '..', 'src', 'factoryio', 'prefab-catalog.json'),
  ]
  const found = candidates.find((p) => existsSync(p))
  if (!found) {
    throw new Error(`prefab-catalog.json not found. Run npm run extract:prefabs first.`)
  }
  cachedCatalog = JSON.parse(readFileSync(found, 'utf-8')) as CatalogFile
  return cachedCatalog
}

export function listPrefabsSummary(filter?: string): Array<{ prefabName: string; defaultPositionY: number; modes: Array<{ description: string; pins: PrefabIoPin[] }> }> {
  const cat = loadPrefabCatalog()
  const q = filter?.trim().toLowerCase()
  return cat.prefabs
    .filter((p) => !q || p.prefabName.toLowerCase().includes(q))
    .map((p) => ({
      prefabName: p.prefabName,
      defaultPositionY: p.defaultPositionY,
      modes: p.modes,
    }))
}

export function getPrefabEntry(prefabName: string): PrefabEntry {
  const cat = loadPrefabCatalog()
  const found = cat.prefabs.find((p) => p.prefabName.toLowerCase() === prefabName.toLowerCase())
  if (!found) {
    throw new Error(`Prefab "${prefabName}" not found in catalog. Use factoryio_catalog list_prefabs to inspect available names.`)
  }
  return found
}

export function listAvailableScenes(config: ServerConfig): {
  builtIn: Array<{ name: string; path: string }>
  myScenes: Array<{ name: string; path: string }>
} {
  const scan = (dir: string) =>
    existsSync(dir)
      ? readdirSync(dir)
          .filter((f) => f.endsWith('.factoryio'))
          .sort()
          .map((f) => ({ name: f.replace(/\.factoryio$/, ''), path: join(dir, f) }))
      : []

  return {
    builtIn: scan(config.factoryioScenesDir),
    myScenes: scan(config.factoryioMyScenesDir),
  }
}
