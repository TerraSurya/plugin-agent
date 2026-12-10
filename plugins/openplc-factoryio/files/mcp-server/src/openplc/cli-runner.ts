import { execFile, spawn } from 'node:child_process'
import { existsSync } from 'node:fs'
import { promisify } from 'node:util'
import type { ServerConfig } from '../config.js'

const execFileAsync = promisify(execFile)

export interface CliResponse<T = unknown> {
  ok: boolean
  exitCode: number
  data?: T
  error?: { code: string; message: string }
  stderrSummary?: string
}

/** Resolve executable and base arguments (`openplc-cli` shim or AppImage `--cli`). */
export function resolveCliInvocation(config: ServerConfig): { bin: string; prefixArgs: string[] } {
  if (existsSync(config.openplcCliBin)) {
    return { bin: config.openplcCliBin, prefixArgs: [] }
  }
  if (existsSync(config.openplcAppImagePath)) {
    return { bin: config.openplcAppImagePath, prefixArgs: ['--cli'] }
  }
  throw new Error(
    `Neither openplc-cli (${config.openplcCliBin}) nor AppImage (${config.openplcAppImagePath}) was found.`,
  )
}

function summarizeStderr(stderr: string): string | undefined {
  const lines = stderr
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith('Fontconfig warning:') && !l.startsWith('Skipping creation.') && !l.startsWith('File already exists'))
  if (lines.length === 0) return undefined
  return lines.slice(-20).join('\n')
}

function buildChildEnv(config: ServerConfig, includeCredentials: boolean): NodeJS.ProcessEnv {
  const env: NodeJS.ProcessEnv = { ...process.env }
  if (includeCredentials && config.openplcUser && config.openplcPassword) {
    env.OPENPLC_USER = config.openplcUser
    env.OPENPLC_PASSWORD = config.openplcPassword
  }
  return env
}

/** Run one-shot `openplc-cli ... --json` command and return parsed JSON output. */
export async function runOpenPlcCli<T = unknown>(
  config: ServerConfig,
  args: string[],
  options: { timeoutMs?: number; includeCredentials?: boolean; useUserData?: boolean } = {},
): Promise<CliResponse<T>> {
  const { bin, prefixArgs } = resolveCliInvocation(config)
  const fullArgs = [...prefixArgs, ...args]
  if (!fullArgs.includes('--json')) fullArgs.push('--json')
  if (options.useUserData !== false && config.openplcUserData && !fullArgs.includes('--user-data')) {
    fullArgs.push('--user-data', config.openplcUserData)
  }

  try {
    const { stdout, stderr } = await execFileAsync(bin, fullArgs, {
      timeout: options.timeoutMs ?? 120_000,
      maxBuffer: 10 * 1024 * 1024,
      env: buildChildEnv(config, Boolean(options.includeCredentials)),
    })
    const parsed = JSON.parse(stdout.trim()) as Record<string, unknown>
    return {
      ok: Boolean(parsed.ok ?? true),
      exitCode: 0,
      data: parsed as T,
      stderrSummary: summarizeStderr(stderr),
    }
  } catch (err: unknown) {
    const e = err as { code?: number | string; stdout?: string; stderr?: string; message?: string }
    const exitCode = typeof e.code === 'number' ? e.code : 1
    const stdout = (e.stdout ?? '').trim()
    if (stdout) {
      try {
        const parsed = JSON.parse(stdout) as { ok?: boolean; error?: { code?: string; message?: string } }
        return {
          ok: Boolean(parsed.ok),
          exitCode,
          data: parsed as T,
          error: parsed.error ? { code: parsed.error.code ?? 'cli_error', message: parsed.error.message ?? stdout } : undefined,
          stderrSummary: summarizeStderr(e.stderr ?? ''),
        }
      } catch {
        // Fall through to structured error wrapper below.
      }
    }
    return {
      ok: false,
      exitCode,
      error: {
        code: typeof e.code === 'string' ? e.code : `exit_${exitCode}`,
        message: summarizeStderr(e.stderr ?? '') || e.message || 'openplc-cli invocation failed',
      },
    }
  }
}

/** Run `openplc-cli simulate <project>` for a bounded duration and capture console output. */
export async function runBoundedSimulate(
  config: ServerConfig,
  projectPath: string,
  durationMs: number,
  clean = false,
): Promise<{ exitCode: number | null; stdout: string; stderr: string; timedOut: boolean }> {
  const { bin, prefixArgs } = resolveCliInvocation(config)
  const args = [...prefixArgs, 'simulate', projectPath, '--json']
  if (clean) args.push('--clean')
  if (config.openplcUserData) args.push('--user-data', config.openplcUserData)

  return new Promise((resolve) => {
    const child = spawn(bin, args, { env: buildChildEnv(config, false) })
    let stdout = ''
    let stderr = ''
    let timedOut = false

    child.stdout.on('data', (d) => {
      stdout += d.toString()
    })
    child.stderr.on('data', (d) => {
      stderr += d.toString()
    })

    const timer = setTimeout(() => {
      timedOut = true
      child.kill('SIGTERM')
      setTimeout(() => child.kill('SIGKILL'), 2000).unref()
    }, durationMs)

    child.on('close', (code) => {
      clearTimeout(timer)
      resolve({
        exitCode: code,
        stdout: stdout.trim(),
        stderr: summarizeStderr(stderr) ?? '',
        timedOut,
      })
    })
  })
}
