// A run's place in its project's folder (cli/DESIGN.md 2.2, 2.4): its own folder in `.fero/`,
// with its servers' addresses, picked once and kept; and its door, the socket file it answers on
// when it is asked how it is. `fero run` takes a place for the servers it starts. A server that
// `node` alone started, with no `hosts`, `me` or `dir` set, takes one for itself (`inFolder`;
// spec/CONFIG.md pick 18). A client finds a server through the box's directory, never by this.
import fs from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'
import { later, mono, now, randomBytes } from '../client/src/world.ts'
import { FeroError, refused } from '../client/src/error.ts'
import { RENDEZVOUS } from '../client/src/find.ts'
import { hold } from '../client/src/node.ts'
import { FIRST, type FolderSettings, KEEPS, RUN_VAR, inRun, jsonOf, script } from './config.ts'
import type { Settings } from './line.ts'
import { type Health, isUp } from './shell.ts'

const config = (resource: string, detail: string, hint: string): FeroError => refused('config', resource, { detail, hint })
const wait = (ms: number): Promise<void> => new Promise((done) => { later(ms, done) })
const why = (e: unknown): string => (e instanceof Error ? e.message : String(e))

// ── The folder and its ports ────────────────────────────────────────────────────────────────

const LOW = 21_000
const HIGH = 32_000
const LOCAL = '127.0.0.1'
/** How long a run waits for its own ports to be free, in ms. */
const LET_GO_MS = 2000

/** Whether nothing listens on `port` of this computer. */
const free = (port: number): Promise<boolean> => new Promise((resolve) => {
  const s = net.createServer()
  s.once('error', () => { resolve(false) })
  s.listen(port, LOCAL, () => { s.close(() => { resolve(true) }) })
})

/**
 * `n` free addresses. Below the ports the system hands out by itself, so that none is another
 * program's by chance when the run starts again.
 */
const pick = async (n: number): Promise<string[]> => {
  const out: string[] = []
  const drawn = new DataView(randomBytes(4).buffer).getUint32(0)
  for (let port = LOW + drawn % (HIGH - LOW - 1000); out.length < n; port++) {
    if (port >= HIGH) throw new Error('no free port between 21000 and 31999')
    if (await free(port)) out.push(`${LOCAL}:${port}`)
  }
  return out
}

/** The project a folder is, and the project its rows are of. */
export type Home = FolderSettings['home']

/** A run's own folder, in the project's. */
export const folderOf = (home: string, run: string): string => path.join(home, '.fero', run)

/** The folder of a run's server `n`, from 1: its rows and its recording. */
export const dirOf = (folder: string, n: number): string => path.join(folder, `m${n}`)

/**
 * `.fero/`, which holds every row: its owner's alone to read, never the project's to commit, and
 * kept with the project its rows are of, so that a folder that moves takes them along.
 */
const keepRows = (home: Home, name: string): void => {
  const file = path.join(home.folder, KEEPS)
  const { project, folder } = jsonOf(fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : null)
  if (typeof project === 'string' && project !== home.project) throw config(name, `the rows in ${path.dirname(file)} were copied from ${String(folder)}, which has them still`, 'Run them there, or delete the .fero folder here to start with none.')
  if (folder === home.folder) return
  fs.mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 })
  fs.writeFileSync(path.join(path.dirname(file), '.gitignore'), '*\n')
  save(file, { project: home.project, folder: home.folder })
}

/** Writes a file whole or not at all: a kill midway leaves what was there. */
const save = (file: string, value: unknown): void => {
  const made = `${file}.${process.pid}`
  fs.writeFileSync(made, `${JSON.stringify(value, null, 2)}\n`)
  fs.renameSync(made, file)
}

/** How a server is started beside a run of its folder, for a hint. */
export const BESIDE = `start this one beside it, with rows of its own: ${RUN_VAR}=<name> node <file>`

/** `1 server`, `3 servers`. */
export const servers = (n: number): string => `${n} server${n === 1 ? '' : 's'}`

/** The addresses of the run whose folder is `own`, made with `copies` of them the first time. */
const hostsOf = async (own: string, copies: number | undefined, name: string): Promise<readonly string[]> => {
  const file = path.join(own, 'run.json')
  if (!fs.existsSync(file)) {
    fs.mkdirSync(own, { recursive: true })
    const hosts = await pick(copies ?? 1)
    save(file, { hosts })
    return hosts
  }
  const { hosts } = jsonOf(fs.readFileSync(file, 'utf8')) as { hosts?: readonly string[] }
  if (hosts === undefined) throw config(name, `${file} names no hosts, the addresses its rows were made with`, `Put it back as it was; or delete ${own}, and the run starts with no rows.`)
  if (copies !== undefined && copies !== hosts.length) {
    throw config(name, `this run was started with ${servers(hosts.length)}, and their number can't change yet`, `Start it with fero run and no --copies, or start another run beside it: fero run --as <name> --copies ${copies}.`)
  }
  // The servers of a run that was just killed let go of theirs in a moment.
  const end = mono() + LET_GO_MS
  for (const h of hosts) {
    while (!await free(Number(h.slice(h.lastIndexOf(':') + 1)))) {
      if (mono() > end) throw config(name, `${h}, the address of the run in ${own}, is taken: by a server of this folder that fero can not ask, by one of another project, or by another program`, `Stop that one first, or ${BESIDE}, or fero run --as <name>.`)
      await wait(50)
    }
  }
  return hosts
}

// ── The door ────────────────────────────────────────────────────────────────────────────────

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
  /** Its process: `fero run`'s, or the server's own when `node` alone started it. */
  readonly pid: number
  readonly since: number
  readonly servers: readonly ServerState[]
}

/** How long a run has to answer, in ms. */
const WAIT_MS = 2000
/** The longest a socket's path can be, in bytes; a longer one is cut short, and made elsewhere. */
const LONGEST = 103

/** Where the doors of this computer's runs are, each ending in `.sock`. */
export const doors = (): string => path.join(os.homedir(), '.fero', 'run')

/** The door's file of the run with this project: one a computer, as its servers' names are. */
const fileOf = (project: string): string => path.join(doors(), `${encodeURIComponent(project)}.sock`)

/** A door this process holds. */
export interface Door {
  /** Gives callers what `state` gives; those who came before wait for it. */
  answer(state: () => RunState | Promise<RunState>): void
  /** Closes it, and deletes its file. */
  close(): void
}

/** Opens the door of the run with this project; null when another process has it open. */
export const openDoor = async (project: string): Promise<Door | null> => {
  fs.mkdirSync(doors(), { recursive: true, mode: 0o700 })
  const file = fileOf(project)
  if (Buffer.byteLength(file) > LONGEST) throw new Error(`${file} is too long a path for a socket`)
  let ready = (_: () => RunState | Promise<RunState>): void => {}
  const state = new Promise<() => RunState | Promise<RunState>>((resolve) => { ready = resolve })
  const s = net.createServer((c) => {
    c.on('error', () => {})
    state.then((f) => f()).then((v) => { c.end(`${JSON.stringify(v)}\n`) }, () => { c.destroy() })
  })
  for (;;) {
    const e = await new Promise<NodeJS.ErrnoException | null>((resolve) => {
      s.once('error', resolve)
      s.listen(file, () => { s.off('error', resolve); resolve(null) })
    })
    if (e === null) {
      // The servers behind it keep their process, not the door.
      s.unref()
      return { answer: ready, close: () => { s.close() } }
    }
    if (e.code !== 'EADDRINUSE') throw e
    if (await held(file)) return null
  }
}

/** Which file is at `file` now; undefined for none. */
const which = (file: string): string | undefined => {
  const s = fs.statSync(file, { bigint: true, throwIfNoEntry: false })
  return s === undefined ? undefined : `${s.ino} ${s.mtimeNs}`
}

/**
 * Deletes the door's file `dead`, where nobody listens. Another process may have done so and
 * opened its own there since, so the file is moved away before it is looked at, and a live one
 * is put back.
 */
const tidy = (file: string, dead: string | undefined): void => {
  const away = `${file}.${process.pid}`
  try { fs.renameSync(file, away) } catch { return }
  if (which(away) === dead) fs.rmSync(away)
  else fs.renameSync(away, file)
}

/** Connects to a door; `none` is told when nobody is there. The door of a dead run is deleted. */
const knock = (file: string, none: () => void): net.Socket => {
  const seen = which(file)
  const c = net.createConnection(file)
  c.on('error', (e: NodeJS.ErrnoException) => { if (e.code === 'ECONNREFUSED') tidy(file, seen); none() })
  return c
}

/** Whether a process listens on a door's file. */
const held = (file: string): Promise<boolean> => new Promise((resolve) => {
  const c = knock(file, () => { resolve(false) })
  c.on('connect', () => { c.destroy(); resolve(true) })
})

/** The state of the run whose door is `file`; `silent` when it is up and gives none, null when no run is. */
export const askRun = (file: string): Promise<RunState | 'silent' | null> => new Promise((resolve) => {
  let text = ''
  const c = knock(file, () => { resolve(null) })
  const late = later(WAIT_MS, () => { c.destroy(); resolve('silent') })
  c.setEncoding('utf8')
  c.on('data', (d: string) => { text += d })
  c.on('end', () => {
    try { resolve(JSON.parse(text) as RunState) } catch { resolve(null) }
  })
  c.on('close', late)
})

// ── A place ─────────────────────────────────────────────────────────────────────────────────

/** What a run holds while it is up. */
export interface Place {
  readonly run: string
  /** The project its servers run with, whole. */
  readonly project: string
  /** The run's own folder. */
  readonly folder: string
  /** Its servers' addresses, in order. */
  readonly hosts: readonly string[]
  /** Null when the home folder takes no socket. */
  readonly door: Door | null
}

/** Which run is asked for, and by whom. */
export interface Wanted {
  readonly home: Home
  /** The project's name, without its run. */
  readonly project: string
  /** The run's name; undefined for the folder's first that is not up. */
  readonly run: string | undefined
  /** How many servers; undefined for as many as it has, or one. */
  readonly copies?: number
}

/**
 * Takes the place of a run of `home`. Its door is open from here on, which keeps any other
 * process from being that run, and its servers' folders are made. `name` is what a refusal is
 * about: whatever stops it is a FeroError (`error-shape.1`), and leaves no door.
 */
export const takePlace = async (w: Wanted, name: string): Promise<Place> => {
  let door: Door | null = null
  try {
    keepRows(w.home, name)
    const took = await takeRun(w, name)
    door = took.door
    const folder = folderOf(w.home.folder, took.run)
    const hosts = await hostsOf(folder, w.copies, name)
    hosts.forEach((_, i) => { fs.mkdirSync(dirOf(folder, i + 1), { recursive: true }) })
    return { run: took.run, project: inRun(w.project, took.run), folder, hosts, door }
  } catch (e) {
    door?.close()
    throw e instanceof FeroError ? e : config(name, `no run could start in ${w.home.folder}: ${why(e)}`, 'Its .fero folder holds the rows: this user must be able to read it and write in it.')
  }
}

const takeRun = async (w: Wanted, name: string): Promise<{ run: string, door: Door | null }> => {
  for (let n = Number(FIRST); ; n++) {
    const run = w.run ?? String(n)
    const project = inRun(w.project, run)
    let door: Door | null
    try {
      door = await openDoor(project)
    } catch (e) {
      // A run nobody can ask still runs: a home folder with too long a path takes no socket.
      console.error(`fero: fero ls will not see this run: ${why(e)}`)
      return { run, door: null }
    }
    if (door !== null) return { run, door }
    // A folder and its copy, one of them moved since, or two that FERO_PROJECT gives one name.
    const other = await askRun(fileOf(project))
    if (other !== null && other !== 'silent' && other.home !== w.home.folder) throw config(name, `this folder's project, ${w.project}, runs from ${other.home}`, 'Stop that one first, or start this one with no .fero folder and a project of its own.')
    if (w.run !== undefined) throw config(name, `the run ${w.run} of this folder is up already`, `Stop it first, or give this one another name: fero run --as <name>, or ${RUN_VAR}=<name> node <file>.`)
  }
}

/** A server in its folder's place: its run, what it starts with, what its door says once it runs, and the place's end. */
export interface Alone { readonly run: string, readonly settings: Settings, readonly up: (health: () => Health | null) => void, readonly end: () => void }

/** Takes a place of one server for this process. */
export const inFolder = async (s: FolderSettings, name: string): Promise<Alone> => {
  const { home, run, project, ...rest } = s
  // No timer holds a process, and the ports are waited for on one.
  const letGo = hold()
  let place: Place
  try { place = await takePlace({ home, run, project }, name) } finally { letGo() }
  const { folder, hosts, door } = place
  const end = (): void => { door?.close() }
  const [address] = hosts
  if (address === undefined || hosts.length > 1) {
    end()
    throw config(name, `the rows in ${folder} are of ${servers(hosts.length)}, and this is one`, `Start that run with fero run, or ${BESIDE}.`)
  }
  const dir = dirOf(folder, 1)
  const since = now()
  // Said before the start, which can hold this thread for seconds (spec/SHELL.md 2.12).
  console.error(`fero: ${place.run === FIRST ? 'this folder\'s server' : `run ${place.run} of this folder, which ${RUN_VAR}=${place.run} joins`}; its rows are kept in ${folder}`)
  let upSince = since
  let wasUp = false
  return {
    run: place.run,
    settings: { rendezvous: RENDEZVOUS, ...rest, project: place.project, hosts, me: 0, dir },
    up: (health) => {
      door?.answer(() => {
        const h = health()
        if (isUp(h) !== wasUp) { wasUp = !wasUp; upSince = now() }
        return {
          project: place.project, run: place.run, home: home.folder, dir: folder, file: script(), pid: process.pid, since,
          servers: [{ server: 1, address, dir, state: wasUp ? 'up' : 'starting', since: upSince, pid: process.pid, health: h }],
        }
      })
    },
    end,
  }
}
