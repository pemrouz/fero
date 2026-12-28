// The door (cli/DESIGN.md 2.4): the socket file a run answers on, and asking every run on this
// computer. A caller connects and gets the run's state as one line of JSON. The file is named for
// the run, so opening it is also how one run of a folder keeps out a second with its name.
import fs from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'
import type { Health } from '../server/shell.ts'
import { note } from './out.ts'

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
  /** The project its servers run with, whole: `shop-3f9a2c1e`, `shop-3f9a2c1e@2`. */
  readonly project: string
  /** Its name among its folder's runs: `1`, `2`, `try-2`. */
  readonly run: string
  /** The project's folder. */
  readonly home: string
  /** The run's own folder in it, with its rows and its log. */
  readonly dir: string
  readonly file: string
  readonly pid: number
  readonly since: number
  readonly servers: readonly ServerState[]
}

/** How long a run has to answer, in ms. */
const WAIT_MS = 2000
/** The longest a socket's path can be, in bytes; a longer one is cut short, and made elsewhere. */
const LONGEST = 103

const folder = (): string => path.join(os.homedir(), '.fero', 'run')

/** The door's file of the run with this project: one a computer, as its servers' names are. */
const fileOf = (project: string): string => path.join(folder(), `${encodeURIComponent(project)}.sock`)

/** A door this process holds. */
export interface Door {
  /** Gives callers what `state` gives; those who came before wait for it. */
  answer(state: () => Promise<RunState>): void
  /** Closes it, and deletes its file. */
  close(): void
}

/** Opens the door of the run with this project; null when another process has it open. */
export const openDoor = async (project: string): Promise<Door | null> => {
  fs.mkdirSync(folder(), { recursive: true, mode: 0o700 })
  const file = fileOf(project)
  if (Buffer.byteLength(file) > LONGEST) throw new Error(`${file} is too long a path for a socket`)
  let ready = (_: () => Promise<RunState>): void => {}
  const state = new Promise<() => Promise<RunState>>((resolve) => { ready = resolve })
  const s = net.createServer((c) => {
    c.on('error', () => {})
    state.then((f) => f()).then((v) => { c.end(`${JSON.stringify(v)}\n`) }, () => { c.destroy() })
  })
  for (;;) {
    const e = await new Promise<NodeJS.ErrnoException | null>((resolve) => {
      s.once('error', resolve)
      s.listen(file, () => { s.off('error', resolve); resolve(null) })
    })
    if (e === null) return { answer: ready, close: () => { s.close() } }
    if (e.code !== 'EADDRINUSE') throw e
    if (await held(file)) return null
  }
}

/** Deletes a door's file when nobody listens there: its run is dead. */
const tidy = (file: string, e: NodeJS.ErrnoException): void => { if (e.code === 'ECONNREFUSED') fs.rmSync(file, { force: true }) }

/** Whether a process listens on a door's file. */
const held = (file: string): Promise<boolean> => new Promise((resolve) => {
  const c = net.createConnection(file, () => { c.destroy(); resolve(true) })
  c.on('error', (e) => { tidy(file, e); resolve(false) })
})

/** One run's state; null when nobody answers there. */
const askRun = (file: string): Promise<RunState | null> => new Promise((resolve) => {
  let text = ''
  const c = net.createConnection(file)
  c.setTimeout(WAIT_MS, () => {
    note(`fero: the run ${decodeURIComponent(path.basename(file, '.sock'))} does not answer`)
    c.destroy()
    resolve(null)
  })
  c.setEncoding('utf8')
  c.on('data', (d: string) => { text += d })
  c.on('error', (e) => { tidy(file, e); resolve(null) })
  c.on('end', () => {
    try { resolve(JSON.parse(text) as RunState) } catch { resolve(null) }
  })
})

/** The run with this project, null when none is up. */
export const runOn = (project: string): Promise<RunState | null> => askRun(fileOf(project))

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
