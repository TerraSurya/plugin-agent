import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

export type PouKind = 'program' | 'function' | 'function-block'

const KIND_TO_DIR: Record<PouKind, string> = {
  program: 'pous/programs',
  function: 'pous/functions',
  'function-block': 'pous/function-blocks',
}

export function resolvePouPath(projectPath: string, kind: PouKind, name: string, ext: string): string {
  if (!/^[A-Za-z_]\w*$/.test(name)) {
    throw new Error(`Invalid POU name "${name}". Must be a valid IEC identifier.`)
  }
  const dir = join(projectPath, KIND_TO_DIR[kind])
  mkdirSync(dir, { recursive: true })
  return join(dir, `${name}.${ext}`)
}

export function listProjectPous(projectPath: string): Array<{ kind: PouKind; name: string; language: string; path: string }> {
  const results: Array<{ kind: PouKind; name: string; language: string; path: string }> = []
  for (const [kind, relDir] of Object.entries(KIND_TO_DIR) as Array<[PouKind, string]>) {
    const dir = join(projectPath, relDir)
    if (!existsSync(dir)) continue
    for (const file of readdirSync(dir).sort()) {
      const m = /^(.+)\.(\w+)$/.exec(file)
      if (!m) continue
      results.push({
        kind,
        name: m[1],
        language: m[2],
        path: join(dir, file),
      })
    }
  }
  return results
}

export function readProjectSummary(projectPath: string): Record<string, unknown> {
  const projectJsonPath = join(projectPath, 'project.json')
  if (!existsSync(projectJsonPath)) {
    throw new Error(`No project.json found at ${projectPath}`)
  }
  const project = JSON.parse(readFileSync(projectJsonPath, 'utf-8')) as Record<string, unknown>
  const devCfgPath = join(projectPath, 'devices/configuration.json')
  const deviceConfig = existsSync(devCfgPath)
    ? (JSON.parse(readFileSync(devCfgPath, 'utf-8')) as Record<string, unknown>)
    : null
  const serversDir = join(projectPath, 'devices/servers')
  const servers = existsSync(serversDir)
    ? readdirSync(serversDir)
        .filter((f) => f.endsWith('.json'))
        .map((f) => JSON.parse(readFileSync(join(serversDir, f), 'utf-8')) as unknown)
    : []

  const resource = ((project.data as Record<string, unknown> | undefined)?.configuration as Record<string, unknown> | undefined)
    ?.resource as Record<string, unknown> | undefined

  return {
    meta: project.meta,
    board: deviceConfig?.deviceBoard ?? null,
    runtimeIpAddress: deviceConfig?.runtimeIpAddress ?? null,
    tasks: resource?.tasks ?? [],
    instances: resource?.instances ?? [],
    globalVariables: resource?.globalVariables ?? [],
    servers,
    pous: listProjectPous(projectPath),
  }
}

export function readTextPou(projectPath: string, kind: PouKind, name: string, ext = 'st'): string {
  const filePath = join(projectPath, KIND_TO_DIR[kind], `${name}.${ext}`)
  if (!existsSync(filePath)) {
    throw new Error(`POU file not found: ${filePath}`)
  }
  return readFileSync(filePath, 'utf-8')
}

export function writeTextPou(projectPath: string, kind: PouKind, name: string, content: string, ext = 'st'): string {
  const filePath = resolvePouPath(projectPath, kind, name, ext)
  writeFileSync(filePath, content, 'utf-8')
  return filePath
}
