import { readFileSync } from 'node:fs'
import { basename, dirname } from 'node:path'
import { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js'
import { StdioServerTransport } from '@modelcontextprotocol/sdk/server/stdio.js'
import { z } from 'zod'
import { assertContainedPath, loadConfig } from './config.js'
import { getPrefabEntry, listAvailableScenes, listPrefabsSummary } from './factoryio/catalog.js'
import { callFactoryIoWebApi, isFactoryIoRunning, startFactoryIo, stopFactoryIo } from './factoryio/runtime-controller.js'
import { buildAndWriteScene, inspectSceneFile } from './factoryio/scene-builder.js'
import { captureFactoryIoWindow } from './factoryio/screen-capture.js'
import { runBoundedSimulate, runOpenPlcCli } from './openplc/cli-runner.js'
import { resolveSessionSocket, sendDebugSocketRequest } from './openplc/debug-socket.js'
import { syncOpenPlcIoContract } from './openplc/io-contract.js'
import {
  buildLadderPouFile,
  type LadderStep,
  summarizeLadderPouFile,
} from './openplc/ladder-builder.js'
import { listProjectPous, readProjectSummary, readTextPou, resolvePouPath, writeTextPou } from './openplc/project-files.js'

const config = loadConfig()
const trackedDebugSessions = new Set<string>()

function textResult(payload: unknown, isError = false) {
  return {
    isError,
    content: [
      {
        type: 'text' as const,
        text: typeof payload === 'string' ? payload : JSON.stringify(payload, null, 2),
      },
    ],
  }
}

function errorResult(err: unknown) {
  const message = err instanceof Error ? err.message : String(err)
  return textResult({ ok: false, error: message }, true)
}

function projectPathAllowed(candidate: string): string {
  return assertContainedPath(candidate, [config.workspaceRoot])
}

function scenePathForRead(candidate: string): string {
  return assertContainedPath(candidate, [config.factoryioMyScenesDir, config.factoryioScenesDir, config.workspaceRoot])
}

function scenePathForWrite(candidate: string): string {
  // Never overwrite Factory I/O built-in scenes; allow My Scenes or workspaceRoot.
  return assertContainedPath(candidate, [config.factoryioMyScenesDir, config.workspaceRoot])
}

const server = new McpServer({
  name: 'openplc-factoryio-mcp',
  version: '1.0.0',
})

// 1. openplc_project
server.registerTool(
  'openplc_project',
  {
    description: 'Create, inspect I/O image, summarize, or list POUs of an OpenPLC Editor v4 project.',
    inputSchema: {
      action: z.enum(['create', 'inspect_image', 'summary', 'list_pous']),
      projectPath: z.string().describe('Project directory inside OPENPLC_WORKSPACE_ROOT'),
      name: z.string().optional().describe('Project name (required for create)'),
      language: z.enum(['ld', 'st', 'fbd', 'sfc', 'il']).optional().default('ld'),
      type: z.enum(['plc-project', 'plc-library']).optional().default('plc-project'),
      interval: z.string().optional().default('T#20ms'),
      force: z.boolean().optional().default(false),
      target: z.string().optional().default('OpenPLC Runtime v4'),
      verbose: z.boolean().optional().default(false),
    },
  },
  async (args) => {
    try {
      const safePath = projectPathAllowed(args.projectPath)
      if (args.action === 'create') {
        if (!args.name) return errorResult('name is required for action="create"')
        // openplc-cli create <name> --path <parentDir> creates <parentDir>/<name>.
        const parentDir = basename(safePath) === args.name ? dirname(safePath) : safePath
        const cliArgs = ['create', args.name, '--path', parentDir, '--language', args.language, '--type', args.type, '--time', args.interval]
        if (args.force) cliArgs.push('--force')
        const res = await runOpenPlcCli(config, cliArgs)
        return textResult(res, !res.ok)
      }
      if (args.action === 'inspect_image') {
        const cliArgs = ['inspect', 'image', safePath, '--target', args.target]
        if (args.verbose) cliArgs.push('--verbose')
        const res = await runOpenPlcCli(config, cliArgs)
        return textResult(res, !res.ok)
      }
      if (args.action === 'summary') {
        return textResult(readProjectSummary(safePath))
      }
      return textResult({ pous: listProjectPous(safePath) })
    } catch (err) {
      return errorResult(err)
    }
  },
)

const ladderStepSchema: z.ZodType<LadderStep> = z.lazy(() =>
  z.discriminatedUnion('kind', [
    z.object({
      kind: z.literal('contact'),
      var: z.string(),
      variant: z.enum(['default', 'negated', 'risingEdge', 'fallingEdge']).optional(),
    }),
    z.object({
      kind: z.literal('coil'),
      var: z.string(),
      variant: z.enum(['default', 'negated', 'risingEdge', 'fallingEdge', 'set', 'reset']).optional(),
    }),
    z.object({
      kind: z.literal('parallel'),
      branches: z.array(z.array(ladderStepSchema)).min(2),
    }),
    z.object({
      kind: z.literal('block'),
      type: z.string().describe('IEC block type e.g. TON, TOF, CTU, CTD, R_TRIG, ADD, GT, MOVE'),
      instance: z.string().optional().describe('Instance variable name for function-blocks e.g. Timer0'),
      executionControl: z.boolean().optional(),
      wireInPin: z.string().optional(),
      wireOutPin: z.string().optional(),
      inputs: z.record(z.string(), z.string()).optional(),
      outputs: z.record(z.string(), z.string()).optional(),
    }),
  ]),
)

// 2. openplc_ladder
server.registerTool(
  'openplc_ladder',
  {
    description: 'Read a compact Ladder summary or write a Ladder (.ld) POU from declarative rung DSL and optionally compile-validate it.',
    inputSchema: {
      action: z.enum(['read_dsl', 'write_dsl']),
      projectPath: z.string(),
      pouKind: z.enum(['program', 'function-block']).optional().default('program'),
      pouName: z.string().default('main'),
      documentation: z.string().optional(),
      variables: z
        .array(
          z.object({
            name: z.string(),
            type: z.string(),
            class: z.enum(['local', 'input', 'output', 'inOut', 'external']).optional(),
            initialValue: z.string().optional(),
          }),
        )
        .optional()
        .default([]),
      rungs: z
        .array(
          z.object({
            comment: z.string().optional(),
            flow: z.array(ladderStepSchema).min(1),
          }),
        )
        .optional()
        .default([]),
      validateCompile: z.boolean().optional().default(true),
      target: z.string().optional().default('OpenPLC Runtime v4'),
    },
  },
  async (args) => {
    try {
      const safePath = projectPathAllowed(args.projectPath)
      if (args.action === 'read_dsl') {
        const filePath = resolvePouPath(safePath, args.pouKind, args.pouName, 'ld')
        const raw = readFileSync(filePath, 'utf-8')
        return textResult(summarizeLadderPouFile(raw))
      }

      if (args.rungs.length === 0) {
        return errorResult('rungs must contain at least 1 rung for write_dsl')
      }
      const { content, rungCount } = buildLadderPouFile({
        name: args.pouName,
        kind: args.pouKind,
        documentation: args.documentation,
        variables: args.variables,
        rungs: args.rungs,
      })
      const writtenPath = writeTextPou(safePath, args.pouKind, args.pouName, content, 'ld')

      let compileResult: unknown = undefined
      if (args.validateCompile) {
        compileResult = await runOpenPlcCli(config, ['compile', safePath, '--target', args.target])
        const ok = (compileResult as { ok?: boolean }).ok ?? false
        return textResult({ writtenPath, rungCount, compileResult }, !ok)
      }
      return textResult({ writtenPath, rungCount })
    } catch (err) {
      return errorResult(err)
    }
  },
)

// 3. openplc_st
server.registerTool(
  'openplc_st',
  {
    description: 'Read or write a textual POU (.st / .il / .py / .cpp) inside an OpenPLC project.',
    inputSchema: {
      action: z.enum(['read', 'write']),
      projectPath: z.string(),
      pouKind: z.enum(['program', 'function', 'function-block']).optional().default('program'),
      pouName: z.string(),
      ext: z.enum(['st', 'il', 'py', 'cpp']).optional().default('st'),
      content: z.string().optional(),
    },
  },
  async (args) => {
    try {
      const safePath = projectPathAllowed(args.projectPath)
      if (args.action === 'read') {
        return textResult({ content: readTextPou(safePath, args.pouKind, args.pouName, args.ext) })
      }
      if (!args.content) return errorResult('content is required for action="write"')
      const writtenPath = writeTextPou(safePath, args.pouKind, args.pouName, args.content, args.ext)
      return textResult({ ok: true, writtenPath })
    } catch (err) {
      return errorResult(err)
    }
  },
)

// 4. openplc_io_contract
server.registerTool(
  'openplc_io_contract',
  {
    description:
      'Validate and synchronize Global Variables (%QX0.0-%QX3.7 outputs, %QX4.0-%QX7.7 Factory I/O inputs, %QW0-%QW31 analog) and Modbus/TCP Server (0.0.0.0:502) for OpenPLC Runtime v4.',
    inputSchema: {
      action: z.enum(['validate', 'sync']),
      projectPath: z.string().optional(),
      entries: z.array(
        z.object({
          name: z.string(),
          type: z.enum(['BOOL', 'INT', 'UINT', 'WORD', 'DINT', 'REAL']),
          location: z.string(),
          initialValue: z.string().optional(),
          documentation: z.string().optional(),
        }),
      ),
      runtimeHost: z.string().optional().default(config.openplcRuntimeHost),
      modbusPort: z.number().int().min(1).max(65535).optional().default(502),
      slaveId: z.number().int().min(1).max(247).optional().default(1),
      board: z.string().optional().default('OpenPLC Runtime v4'),
      allowUnbackedInputs: z.boolean().optional().default(false),
    },
  },
  async (args) => {
    try {
      if (args.action === 'validate') {
        const { validateIoContract } = await import('./openplc/io-contract.js')
        return textResult(validateIoContract(args.entries, { allowUnbackedInputs: args.allowUnbackedInputs }))
      }
      if (!args.projectPath) return errorResult('projectPath is required for action="sync"')
      const safePath = projectPathAllowed(args.projectPath)
      const res = syncOpenPlcIoContract({
        projectPath: safePath,
        entries: args.entries,
        runtimeHost: args.runtimeHost,
        modbusPort: args.modbusPort,
        slaveId: args.slaveId,
        board: args.board,
        allowUnbackedInputs: args.allowUnbackedInputs,
      })
      return textResult({ ok: true, ...res })
    } catch (err) {
      return errorResult(err)
    }
  },
)

// 5. openplc_build_upload
server.registerTool(
  'openplc_build_upload',
  {
    description: 'Compile, upload to OpenPLC Runtime v4 (using env credentials), discover devices, or run bounded headless simulation.',
    inputSchema: {
      action: z.enum(['compile', 'upload', 'devices', 'simulate']),
      projectPath: z.string().optional(),
      target: z.string().optional().default('OpenPLC Runtime v4'),
      host: z.string().optional().default(config.openplcRuntimeHost),
      port: z.string().optional().describe('Serial port if flashing microcontroller'),
      clean: z.boolean().optional().default(false),
      stopRunning: z.boolean().optional().default(true).describe('Pass --yes to stop RUNNING PLC before upload'),
      createUserFirst: z.boolean().optional().default(false).describe('Pass --create-user for first-time Runtime v4 setup'),
      durationMs: z.number().int().min(500).max(30000).optional().default(5000).describe('Simulate run cap in ms'),
    },
  },
  async (args) => {
    try {
      if (args.action === 'devices') {
        const res = await runOpenPlcCli(config, ['devices'])
        return textResult(res, !res.ok)
      }
      if (!args.projectPath) return errorResult('projectPath is required')
      const safePath = projectPathAllowed(args.projectPath)

      if (args.action === 'compile') {
        const cliArgs = ['compile', safePath, '--target', args.target]
        if (args.clean) cliArgs.push('--clean')
        if (args.port) cliArgs.push('--port', args.port)
        const res = await runOpenPlcCli(config, cliArgs)
        return textResult(res, !res.ok)
      }

      if (args.action === 'simulate') {
        const sim = await runBoundedSimulate(config, safePath, args.durationMs, args.clean)
        return textResult(sim, (sim.exitCode ?? 0) !== 0 && !sim.timedOut)
      }

      // upload
      const cliArgs = ['upload', safePath, '--target', args.target, '--host', args.host]
      if (args.clean) cliArgs.push('--clean')
      if (args.port) cliArgs.push('--port', args.port)
      if (args.stopRunning) cliArgs.push('--yes')
      if (args.createUserFirst) cliArgs.push('--create-user')
      const res = await runOpenPlcCli(config, cliArgs, { includeCredentials: true })
      return textResult(res, !res.ok)
    } catch (err) {
      return errorResult(err)
    }
  },
)

// 6. openplc_debug
server.registerTool(
  'openplc_debug',
  {
    description:
      'Manage live OpenPLC debug sessions via CLI & persistent NDJSON Unix socket (read, force, unforce, watch, poll, start, stop). Global variables use "Config0:<Name>"; local POU variables use "<pouName>:<Name>".',
    inputSchema: {
      action: z.enum(['open', 'list', 'list_vars', 'read', 'force', 'unforce', 'watch', 'poll', 'start', 'stop', 'close']),
      projectPath: z.string().optional(),
      target: z.string().optional().default('OpenPLC Runtime v4'),
      host: z.string().optional().default(config.openplcRuntimeHost),
      uploadIfNeeded: z.boolean().optional().default(false),
      createUserFirst: z.boolean().optional().default(false),
      idleTimeoutMs: z.number().int().min(0).optional(),
      sessionId: z.string().optional(),
      filter: z.string().optional(),
      names: z.array(z.string()).optional(),
      name: z.string().optional(),
      value: z.string().optional(),
      intervalMs: z.number().int().min(20).optional().default(100),
      since: z.number().int().min(0).optional(),
      releaseForces: z.boolean().optional().default(true),
    },
  },
  async (args) => {
    try {
      if (args.action === 'list') {
        const res = await runOpenPlcCli(config, ['debug', 'list'])
        return textResult(res, !res.ok)
      }
      if (args.action === 'open') {
        if (!args.projectPath) return errorResult('projectPath is required for debug open')
        const safePath = projectPathAllowed(args.projectPath)
        const cliArgs = ['debug', 'open', safePath, '--target', args.target, '--host', args.host]
        if (args.uploadIfNeeded) cliArgs.push('--upload-if-needed')
        if (args.createUserFirst) cliArgs.push('--create-user')
        if (args.idleTimeoutMs !== undefined) cliArgs.push('--idle-timeout', String(args.idleTimeoutMs))
        const res = await runOpenPlcCli<{ sessionId?: string }>(config, cliArgs, { includeCredentials: true })
        if (res.ok && res.data?.sessionId) {
          trackedDebugSessions.add(res.data.sessionId)
        }
        return textResult(res, !res.ok)
      }

      const meta = resolveSessionSocket(config.openplcUserData, args.sessionId)
      const sock = meta.socketPath

      if (args.action === 'list_vars') {
        const r = await sendDebugSocketRequest(sock, { kind: 'list-vars', ...(args.filter ? { filter: args.filter } : {}) })
        return textResult(r, !r.ok)
      }
      if (args.action === 'read') {
        if (!args.names?.length) return errorResult('names[] is required for read')
        const r = await sendDebugSocketRequest(sock, { kind: 'read', names: args.names })
        return textResult(r, !r.ok)
      }
      if (args.action === 'force') {
        if (!args.name || args.value === undefined) return errorResult('name and value are required for force')
        const r = await sendDebugSocketRequest(sock, { kind: 'force', name: args.name, value: args.value })
        return textResult(r, !r.ok)
      }
      if (args.action === 'unforce') {
        if (!args.name) return errorResult('name is required for unforce')
        const r = await sendDebugSocketRequest(sock, { kind: 'unforce', name: args.name })
        return textResult(r, !r.ok)
      }
      if (args.action === 'watch') {
        if (!args.names?.length) return errorResult('names[] is required for watch')
        const r = await sendDebugSocketRequest(sock, { kind: 'watch', names: args.names, intervalMs: args.intervalMs })
        return textResult(r, !r.ok)
      }
      if (args.action === 'poll') {
        const r = await sendDebugSocketRequest(sock, { kind: 'poll', ...(args.since !== undefined ? { since: args.since } : {}) })
        return textResult(r, !r.ok)
      }
      if (args.action === 'start' || args.action === 'stop') {
        const r = await sendDebugSocketRequest(sock, { kind: args.action })
        return textResult(r, !r.ok)
      }
      // close
      const closed = await sendDebugSocketRequest(sock, { kind: 'close', releaseForces: args.releaseForces })
      trackedDebugSessions.delete(meta.sessionId)
      return textResult(closed, !closed.ok)
    } catch (err) {
      return errorResult(err)
    }
  },
)

// 7. factoryio_catalog
server.registerTool(
  'factoryio_catalog',
  {
    description: 'List built-in/user Factory I/O scenes or search 3D prefabs and their I/O pins from the extracted catalog.',
    inputSchema: {
      action: z.enum(['list_scenes', 'list_prefabs', 'prefab_detail']),
      filter: z.string().optional(),
      prefabName: z.string().optional(),
    },
  },
  async (args) => {
    try {
      if (args.action === 'list_scenes') {
        return textResult(listAvailableScenes(config))
      }
      if (args.action === 'list_prefabs') {
        return textResult({ prefabs: listPrefabsSummary(args.filter) })
      }
      if (!args.prefabName) return errorResult('prefabName is required for prefab_detail')
      const entry = getPrefabEntry(args.prefabName)
      return textResult({
        prefabName: entry.prefabName,
        defaultPositionY: entry.defaultPositionY,
        sampleScene: entry.sampleScene,
        modes: entry.modes,
      })
    } catch (err) {
      return errorResult(err)
    }
  },
)

// 8. factoryio_scene
server.registerTool(
  'factoryio_scene',
  {
    description: 'Inspect a .factoryio scene concisely, or build/write a 3D Factory I/O XML scene with objects and ModbusTCPClient I/O bindings.',
    inputSchema: {
      action: z.enum(['inspect', 'create_or_update']),
      scenePath: z.string().describe('Path to .factoryio file (writes restricted to My Scenes or OPENPLC_WORKSPACE_ROOT)'),
      baseScenePath: z.string().optional().describe('Optional existing .factoryio scene to clone and extend'),
      emitterParts: z.record(z.string(), z.boolean()).optional().describe('Optional Emitter Parts flags to toggle'),
      clearForcedValues: z.boolean().optional().describe('Reset UseForcedValue/ForcedValue to False on cloned scene pins'),
      description: z.string().optional(),
      objects: z
        .array(
          z.object({
            prefabName: z.string(),
            position: z.object({
              x: z.number(),
              y: z.number().optional(),
              z: z.number(),
            }),
            yaw: z.union([z.literal(0), z.literal(90), z.literal(180), z.literal(270)]).optional(),
            pinRenames: z.record(z.string(), z.string()).optional(),
            locked: z.boolean().optional(),
          }),
        )
        .optional()
        .default([]),
      modbusBindings: z
        .array(
          z.object({
            kind: z.enum(['BitInput', 'BitOutput', 'NumericInput', 'NumericOutput']),
            index: z.number().int().min(0),
            pinName: z.string(),
          }),
        )
        .optional()
        .default([]),
      pointIoOffset: z
        .object({
          bitInput: z.number().int().min(0).optional(),
          bitOutput: z.number().int().min(0).optional(),
          numericInput: z.number().int().min(0).optional(),
          numericOutput: z.number().int().min(0).optional(),
        })
        .optional(),
      readCoils: z.boolean().optional().default(true),
      readHoldingRegisters: z.boolean().optional().default(true),
      scaleFactor: z.number().int().min(1).optional().default(100),
      camera: z
        .object({
          position: z.object({ x: z.number(), y: z.number(), z: z.number() }),
          pivot: z.object({ x: z.number(), y: z.number(), z: z.number() }),
        })
        .optional()
        .describe('Optional OrbitCamera position and pivot in meters'),
    },
  },
  async (args) => {
    try {
      if (args.action === 'inspect') {
        return textResult(inspectSceneFile(scenePathForRead(args.scenePath)))
      }
      if (!args.baseScenePath && args.objects.length === 0) {
        return errorResult('objects[] or baseScenePath is required for create_or_update')
      }
      const safeBase = args.baseScenePath ? scenePathForRead(args.baseScenePath) : undefined
      const safeOut = scenePathForWrite(args.scenePath)
      const res = buildAndWriteScene(safeOut, {
        description: args.description,
        baseScenePath: safeBase,
        emitterParts: args.emitterParts,
        clearForcedValues: args.clearForcedValues,
        objects: args.objects,
        modbusBindings: args.modbusBindings,
        pointIoOffset: args.pointIoOffset,
        readCoils: args.readCoils,
        readHoldingRegisters: args.readHoldingRegisters,
        scaleFactor: args.scaleFactor,
        camera: args.camera,
      })
      return textResult({ ok: true, ...res })
    } catch (err) {
      return errorResult(err)
    }
  },
)

// 9. factoryio_control
server.registerTool(
  'factoryio_control',
  {
    description: 'Start, restart with a specific scene via auto.cfg + ModbusTCP Client auto-connect, stop, or check Factory I/O process status.',
    inputSchema: {
      action: z.enum(['status', 'start', 'restart_scene', 'stop']),
      scenePath: z.string().optional(),
      startInRunMode: z.boolean().optional().default(true),
      enableWebServer: z.boolean().optional().default(true),
      modbusHost: z.string().optional().default('127.0.0.1'),
      modbusPort: z.number().int().min(1).max(65535).optional().default(502),
    },
  },
  async (args) => {
    try {
      if (args.action === 'status') {
        const proc = await isFactoryIoRunning()
        const webApi = await callFactoryIoWebApi(config.factoryioWebApiUrl, 'GET', '/api/tags')
        return textResult({ ...proc, webApiReachable: webApi.ok, webApiNote: webApi.ok ? 'ok' : webApi.error })
      }
      if (args.action === 'stop') {
        return textResult(await stopFactoryIo())
      }
      const safeScene = args.scenePath ? scenePathForRead(args.scenePath) : undefined
      const res = await startFactoryIo(config, {
        scenePath: safeScene,
        startInRunMode: args.startInRunMode,
        enableWebServer: args.enableWebServer,
        modbusHost: args.modbusHost,
        modbusPort: args.modbusPort,
        restartIfRunning: args.action === 'restart_scene',
      })
      return textResult({ ok: true, ...res })
    } catch (err) {
      return errorResult(err)
    }
  },
)

// 10. factoryio_tags
server.registerTool(
  'factoryio_tags',
  {
    description: 'Read, write, force, release, or inject faults on Factory I/O simulation tags via HTTP Web API (port 7410).',
    inputSchema: {
      action: z.enum(['list', 'read', 'write', 'force', 'release', 'fault_off', 'fault_on']),
      nameFilter: z.string().optional(),
      items: z
        .array(
          z.object({
            name: z.string(),
            value: z.union([z.boolean(), z.number()]).optional(),
          }),
        )
        .optional()
        .default([]),
    },
  },
  async (args) => {
    try {
      if (args.action === 'list') {
        const q = args.nameFilter ? `?name=${encodeURIComponent(args.nameFilter)}` : ''
        const res = await callFactoryIoWebApi(config.factoryioWebApiUrl, 'GET', `/api/tags${q}`)
        return textResult(res, !res.ok)
      }
      const names = args.items.map((i) => i.name)
      if (names.length === 0) return errorResult('items[] is required')

      if (args.action === 'read') {
        const res = await callFactoryIoWebApi(config.factoryioWebApiUrl, 'GET', '/api/tag/values/by-name', names)
        return textResult(res, !res.ok)
      }
      if (args.action === 'release') {
        const res = await callFactoryIoWebApi(config.factoryioWebApiUrl, 'PUT', '/api/tag/values-release/by-name', names)
        return textResult(res, !res.ok)
      }

      const endpointMap: Record<string, string> = {
        write: '/api/tag/values/by-name',
        force: '/api/tag/values-force/by-name',
        fault_off: '/api/tag/values-alwaysoff/by-name',
        fault_on: '/api/tag/values-alwayson/by-name',
      }
      const payload = args.items.map((i) => ({ name: i.name, value: i.value ?? false }))
      const res = await callFactoryIoWebApi(config.factoryioWebApiUrl, 'PUT', endpointMap[args.action], payload)
      return textResult(res, !res.ok)
    } catch (err) {
      return errorResult(err)
    }
  },
)

// 11. factoryio_screenshot
server.registerTool(
  'factoryio_screenshot',
  {
    description: 'On-demand X11 screenshot of the running Factory I/O window for visual 3D verification.',
    inputSchema: {},
  },
  async () => {
    try {
      const shot = await captureFactoryIoWindow()
      return {
        content: [
          {
            type: 'image' as const,
            data: shot.base64Png,
            mimeType: 'image/png',
          },
        ],
      }
    } catch (err) {
      return errorResult(err)
    }
  },
)

// MCP Resources
server.registerResource(
  'openplc-exit-codes',
  'openplc://exit-codes',
  { description: 'Stable openplc-cli exit codes', mimeType: 'application/json' },
  async (uri) => ({
    contents: [
      {
        uri: uri.href,
        text: JSON.stringify(
          {
            0: 'ok',
            2: 'usage (unknown command, missing/malformed argument)',
            3: 'not found (project, file, or session)',
            4: 'compile failed',
            5: 'connection failed/lost',
            6: 'auth refused',
            7: 'target error',
            8: 'timeout',
            70: 'internal CLI error',
            130: 'interrupted',
          },
          null,
          2,
        ),
      },
    ],
  }),
)

server.registerResource(
  'openplc-addressing-rules',
  'openplc://addressing-rules',
  { description: 'OpenPLC Runtime v4 + Factory I/O Modbus TCP addressing rules', mimeType: 'application/json' },
  async (uri) => ({
    contents: [
      {
        uri: uri.href,
        text: JSON.stringify(
          {
            runtime: 'OpenPLC Runtime v4 (Modbus/TCP Server 0.0.0.0:502)',
            factoryio: 'Modbus TCP/IP Client -> 127.0.0.1:502 (ReadCoils=True, ReadHoldingRegisters=True)',
            coilMap: {
              actuators_BitOutput: '%QX0.0..%QX3.7 (Modbus Coils 0..31, BitOutputOffset=0)',
              sensors_BitInput: '%QX4.0..%QX7.7 (Modbus Coils 32..63, BitInputOffset=32)',
            },
            registerMap: {
              actuators_NumericOutput: '%QW0..%QW15 (Holding Regs 0..15, NumericOutputOffset=0)',
              sensors_NumericInput: '%QW16..%QW31 (Holding Regs 16..31, NumericInputOffset=16)',
            },
            note: '%IX/%IW are read-only to Modbus clients and require hardware/master producers in OpenPLC v4.4.0; %M is avoided.',
          },
          null,
          2,
        ),
      },
    ],
  }),
)

server.registerResource(
  'factoryio-prefab-summary',
  'factoryio://prefab-summary',
  { description: 'Summary of extracted Factory I/O 3D prefabs and I/O pins', mimeType: 'application/json' },
  async (uri) => ({
    contents: [
      {
        uri: uri.href,
        text: JSON.stringify(listPrefabsSummary(), null, 2),
      },
    ],
  }),
)

async function cleanupTrackedSessions(): Promise<void> {
  for (const sessionId of [...trackedDebugSessions]) {
    try {
      const meta = resolveSessionSocket(config.openplcUserData, sessionId)
      await sendDebugSocketRequest(meta.socketPath, { kind: 'close', releaseForces: true }, 2000)
    } catch {
      // Best-effort cleanup.
    }
    trackedDebugSessions.delete(sessionId)
  }
}

process.on('SIGINT', async () => {
  await cleanupTrackedSessions()
  process.exit(0)
})
process.on('SIGTERM', async () => {
  await cleanupTrackedSessions()
  process.exit(0)
})

async function main() {
  const transport = new StdioServerTransport()
  await server.connect(transport)
}

main().catch((err) => {
  console.error('Fatal MCP error:', err)
  process.exit(1)
})
