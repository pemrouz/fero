// `fero run` (cli/DESIGN.md 2.2): the user's file as one or more servers on this computer, started
// again one at a time when a file they loaded changes.
import { type ChildProcess, spawn } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import readline from 'node:readline'
import type { Health } from '../server/shell.ts'
import { GRACE } from '../server/spawn.ts'
import { type Ask, Asked, type Command } from './ask.ts'
import type { Told } from './copy.ts'
import { type RunState, type ServerState, openDoor, runs } from './door.ts'
import { json, note, say } from './out.ts'
import { projectOf, runOf, servers as count, settings } from './place.ts'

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
/** How long a file's changes are gathered, in ms: an editor writes one in several steps. */
const GATHER_MS = 100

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
  /** Whether it left the last ask unanswered: its thread is held, as by a start that waits. */
  mute: boolean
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
    as: { value: '<name>', about: 'a second run of this project, with rows of its own' },
  },
  passes: true,
  more: [
    'fero run                        the main file of package.json',
    'fero run server.ts --copies 3   three servers, so one can go down',
    'fero run server.ts -- --quiet   words after -- go to your file',
  ],
  run: async (ask) => {
    const c = settings()
    if (c.package === null) throw new Asked('there is no package.json here or above', 'Go to your project\'s folder first, or start one with fero init.')
    const project = projectOf(c, ask.flags['as'])
    if (project === null) throw new Asked('this project has no name', 'Give package.json a "name".')
    const file = ask.names[0] !== undefined ? path.resolve(ask.names[0]) : c.package.main === null ? null : path.join(c.package.folder, c.package.main)
    if (file === null) throw new Asked('no file to run', 'Name it, as in fero run server.ts, or give package.json a "main".')
    if (!fs.existsSync(file)) throw new Asked(`there is no file ${path.relative(process.cwd(), file)}`, 'Name the file that calls fero.server().')
    const copies = ask.flags['copies'] === undefined ? undefined : Number(ask.flags['copies'])
    if (copies !== undefined && copies !== 1 && copies !== 3 && copies !== 5) throw new Asked(`--copies ${ask.flags['copies']} is no number of servers`, 'Give 1, 3 or 5: more than half of them must be up to take a write.')
    const other = (await runs()).find((r) => r.project === project)
    if (other !== undefined) throw new Asked(`${project} already runs here, from ${other.folder}`, 'Stop it first, or start this one as its own run with --as <name>.')
    const { folder, hosts } = await runOf(c.package.folder, project, copies)
    return keep({ project, home: c.package.folder, file, folder, hosts, rendezvous: c.rendezvous ?? RENDEZVOUS, ask })
  },
}

/** What a run was started with. */
interface Start {
  readonly project: string
  /** The folder of package.json, which the door gives. */
  readonly home: string
  readonly file: string
  /** The run's own folder. */
  readonly folder: string
  readonly hosts: readonly string[]
  readonly rendezvous: string
  readonly ask: Ask
}

/** Keeps the run going until it is told to stop. Gives the exit code. */
const keep = async (s: Start): Promise<number> => {
  const began = Date.now()
  const wide = Math.max(7, s.project.length)
  /** One line of the run: what it is about, then what happened. */
  const tell = (about: string | number, event: string, text: string, more: object = {}): void => {
    if (s.ask.json) say(json({ event, ...(typeof about === 'number' ? { server: about } : {}), ...more }))
    else say(`${String(about).padEnd(wide)}  ${text}`)
  }

  const all: Server[] = s.hosts.map((address, i) => ({
    n: i + 1, address, dir: path.join(s.folder, `m${i + 1}`), state: 'down', since: began, child: null, ended: Promise.resolve(), wasUp: false, again: null, mute: false, waits: new Map(),
  }))
  let stopping = false
  let asks = 0

  const to = (v: Server, state: Server['state']): void => { v.state = state; v.since = Date.now() }

  // ── One server ────────────────────────────────────────────────────────────────────────────

  const start = (v: Server): void => {
    if (stopping) return
    if (v.again !== null) { clearTimeout(v.again); v.again = null }
    fs.mkdirSync(v.dir, { recursive: true })
    const set = { project: s.project, hosts: s.hosts.join(','), me: v.n - 1, dir: v.dir, rendezvous: s.rendezvous }
    const own = Object.entries(set).map(([k, x]) => `--fero.${k}=${x}`)
    // The config reads no flag after a `--`, so the run's come before the user's own.
    const end = s.ask.rest.includes('--') ? s.ask.rest.indexOf('--') : s.ask.rest.length
    const words = [...s.ask.rest.slice(0, end), ...s.ask.settings, ...own, ...s.ask.rest.slice(end)]
    // In a group of its own (`detached`), so a terminal's Ctrl-C reaches the run and not each server.
    const child = spawn(process.execPath, ['--import', HOOK, s.file, ...words], { stdio: ['ignore', 'pipe', 'pipe', 'ipc'], detached: true })
    v.child = child
    v.wasUp = false
    to(v, 'starting')
    for (const [stream, print] of [[child.stdout, say], [child.stderr, note]] as const) {
      if (stream === null) continue
      readline.createInterface({ input: stream }).on('line', (l) => {
        if (s.ask.json) tell(v.n, 'printed', l, { line: l })
        else print(`${String(v.n).padEnd(wide)}  ${l}`)
      })
    }
    child.on('message', (t: Told) => {
      if (t.tell === 'loaded') { watch(t.file); return }
      v.waits.get(t.id)?.(t.health)
    })
    v.ended = new Promise((resolve) => {
      child.once('close', (code, signal) => { gone(v, code, signal); resolve() })
      child.on('error', (e) => {
        note(`fero: server ${v.n}: ${e.message}`)
        // It never became a process, so no close follows.
        if (child.pid === undefined) { gone(v, null, null); resolve() }
      })
    })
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
      v.again = setTimeout(() => { v.again = null; start(v); void upAgain(v) }, AGAIN_MS)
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
    const late = setTimeout(() => { child.kill('SIGKILL') }, GRACE)
    await v.ended
    clearTimeout(late)
  }

  /** A server's health as it says it now; null when it has none or does not answer. */
  const healthOf = (v: Server): Promise<Health | null> => new Promise((resolve) => {
    const child = v.child
    if (child === null || !child.connected) { resolve(null); return }
    const id = ++asks
    const late = setTimeout(() => { done(null); v.mute = true }, ANSWER_MS)
    const done = (h: Health | null): void => { clearTimeout(late); v.waits.delete(id); v.mute = false; resolve(h) }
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
        if (v.mute) tell(v.n, 'waiting', 'waits for its folder: a server killed hard keeps it for about 10 s')
        else tell(v.n, 'silent', `runs, but has started no server: does ${path.basename(s.file)} call fero.server()?`)
      }
      await sleep(LOOK_MS)
    }
    return false
  }

  /** A server that ended by itself, and was started again. */
  const upAgain = async (v: Server): Promise<void> => {
    if (await untilUp(v)) tell(v.n, 'up', 'up again')
  }

  // ── A changed file ────────────────────────────────────────────────────────────────────────

  const files = new Set<string>()
  const folders = new Map<string, fs.FSWatcher>()
  const changed = new Set<string>()
  let gather: NodeJS.Timeout | null = null
  let rolling = false

  const watch = (file: string): void => {
    files.add(file)
    const folder = path.dirname(file)
    if (folders.has(folder)) return
    try {
      folders.set(folder, fs.watch(folder, (_, name) => {
        const at = name === null ? '' : path.join(folder, name)
        if (!files.has(at)) return
        changed.add(path.relative(s.home, at))
        if (gather !== null) clearTimeout(gather)
        gather = setTimeout(() => { gather = null; void roll() }, GATHER_MS)
      }).on('error', () => {}))
    } catch (e) {
      note(`fero: a change in ${folder} will not be seen: ${e instanceof Error ? e.message : String(e)}`)
    }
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
        const ups = await Promise.all(some.map((v) => untilUp(v, marks, () => changed.size > 0)))
        for (const [i, v] of some.entries()) if (ups[i] === true) tell(v.n, 'up', 'up')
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
      project: s.project, folder: s.home, file: s.file, pid: process.pid, since: began,
      servers: all.map((v, i) => ({ server: v.n, address: v.address, dir: v.dir, state: v.state, since: v.since, pid: v.child?.pid ?? null, health: health[i] ?? null })),
    }
  }

  const stopped = new Promise<void>((resolve) => {
    const end = (): void => {
      if (stopping) { for (const v of all) v.child?.kill('SIGKILL'); return }
      stopping = true
      resolve()
    }
    for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP'] as const) process.on(sig, end)
  })
  // A fault of the run's own takes its servers with it.
  process.on('exit', () => { for (const v of all) v.child?.kill('SIGKILL') })

  // A run nobody can ask still runs: a home folder with too long a path takes no socket.
  const closeDoor = await openDoor(state).catch((e: unknown) => {
    note(`fero: fero ls will not see this run: ${e instanceof Error ? e.message : String(e)}`)
    return () => {}
  })
  tell(s.project, 'start', `${count(all.length)} on this computer, rows kept in ${path.relative(process.cwd(), s.folder) || '.'}`, { project: s.project, folder: s.folder, hosts: s.hosts })
  watch(s.file)
  for (const v of all) start(v)
  void Promise.all(all.map(async (v) => {
    const up = await untilUp(v)
    if (up) tell(v.n, 'up', 'up')
    return up
  })).then((ups) => {
    if (ups.every((u) => u)) tell('ready', 'ready', `in ${((Date.now() - began) / 1000).toFixed(1)} s`)
  })

  await stopped
  const asked = Date.now()
  for (const w of folders.values()) w.close()
  if (gather !== null) clearTimeout(gather)
  const slow = setTimeout(() => { note('still stopping; Ctrl-C again kills the servers') }, QUIET_MS)
  await Promise.all(all.map(stop))
  clearTimeout(slow)
  closeDoor()
  tell('stopped', 'stopped', `in ${((Date.now() - asked) / 1000).toFixed(1)} s`)
  return 0
}

/** The file loaded before the user's own: this one's neighbour, stripped or not. */
const HOOK = new URL(`./copy${path.extname(new URL(import.meta.url).pathname)}`, import.meta.url).href
