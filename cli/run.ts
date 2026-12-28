// `fero run` (cli/DESIGN.md 2.2): the user's file as one or more servers on this computer, started
// again one at a time when a file they loaded changes.
import { type ChildProcess, spawn } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import readline from 'node:readline'
import { FIRST, inRun } from '../server/config.ts'
import type { Health } from '../server/shell.ts'
import { GRACE } from '../server/spawn.ts'
import { type Ask, Asked, type Command } from './ask.ts'
import type { Told } from './copy.ts'
import { type Door, type RunState, type ServerState, openDoor, runOn } from './door.ts'
import { openLog } from './logs.ts'
import { json, note, say } from './out.ts'
import { type Home, homeOf, keepRows, runNamed, runOf, servers as count, settings, short } from './place.ts'

/** The box's directory, where a client with no address looks (HEAL 2.13). */
const RENDEZVOUS = '127.0.0.1:3376'
/** How often a server that is starting is asked whether it is up, in ms. */
const LOOK_MS = 50
/** How long a server has to answer for its health, in ms. */
const ANSWER_MS = 1000
/** How long a server that was up and ended waits before it is started again, in ms. */
const AGAIN_MS = 1000
/** How long a restarted server that is up has to open what it held before, in ms. */
const REOPEN_MS = 3000
/** How long a start may take before the run says what it waits for, in ms. */
const QUIET_MS = 2000
/** How often each loaded file is looked at, in ms. */
const SEE_MS = 100
/** How long a file's changes are gathered, in ms: an editor writes one in several steps. */
const GATHER_MS = 100
/** How long an ended server's last output is waited for, in ms. */
const TAIL_MS = 200
/** The settings `fero run` gives each server, and what to use in place of one. */
const OURS: Readonly<Record<string, string>> = { hosts: 'It gives its servers their addresses; say how many with --copies.', me: 'It numbers its servers itself.', dir: 'It keeps each run\'s rows in .fero/.', run: 'Name the run with --as.' }

/** One server of the run. */
interface Server {
  readonly n: number
  readonly address: string
  readonly dir: string
  state: ServerState['state']
  since: number
  child: ChildProcess | null
  /** Resolves when the child has ended and its output is read whole. */
  ended: Promise<void>
  /** Whether this child was ever up. */
  wasUp: boolean
  /** The start that waits its second. */
  again: NodeJS.Timeout | null
  /** Who waits for an answer about its health, by the ask's number. */
  readonly waits: Map<number, (h: Health | null) => void>
}

const sleep = (ms: number): Promise<void> => new Promise((resolve) => { setTimeout(resolve, ms) })
const keyOf = (g: { id: string, group: number }): string => `${g.id}/${g.group}`

/** Whether a server is up: it holds groups, and each knows its leader. */
const isUp = (h: Health | null): h is Health =>
  h !== null && h.groups.length > 0 && h.groups.every((g) => g.role === 'leads' || (g.role === 'follows' && g.leader > 0))

export const run: Command = {
  name: 'run',
  words: '[file]',
  about: 'run your file as servers here, again when it changes',
  flags: {
    copies: { value: '<1, 3 or 5>', about: 'how many servers (1, unless this run has more)' },
    as: { value: '<name>', about: 'the name of this run, whose rows are its own' },
  },
  passes: 'after --',
  more: [
    'fero run                        the main file of package.json',
    'fero run server.ts --copies 3   three servers, so one can go down',
    'fero run --as try               a run beside the others, with rows of its own',
    'fero run server.ts -- --quiet   words after -- go to your file',
  ],
  run: async (ask) => {
    const c = settings()
    const home = homeOf(c)
    const file = ask.names[0] !== undefined ? path.resolve(ask.names[0]) : home.main === null ? null : path.join(home.folder, home.main)
    if (file === null) throw new Asked('no file to run', 'Name it, as in fero run server.ts, or give package.json a "main".')
    if (!fs.existsSync(file)) throw new Asked(`there is no file ${path.relative(process.cwd(), file)}`, 'Name the file that calls fero.server().')
    const copies = ask.flags['copies'] === undefined ? undefined : Number(ask.flags['copies'])
    if (copies !== undefined && copies !== 1 && copies !== 3 && copies !== 5) throw new Asked(`--copies ${ask.flags['copies']} is no number of servers`, 'Give 1, 3 or 5: more than half of them must be up to take a write.')
    for (const w of [...ask.settings, ...ask.rest]) {
      const key = /^--fero\.(\w+)(?==|$)/i.exec(w)?.[1]?.toLowerCase() ?? ''
      if (Object.hasOwn(OURS, key)) throw new Asked(`fero run takes no --fero.${key}`, OURS[key] ?? '')
    }
    keepRows(home)
    const project = c.project ?? home.project
    const { run, door } = await takeRun(home, project, runNamed(c, ask.flags['as']))
    const { folder, hosts } = await runOf(home, run, copies).catch((e: unknown) => { door?.close(); throw e })
    return keep({ project: inRun(project, run), run, door, home: home.folder, file, folder, hosts, rendezvous: c.rendezvous === undefined ? RENDEZVOUS : null, ask })
  },
}

/**
 * The run this command is: the one named, else the folder's first that is not up. Its door is
 * open from here on, which keeps any other from being it.
 */
const takeRun = async (home: Home, project: string, name: string | undefined): Promise<{ run: string, door: Door | null }> => {
  for (let n = Number(FIRST); ; n++) {
    const run = name ?? String(n)
    let door: Door | null
    try {
      door = await openDoor(inRun(project, run))
    } catch (e) {
      // A run nobody can ask still runs: a home folder with too long a path takes no socket.
      note(`fero: fero ls will not see this run: ${e instanceof Error ? e.message : String(e)}`)
      return { run, door: null }
    }
    if (door !== null) return { run, door }
    // A folder and its copy, one of them moved since, or two that FERO_PROJECT gives one name.
    const other = await runOn(inRun(project, run))
    if (other !== null && other.home !== home.folder) throw new Asked(`this folder's project, ${project}, runs from ${other.home}`, 'Stop that one first, or start this one with no .fero folder and a FERO_PROJECT of its own.')
    if (name !== undefined) throw new Asked(`the run ${name} of this folder is up already`, 'Stop it first, or give this one another name.')
  }
}

/** What a run was started with. */
interface Start {
  /** The project its servers run with, as the config has it here. */
  readonly project: string
  /** Its name among its folder's runs. */
  readonly run: string
  readonly door: Door | null
  /** The project's folder. */
  readonly home: string
  readonly file: string
  /** The run's own folder. */
  readonly folder: string
  readonly hosts: readonly string[]
  /** The box's directory, null when the config says where it is. */
  readonly rendezvous: string | null
  readonly ask: Ask
}

/** Keeps the run going until it is told to stop. Gives the exit code. */
const keep = async (s: Start): Promise<number> => {
  const began = Date.now()
  const log = openLog(s.folder)
  // A file may name its project in its call to fero.server(), which only its servers know.
  let project = s.project
  const wide = Math.max(7, short(project).length)
  /** One line of the run: what it is about, then what happened. */
  const tell = (about: string | number, event: string, text: string, more: object = {}, print = say): void => {
    log(String(about), text)
    if (s.ask.json) say(json({ event, ...(typeof about === 'number' ? { server: about } : {}), ...more }))
    else print(`${String(about).padEnd(wide)}  ${text}`)
  }

  const all: Server[] = s.hosts.map((address, i) => ({
    n: i + 1, address, dir: path.join(s.folder, `m${i + 1}`), state: 'down', since: began, child: null, ended: Promise.resolve(), wasUp: false, again: null, waits: new Map(),
  }))
  let stopping = false
  /** Whether every server has been up at once. */
  let ready = false
  let asks = 0

  const to = (v: Server, state: Server['state']): void => { v.state = state; v.since = Date.now() }

  // ── One server ────────────────────────────────────────────────────────────────────────────

  const start = (v: Server): void => {
    if (stopping) return
    if (v.again !== null) { clearTimeout(v.again); v.again = null }
    fs.mkdirSync(v.dir, { recursive: true })
    const set = { hosts: s.hosts.join(','), me: v.n - 1, dir: v.dir, ...(s.rendezvous === null ? {} : { rendezvous: s.rendezvous }) }
    const own = Object.entries(set).map(([k, x]) => `--fero.${k}=${x}`)
    // The config reads no flag after a `--`, so the run's come before the user's own.
    const cut = s.ask.rest.includes('--') ? s.ask.rest.indexOf('--') : s.ask.rest.length
    const words = [...s.ask.rest.slice(0, cut), ...s.ask.settings, ...own, ...s.ask.rest.slice(cut)]
    // Each server leads a group of its own (`detached`), so a terminal's Ctrl-C reaches the run
    // alone, and what a server started can be ended with it.
    const child = spawn(process.execPath, ['--import', HOOK, s.file, ...words], { env: { ...process.env, FERO_RUN: s.run }, stdio: ['ignore', 'pipe', 'pipe', 'ipc'], detached: true })
    v.child = child
    v.wasUp = false
    to(v, 'starting')
    for (const [stream, print] of [[child.stdout, say], [child.stderr, note]] as const) {
      if (stream === null) continue
      readline.createInterface({ input: stream }).on('line', (l) => { tell(v.n, 'printed', l, { line: l }, print) })
    }
    child.on('message', (t: Told) => {
      if (t.tell === 'loaded') { watch(t.file); return }
      project = t.project ?? project
      v.waits.get(t.id)?.(t.health)
    })
    v.ended = new Promise((resolve) => {
      child.once('exit', (code, signal) => {
        end(child, 'SIGTERM')
        // Its output closes with it, unless a program it started holds it open.
        const read = new Promise<void>((done) => { child.once('close', done) })
        void Promise.race([read, sleep(TAIL_MS)]).then(() => { gone(v, code, signal); resolve() })
      })
      child.on('error', (e) => {
        note(`fero: server ${v.n}: ${e.message}`)
        // It never became a process, so no close follows.
        if (child.pid === undefined) { gone(v, null, null); resolve() }
      })
    })
  }

  /** Signals a server and every program it started. */
  const end = (child: ChildProcess | null, signal: 'SIGTERM' | 'SIGKILL'): void => {
    if (child?.pid === undefined) return
    try { process.kill(-child.pid, signal) } catch { /* none is left */ }
  }

  /** A server's process has ended. */
  const gone = (v: Server, code: number | null, signal: string | null): void => {
    v.child = null
    for (const f of v.waits.values()) f(null)
    const told = v.state === 'stopping'
    to(v, 'down')
    if (told || stopping) return
    const how = signal !== null ? `killed by ${signal}` : `exit ${code}`
    if (v.wasUp) {
      tell(v.n, 'ended', `ended (${how}); starting it again`, { code, signal })
      v.again = setTimeout(() => { v.again = null; start(v); void comes(v, 'up again') }, AGAIN_MS)
    } else tell(v.n, 'failed', `ended before it was up (${how}); it starts again when a file changes`, { code, signal })
  }

  /** Stops a server cleanly, and kills it when that takes too long. */
  const stop = async (v: Server): Promise<void> => {
    if (v.again !== null) { clearTimeout(v.again); v.again = null }
    const child = v.child
    if (child === null) return
    to(v, 'stopping')
    if (child.connected) child.send({ ask: 'stop' }, () => {})
    else child.kill('SIGTERM')
    const late = setTimeout(() => { end(child, 'SIGKILL') }, GRACE)
    await v.ended
    clearTimeout(late)
  }

  /** A server's health as it says it now; null when it has none or does not answer. */
  const healthOf = (v: Server): Promise<Health | null> => new Promise((resolve) => {
    const child = v.child
    if (child === null || !child.connected) { resolve(null); return }
    const id = ++asks
    const late = setTimeout(() => { done(null) }, ANSWER_MS)
    const done = (h: Health | null): void => { clearTimeout(late); v.waits.delete(id); resolve(h) }
    v.waits.set(id, done)
    child.send({ ask: 'health', id }, () => {})
  })

  /**
   * Waits until a server just started is up and has each write in `marks`, its groups' last
   * writes before its restart. False when it ended first, or `off` says to wait no longer.
   */
  const untilUp = async (v: Server, marks: ReadonlyMap<string, number> = new Map(), off = (): boolean => false): Promise<boolean> => {
    const child = v.child
    let up = 0
    let said = false
    while (v.child === child && child !== null && v.state === 'starting' && !stopping && !off()) {
      const h = await healthOf(v)
      if (v.child !== child) return false
      if (isUp(h)) {
        if (up === 0) up = Date.now()
        const at = new Map(h.groups.map((g) => [keyOf(g), g.applied]))
        const held = [...marks].every(([k, commit]) => (at.get(k) ?? -1) >= commit)
        const opened = [...marks.keys()].every((k) => at.has(k))
        if (held || (!opened && Date.now() - up > REOPEN_MS)) {
          v.wasUp = true
          to(v, 'up')
          return true
        }
      } else if (!said && h === null && Date.now() - v.since > QUIET_MS) {
        said = true
        tell(v.n, 'waiting', `not up yet: ${path.basename(s.file)} must call fero.server(), and the rows of a server that was killed are free after about 10 s`)
      }
      await sleep(LOOK_MS)
    }
    return false
  }

  /** `untilUp`, told: of the server, and the first time of the whole run. */
  const comes = async (v: Server, text: string, marks?: ReadonlyMap<string, number>, off?: () => boolean): Promise<boolean> => {
    const up = await untilUp(v, marks, off)
    if (up) tell(v.n, 'up', text)
    if (!ready && all.every((x) => x.state === 'up')) {
      ready = true
      tell('ready', 'ready', `in ${((Date.now() - began) / 1000).toFixed(1)} s`)
    }
    return up
  }

  // ── A changed file ────────────────────────────────────────────────────────────────────────

  const files = new Set<string>()
  const changed = new Set<string>()
  let gather: NodeJS.Timeout | null = null
  let rolling = false

  /** Looks at a file again and again, there or not: a folder's own events miss one that is replaced whole. */
  const watch = (file: string): void => {
    if (files.has(file) || stopping) return
    files.add(file)
    fs.watchFile(file, { interval: SEE_MS }, () => {
      changed.add(path.relative(s.home, file))
      if (gather !== null) clearTimeout(gather)
      gather = setTimeout(() => { gather = null; void roll() }, GATHER_MS)
    })
  }

  /**
   * Every server on the changed code. Those that are not up go first and together, since they may
   * need each other to choose a leader; then those that are, one at a time. A server that does not
   * come up ends it.
   */
  const roll = async (): Promise<void> => {
    if (rolling || stopping) return
    rolling = true
    while (changed.size > 0 && !stopping) {
      const names = [...changed].join(', ')
      changed.clear()
      tell('change', 'change', `${names}: starting ${all.length === 1 ? 'again' : 'each server again, one at a time'}`, { files: names })
      const up = all.filter((v) => v.state === 'up'), off = all.filter((v) => v.state !== 'up')
      for (const some of [off, ...up.map((v) => [v])]) {
        // What it must hold before the next one stops: each group's last write, by its leader.
        const marks = new Map<string, number>()
        for (const h of await Promise.all(up.map(healthOf))) {
          for (const g of h?.groups ?? []) if (g.role === 'leads') marks.set(keyOf(g), g.commit)
        }
        await Promise.all(some.map(stop))
        for (const v of some) start(v)
        const ups = await Promise.all(some.map((v) => comes(v, 'up', marks, () => changed.size > 0)))
        const bad = some.find((_, i) => ups[i] !== true)
        if (bad !== undefined && changed.size === 0 && !stopping && all.some((v) => v.state === 'up')) tell('change', 'kept', `server ${bad.n} did not come up, so the others keep the old code`)
        if (bad !== undefined || changed.size > 0) break
      }
    }
    rolling = false
  }

  // ── The run ───────────────────────────────────────────────────────────────────────────────

  const state = async (): Promise<RunState> => {
    const health = await Promise.all(all.map(healthOf))
    return {
      project, run: s.run, home: s.home, dir: s.folder, file: s.file, pid: process.pid, since: began,
      servers: all.map((v, i) => ({ server: v.n, address: v.address, dir: v.dir, state: v.state, since: v.since, pid: v.child?.pid ?? null, health: health[i] ?? null })),
    }
  }

  const stopped = new Promise<void>((resolve) => {
    const told = (): void => {
      if (stopping) { for (const v of all) end(v.child, 'SIGKILL'); return }
      stopping = true
      resolve()
    }
    for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP'] as const) process.on(sig, told)
  })
  // A fault of the run's own takes its servers with it.
  process.on('exit', () => { for (const v of all) end(v.child, 'SIGKILL') })

  s.door?.answer(state)
  tell(short(project), 'start', `${count(all.length)} on this computer, rows kept in ${path.relative(process.cwd(), s.folder) || '.'}`, { project, run: s.run, folder: s.folder, hosts: s.hosts })
  watch(s.file)
  for (const v of all) start(v)
  for (const v of all) void comes(v, 'up')

  await stopped
  const asked = Date.now()
  for (const f of files) fs.unwatchFile(f)
  if (gather !== null) clearTimeout(gather)
  const slow = setTimeout(() => { note('still stopping; Ctrl-C again kills the servers') }, QUIET_MS)
  await Promise.all(all.map(stop))
  clearTimeout(slow)
  s.door?.close()
  tell('stopped', 'stopped', `in ${((Date.now() - asked) / 1000).toFixed(1)} s`)
  return 0
}

/** The file loaded before the user's own: this one's neighbour, stripped or not. */
const HOOK = new URL(`./copy${path.extname(new URL(import.meta.url).pathname)}`, import.meta.url).href
