// What the command's tests share: a project, a home folder and a directory port of a test's own, and
// each command a process of its own over real servers (cli/DESIGN.md 5).
import type test from 'node:test'
import { type ChildProcess, spawn } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import readline from 'node:readline'
import type { RunState } from '../door.ts'
import { port, repo } from '../../server/test/real.ts'

export const FERO = path.join(repo, 'cli', 'index.ts')
const ENTRY = JSON.stringify(path.join(repo, 'server', 'index.ts'))

export const server = (version: string): string => `import { fero } from ${ENTRY}
import { word } from './word.ts'
await fero.server()
await fero('orders', { server: true })
console.log(word, '${version}')
`
const CLIENT = `import { fero } from ${ENTRY}
const link = await fero.connect()
const orders: any = await fero('orders', { rendezvous: process.env.FERO_RENDEZVOUS })
console.log(JSON.stringify(await orders.data['o-1'].get()))
link.close()
`

/** A project named \`shop\` in a folder of its own, and what runs commands in it. */
export const project = async (t: test.TestContext) => {
  const top = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-cli-'))
  const dir = path.join(top, 'shop')
  fs.mkdirSync(dir)
  const write = (f: string, text: string): void => {
    fs.mkdirSync(path.dirname(path.join(dir, f)), { recursive: true })
    fs.writeFileSync(path.join(dir, f), text)
  }
  write('package.json', '{ "name": "shop", "type": "module", "main": "server.ts" }')
  write('word.ts', 'export const word = \'hello\'\n')
  write('server.ts', server('v1'))
  write('client.ts', CLIENT)
  const env = { ...process.env, HOME: top, FERO_RENDEZVOUS: `127.0.0.1:${await port()}` }
  const live = new Set<ChildProcess>()
  t.after(async () => {
    for (const c of live) c.kill('SIGKILL')
    fs.rmSync(top, { recursive: true, force: true, maxRetries: 20, retryDelay: 50 })
  })
  const start = (args: string[], cwd = dir): { child: ChildProcess, out: string[], err: string[], code: Promise<number | null> } => {
    const child = spawn(process.execPath, args, { cwd, env, stdio: ['ignore', 'pipe', 'pipe'] })
    live.add(child)
    const out: string[] = [], err: string[] = []
    readline.createInterface({ input: child.stdout }).on('line', (l) => { out.push(l) })
    readline.createInterface({ input: child.stderr }).on('line', (l) => { err.push(l) })
    return { child, out, err, code: new Promise((resolve) => { child.once('close', (code) => { live.delete(child); resolve(code) }) }) }
  }
  /** Runs a command to its end: its code, and what it printed. */
  const fero = async (...words: string[]): Promise<{ code: number | null, out: string, err: string }> => {
    const c = start([FERO, ...words])
    const code = await c.code
    return { code, out: c.out.join('\n'), err: c.err.join('\n') }
  }
  /** Starts `fero run --json` and reads its events. */
  const run = (...words: string[]) => {
    const c = start([FERO, 'run', '--json', ...words])
    const events = (): Record<string, unknown>[] => c.out.map((l) => JSON.parse(l) as Record<string, unknown>)
    return { ...c, events, saw: (event: string, from = 0): number => events().slice(from).filter((e) => e['event'] === event).length }
  }
  const state = async (): Promise<RunState | undefined> => (JSON.parse((await fero('ls', '--json')).out) as RunState[])[0]
  return { top, dir, rendezvous: env.FERO_RENDEZVOUS, write, start, fero, run, state }
}

/** Whether a process lives. */
export const lives = (pid: number): boolean => { try { process.kill(pid, 0); return true } catch { return false } }
