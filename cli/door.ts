// The door (cli/DESIGN.md 2.4): the socket file a run answers on, and asking every run on this
// computer. A caller connects and gets the run's state as one line of JSON.
import fs from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'
import type { Health } from '../server/shell.ts'

/** One server of a run, as the run sees it. */
export interface ServerState {
  /** Its number, from 1. */
  readonly server: number
  readonly address: string
  /** The folder of its rows and its recording. */
  readonly dir: string
  readonly state: 'starting' | 'up' | 'stopping' | 'down'
  /** When it came to that state, in ms since 1970. */
  readonly since: number
  readonly pid: number | null
  /** Its own health; null when it did not answer. */
  readonly health: Health | null
}

/** A run, as its door gives it. */
export interface RunState {
  readonly project: string
  /** The folder of the project's package.json. */
  readonly folder: string
  readonly file: string
  readonly pid: number
  readonly since: number
  readonly servers: readonly ServerState[]
}

/** How long a run has to answer, in ms. */
const WAIT_MS = 2000

const folder = (): string => path.join(os.homedir(), '.fero', 'run')

/** Opens this process's door. Gives what closes it, and deletes its file. */
export const openDoor = async (state: () => Promise<RunState>): Promise<() => void> => {
  fs.mkdirSync(folder(), { recursive: true, mode: 0o700 })
  const file = path.join(folder(), `${process.pid}.sock`)
  fs.rmSync(file, { force: true })
  const s = net.createServer((c) => {
    c.on('error', () => {})
    state().then((v) => { c.end(`${JSON.stringify(v)}\n`) }, () => { c.destroy() })
  })
  await new Promise<void>((resolve, reject) => {
    s.once('error', reject)
    s.listen(file, resolve)
  })
  return () => { s.close() }
}

/** One run's state; null when nobody answers there, and a dead run's file is deleted. */
const askRun = (file: string): Promise<RunState | null> => new Promise((resolve) => {
  let text = ''
  const c = net.createConnection(file)
  c.setTimeout(WAIT_MS, () => { c.destroy(); resolve(null) })
  c.setEncoding('utf8')
  c.on('data', (d: string) => { text += d })
  c.on('error', (e: NodeJS.ErrnoException) => {
    if (e.code === 'ECONNREFUSED') fs.rmSync(file, { force: true })
    resolve(null)
  })
  c.on('end', () => {
    try { resolve(JSON.parse(text) as RunState) } catch { resolve(null) }
  })
})

/** Every run on this computer, by project. */
export const runs = async (): Promise<RunState[]> => {
  let files: string[]
  try { files = fs.readdirSync(folder()) } catch { return [] }
  const all = await Promise.all(files.filter((f) => f.endsWith('.sock')).map((f) => askRun(path.join(folder(), f))))
  return all.filter((r) => r !== null).sort((a, b) => (a.project < b.project ? -1 : 1))
}

/** The resources a run's servers hold, fero's own left out. */
export const resourcesOf = (r: RunState): string[] =>
  [...new Set(r.servers.flatMap((s) => s.health?.groups ?? []).map((g) => g.name).filter((n) => n !== null && !n.startsWith('#')))].sort() as string[]
