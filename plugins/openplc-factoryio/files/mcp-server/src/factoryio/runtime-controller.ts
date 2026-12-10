import { execFile, spawn } from 'node:child_process'
import { existsSync, mkdirSync, writeFileSync } from 'node:fs'
import http from 'node:http'
import https from 'node:https'
import { join, win32 } from 'node:path'
import { promisify } from 'node:util'
import type { ServerConfig } from '../config.js'

const execFileAsync = promisify(execFile)

/** Convert a Linux host path under Wine prefix or filesystem into a Wine `Z:\...` path for `auto.cfg`. */
export function toWinePath(linuxPath: string): string {
  return 'Z:' + win32.normalize(linuxPath.replace(/\//g, '\\'))
}

export function writeAutoCfg(
  config: ServerConfig,
  opts: {
    scenePath?: string
    startInRunMode?: boolean
    enableWebServer?: boolean
    modbusHost?: string
    modbusPort?: number
    modbusAutoConnect?: boolean
  },
): string {
  mkdirSync(config.factoryioUserDocsDir, { recursive: true })
  const cfgPath = join(config.factoryioUserDocsDir, 'auto.cfg')
  const lines = [
    `app.run_in_background = True`,
    `app.web_server = ${opts.enableWebServer === false ? 'False' : 'True'}`,
    `app.web_server_url = "http://*:7410"`,
    `ui.show_welcome_window = False`,
    `drivers.modbustcp_client.ip_address = "${opts.modbusHost ?? '127.0.0.1'}"`,
    `drivers.modbustcp_client.port = ${opts.modbusPort ?? 502}`,
    `drivers.modbustcp_client.slave_id = 1`,
    `drivers.modbustcp_client.auto_connect = ${opts.modbusAutoConnect === false ? 'False' : 'True'}`,
  ]
  if (opts.scenePath) {
    lines.push(`scene.load_from_path("${toWinePath(opts.scenePath).replace(/\\/g, '\\\\')}")`)
  }
  if (opts.startInRunMode) {
    lines.push(`scene.start_in_run_mode = True`)
  }
  writeFileSync(cfgPath, lines.join('\n') + '\n', 'utf-8')
  return cfgPath
}

export async function isFactoryIoRunning(): Promise<{ running: boolean; pids: string[] }> {
  try {
    const { stdout } = await execFileAsync('pgrep', ['-f', 'Factory IO\\.exe'])
    const pids = stdout.trim().split('\n').filter(Boolean)
    return { running: pids.length > 0, pids }
  } catch {
    return { running: false, pids: [] }
  }
}

export async function stopFactoryIo(): Promise<{ stopped: boolean }> {
  const status = await isFactoryIoRunning()
  if (!status.running) return { stopped: true }
  try {
    await execFileAsync('pkill', ['-f', 'Factory IO\\.exe'])
  } catch {
    // Ignore if already exited.
  }
  await new Promise((r) => setTimeout(r, 1500))
  const after = await isFactoryIoRunning()
  if (after.running) {
    try {
      await execFileAsync('pkill', ['-9', '-f', 'Factory IO\\.exe'])
    } catch {
      // Ignore.
    }
  }
  return { stopped: true }
}

export async function startFactoryIo(
  config: ServerConfig,
  opts: {
    scenePath?: string
    startInRunMode?: boolean
    enableWebServer?: boolean
    modbusHost?: string
    modbusPort?: number
    restartIfRunning?: boolean
  } = {},
): Promise<{ pid: number | undefined; autoCfgPath: string; webApiReachable: boolean }> {
  if (!existsSync(config.factoryioBin)) {
    throw new Error(`Factory I/O launcher not found at ${config.factoryioBin}`)
  }
  const running = await isFactoryIoRunning()
  if (running.running && opts.restartIfRunning) {
    await stopFactoryIo()
  }

  const autoCfgPath = writeAutoCfg(config, opts)

  if (!running.running || opts.restartIfRunning) {
    const child = spawn(config.factoryioBin, [], {
      detached: true,
      stdio: 'ignore',
      env: {
        ...process.env,
        DISPLAY: process.env.DISPLAY || ':0',
      },
    })
    child.unref()
    // Poll Web API up to 15s while Wine + Unity + auto.cfg finish initializing.
    let webApiReachable = false
    for (let i = 0; i < 15; i++) {
      await new Promise((r) => setTimeout(r, 1000))
      if (await checkWebApiAvailable(config.factoryioWebApiUrl)) {
        webApiReachable = true
        break
      }
    }
    return { pid: child.pid, autoCfgPath, webApiReachable }
  }

  const webApiReachable = await checkWebApiAvailable(config.factoryioWebApiUrl)
  return { pid: Number(running.pids[0]), autoCfgPath, webApiReachable }
}

export async function checkWebApiAvailable(baseUrl: string): Promise<boolean> {
  const res = await callFactoryIoWebApi(baseUrl, 'GET', '/api/tags')
  return res.ok
}

export async function callFactoryIoWebApi<T = unknown>(
  baseUrl: string,
  method: 'GET' | 'PUT',
  path: string,
  body?: unknown,
): Promise<{ ok: boolean; status: number; data?: T; error?: string }> {
  const url = new URL(path, baseUrl)
  const payload = body !== undefined ? JSON.stringify(body) : undefined
  const client = url.protocol === 'https:' ? https : http

  return new Promise((resolve) => {
    const req = client.request(
      url,
      {
        method,
        timeout: 4000,
        headers: payload
          ? {
              'Content-Type': 'application/json',
              'Content-Length': Buffer.byteLength(payload),
            }
          : undefined,
      },
      (res) => {
        const chunks: Buffer[] = []
        res.on('data', (c: Buffer) => chunks.push(c))
        res.on('end', () => {
          const text = Buffer.concat(chunks).toString('utf-8')
          const status = res.statusCode ?? 0
          let data: T | undefined
          if (text) {
            try {
              data = JSON.parse(text) as T
            } catch {
              // Non-JSON body.
            }
          }
          if (status < 200 || status >= 300) {
            resolve({
              ok: false,
              status,
              error: `Factory I/O Web API returned HTTP ${status}${status === 403 ? ' (may require Ultimate/active trial license)' : ''}: ${text.slice(0, 200)}`,
            })
            return
          }
          resolve({ ok: true, status, data })
        })
      },
    )

    req.on('timeout', () => {
      req.destroy(new Error('Request timed out'))
    })
    req.on('error', (err) => {
      resolve({
        ok: false,
        status: 0,
        error: `Factory I/O Web API unreachable at ${baseUrl}: ${err.message}. Fallback: inspect/control I/O via openplc_debug.`,
      })
    })

    if (payload) req.write(payload)
    req.end()
  })
}
