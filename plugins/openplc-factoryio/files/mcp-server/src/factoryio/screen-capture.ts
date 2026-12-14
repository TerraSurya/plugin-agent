import { execFile } from 'node:child_process'
import { readFileSync, unlinkSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { promisify } from 'node:util'

const execFileAsync = promisify(execFile)

async function findFactoryIoWindowId(env: NodeJS.ProcessEnv): Promise<string | undefined> {
  try {
    const { stdout } = await execFileAsync('xdotool', ['search', '--name', 'Factory I/O'], { env, timeout: 3000 })
    const ids = stdout.trim().split('\n').filter(Boolean)
    if (ids.length > 0) {
      return ids[ids.length - 1]
    }
  } catch {
    // Window lookup may fail under pure Wayland or before window creation.
  }
  return undefined
}

/**
 * Capture the active Factory I/O window (or full display fallback) as PNG base64.
 * Supports X11 (`maim` / ImageMagick `import`) and Wayland (`grim`) sessions.
 */
export async function captureFactoryIoWindow(): Promise<{
  base64Png: string
  windowId?: string
  backend: 'maim' | 'import' | 'grim'
}> {
  const display = process.env.DISPLAY || ':0'
  const env: NodeJS.ProcessEnv = { ...process.env, DISPLAY: display }
  const windowId = await findFactoryIoWindowId(env)

  const outFile = join(tmpdir(), `factoryio-capture-${Date.now()}.png`)
  const errors: string[] = []

  const attempts: Array<{ backend: 'maim' | 'import' | 'grim'; bin: string; args: string[] }> = [
    {
      backend: 'maim',
      bin: 'maim',
      args: windowId ? ['-i', windowId, outFile] : [outFile],
    },
    {
      backend: 'import',
      bin: 'import',
      args: ['-window', windowId ?? 'root', `png:${outFile}`],
    },
    {
      backend: 'grim',
      bin: 'grim',
      args: [outFile],
    },
  ]

  try {
    for (const attempt of attempts) {
      try {
        await execFileAsync(attempt.bin, attempt.args, { env, timeout: 5000 })
        const buf = readFileSync(outFile)
        return { base64Png: buf.toString('base64'), windowId, backend: attempt.backend }
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err)
        errors.push(`${attempt.backend}: ${msg}`)
      }
    }
    throw new Error(
      `Failed to capture Factory I/O screenshot (tried maim, import, grim). Details: ${errors.join(' | ')}`,
    )
  } finally {
    try {
      unlinkSync(outFile)
    } catch {
      // Ignore cleanup error.
    }
  }
}
