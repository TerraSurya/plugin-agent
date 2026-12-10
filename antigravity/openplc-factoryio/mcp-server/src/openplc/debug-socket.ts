import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { createConnection } from 'node:net'
import { join } from 'node:path'

export interface DebugSessionMeta {
  sessionId: string
  socketPath: string
  projectPath?: string
  target?: string
  pid?: number
}

export interface DebugResponse {
  id: number
  ok: boolean
  data?: Record<string, unknown>
  error?: { code: string; message: string }
}

export function getSessionsDir(userDataDir: string): string {
  return join(userDataDir, 'User', 'cli-sessions')
}

export function listLocalSessions(userDataDir: string): DebugSessionMeta[] {
  const dir = getSessionsDir(userDataDir)
  if (!existsSync(dir)) return []
  const files = readdirSync(dir).filter((f) => f.endsWith('.json'))
  const sessions: DebugSessionMeta[] = []
  for (const file of files) {
    const sessionId = file.replace(/\.json$/, '')
    const sock = join(dir, `${sessionId}.sock`)
    if (!existsSync(sock)) continue
    try {
      const meta = JSON.parse(readFileSync(join(dir, file), 'utf-8')) as Record<string, unknown>
      sessions.push({
        sessionId,
        socketPath: sock,
        projectPath: typeof meta.projectPath === 'string' ? meta.projectPath : undefined,
        target: typeof meta.target === 'string' ? meta.target : undefined,
        pid: typeof meta.pid === 'number' ? meta.pid : undefined,
      })
    } catch {
      sessions.push({ sessionId, socketPath: sock })
    }
  }
  return sessions
}

let nextRequestId = 1

/** Send a single NDJSON request to an active OpenPLC debug Unix socket and await its matching response. */
export async function sendDebugSocketRequest(
  socketPath: string,
  payload: Record<string, unknown>,
  timeoutMs = 10_000,
): Promise<DebugResponse> {
  if (!existsSync(socketPath)) {
    throw new Error(`Debug session socket does not exist: ${socketPath}`)
  }

  const id = nextRequestId++
  const message = JSON.stringify({ id, ...payload }) + '\n'

  return new Promise((resolve, reject) => {
    const socket = createConnection(socketPath)
    let buffer = ''
    let settled = false

    const timer = setTimeout(() => {
      if (settled) return
      settled = true
      socket.destroy()
      reject(new Error(`Timeout waiting for response id=${id} on ${socketPath}`))
    }, timeoutMs)

    socket.on('connect', () => {
      socket.write(message)
    })

    socket.on('data', (chunk) => {
      buffer += chunk.toString('utf-8')
      let idx: number
      while ((idx = buffer.indexOf('\n')) !== -1) {
        const line = buffer.slice(0, idx).trim()
        buffer = buffer.slice(idx + 1)
        if (!line) continue
        try {
          const parsed = JSON.parse(line) as DebugResponse
          if (parsed.id === id) {
            settled = true
            clearTimeout(timer)
            socket.end()
            resolve(parsed)
            return
          }
        } catch (err) {
          settled = true
          clearTimeout(timer)
          socket.destroy()
          reject(err)
          return
        }
      }
    })

    socket.on('error', (err) => {
      if (settled) return
      settled = true
      clearTimeout(timer)
      reject(err)
    })

    socket.on('close', () => {
      if (!settled) {
        settled = true
        clearTimeout(timer)
        reject(new Error(`Socket ${socketPath} closed before answering id=${id}`))
      }
    })
  })
}

/** Resolve explicit sessionId or auto-select the sole active session. */
export function resolveSessionSocket(userDataDir: string, sessionId?: string): DebugSessionMeta {
  const sessions = listLocalSessions(userDataDir)
  if (sessionId) {
    const found = sessions.find((s) => s.sessionId === sessionId)
    if (!found) {
      throw new Error(`Debug session "${sessionId}" not found. Active: ${sessions.map((s) => s.sessionId).join(', ') || 'none'}`)
    }
    return found
  }
  if (sessions.length === 0) {
    throw new Error('No active debug sessions found. Call openplc_debug action="open" first.')
  }
  if (sessions.length > 1) {
    throw new Error(`Multiple debug sessions active (${sessions.map((s) => s.sessionId).join(', ')}); pass sessionId explicitly.`)
  }
  return sessions[0]
}
