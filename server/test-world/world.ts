// `fero.world()` (spec/WORLD.md): a test's own world, one server and its clients in this process
// with no socket, no disk and a time the test moves.
//
// It gives a live process other ends and changes nothing between them: the clock and the timers
// (clock.ts, by client/src/world.ts's `install`), the server's Rust and the links (core.ts, by
// server/line.ts's `standIn` and server/shared.ts's `setStage`). So an app's open starts its
// server and its client as it does live, and its last close ends them.
//
// A name in `rows` is served by the world itself, until a server of the app's opens it.
//
// `advance` goes from one due time to the next. At each, fero's own goes first (the kernel's
// clock, then the server's step and the client's tick), then the app's timers one at a time, and
// after each the world comes to rest before anything else happens (`world.6`).
import { FeroError, refused } from '../../client/src/error.ts'
import { durationMs } from '../../client/src/duration.ts'
import { idBytes, idText } from '../../client/src/id.ts'
import { liveClient, stopClient } from '../../client/src/live.ts'
import { rule } from '../../client/src/rule.ts'
import { isFn, isPlainObject } from '../../client/src/lens.ts'
import { type When, dateMs, install, seeded, uninstall, worldOn } from '../../client/src/world.ts'
import type { Duration } from '../../client/src/types.ts'
import { type Addon, standIn } from '../line.ts'
import { type ServerOpened, fero } from '../open.ts'
import { type Stage, setStage, startsNow } from '../shared.ts'
import { settingsNow, stopShell } from '../shell.ts'
import { Clock } from './clock.ts'
import { Core, PROJECT } from './core.ts'

/** What a world begins with. */
export interface WorldOpts {
  /** A whole number, 1 unless given: the same seed gives the same ids, versions and order. */
  seed?: number
  /** The time it begins at: a Date or milliseconds since 1970, the start of 2030 in UTC unless given. */
  start?: When | number
  /**
   * Whether changes of different partitions come to a client in an order the seed draws, as they
   * may live, each partition's own kept. On unless false.
   */
  shuffle?: boolean
  /**
   * Rows it begins with, by resource, then by each row's key: what `fero get <name> --json`
   * prints. A client finds them with no server opened, and a server of the app's that opens the
   * name has them from before. Rows in groups are given by room, and the name's first open says
   * `rows: 'grouped'`.
   */
  rows?: Readonly<Record<string, Rows>>
}
/** A resource's rows, by key; or its rooms, by key, each its rows. */
type Rows = Readonly<Record<string, unknown>>

/** A test's own world. */
export interface World {
  readonly seed: number
  /** Its time, in milliseconds since 1970: what `fero.now()` gives in it. */
  now(): number
  /** A new id from its seed: what `fero.id()` gives in it. */
  id(): string
  /** Moves its time on, and resolves once all that was due by then has happened. */
  advance(by: Duration): Promise<void>
  /** Ends it: what waits is told `closed`, and the process's own clocks are back. */
  close(): Promise<void>
}

/** The start of 2030, in UTC. */
const START = 1_893_456_000_000
/** The one address of a world. */
const HOST = 'world:1'
/** A session's lease: a day, as crates/solo has it, whose `SESSION_MS` says why. */
const LEASE_MS = 86_400_000
/** The most a world's time may be: a Date's. */
const MOST = 8.64e15

const wrong = (detail: string, hint: string): FeroError => refused('config', '', { detail, hint })

/** Each row of `its` with its whole key: in groups, its room's and its own. */
const keyed = (name: string, its: Rows, grouped: boolean): [string[], unknown][] => Object.entries(its).flatMap(([key, v]): [string[], unknown][] => {
  if (!grouped) return [[[key], v]]
  if (!isPlainObject(v)) throw wrong(`the room ${key} of ${name}, which is no object`, 'Give rows in groups as { name: { room: { key: row } } }.')
  return Object.entries(v).map(([own, row]) => [[key, own], row])
})

/**
 * Puts the rows a world begins with in place before the first open of their name is answered
 * (`world.4`). A client's gets a server of the world's own, with no methods; a server's gets them
 * through its own handle, its check not asked about them.
 */
const beginner = (rows: Readonly<Record<string, Rows>>): Stage['first'] => {
  const owed = new Map(Object.entries(rows))
  const under = new Map<string, Promise<unknown>>()
  /** The options of the opens made here, which wait for nothing. */
  const own = new WeakSet<object>()
  const put = async (name: string, its: Rows, opts: Readonly<Record<string, unknown>>): Promise<ServerOpened> => {
    const { check } = opts
    let putting = true
    const o = { ...opts, server: true, ...(isFn(check) ? { check: (next: unknown, now: unknown) => putting || check(next, now) } : {}) }
    own.add(o)
    const server = await fero(name, o) as ServerOpened
    try {
      await Promise.all(keyed(name, its, opts['rows'] === 'grouped').map(([key, row]) => server.set(key, row)))
    } catch (e) {
      await server.close()
      throw e
    }
    putting = false
    return server
  }
  return (name, opts, server, go) => {
    if (own.has(opts)) return null
    const before = under.get(name)
    if (before !== undefined) return before.then(go, go)
    // Off, a name is bound and has no rows, and nothing serves it.
    const its = rule('world.4', () => owed.get(name), undefined)
    if (its === undefined) return null
    owed.delete(name)
    const made = put(name, its, server ? opts : { rows: opts['rows'] })
    under.set(name, made)
    made.then(() => { under.delete(name) }, () => { under.delete(name); owed.set(name, its) })
    return server ? made : made.then(go)
  }
}

/** Begins a world, and puts this process in it. `over` is put between its server and the kernel: the debugger reads the line's calls there. */
export const world = (opts: WorldOpts = {}, over: (a: Addon) => Addon = (a) => a): World => {
  const { seed = 1, start = START, shuffle = true, rows = {}, ...rest } = opts
  const more = Object.keys(rest)[0]
  if (more !== undefined) throw wrong(`the option ${more}`, 'A world takes seed, start, shuffle and rows.')
  if (!Number.isSafeInteger(seed) || seed < 0) throw wrong(`a seed of ${String(seed)}`, 'Give seed as a whole number from 0.')
  if (typeof shuffle !== 'boolean') throw wrong(`a shuffle of ${String(shuffle)}`, 'Give shuffle as true or false.')
  const odd = isPlainObject(rows) ? Object.keys(rows).find((name) => !isPlainObject(rows[name])) : ''
  if (odd !== undefined) throw wrong(odd === '' ? 'rows that are no object' : `rows of ${odd} that are no object`, 'Give rows as { name: { key: row } }, as fero get <name> --json prints a name\'s.')
  const from = dateMs(start) ?? start as number
  if (!Number.isSafeInteger(from) || from < 0 || from > MOST) throw wrong(`a start of ${String(start)}`, 'Give start as a Date, or as milliseconds since 1970.')
  if (worldOn()) throw wrong('a second world in this process', 'Close the first one: a process has one world at a time.')
  if (settingsNow() !== null || liveClient() !== null || startsNow() !== null) throw wrong('a world in a process with a live server or client', 'Make the world before the first open.')

  const fill = seeded(BigInt(seed))
  const clock: Clock = new Clock(from, fill, () => { core.pump() }, () => core.loosen())
  const core = new Core(() => clock.now, () => { clock.moved() }, rule('world.3', () => shuffle, false))
  const names = new Set<string>(Object.keys(rows))
  install({ now: () => clock.now, fill, binds: (name) => names.has(name), timers: clock, leaseMs: LEASE_MS })
  standIn(over(core.addon))
  setStage({ settings: { project: PROJECT, hosts: [HOST], me: 0, dir: '.' }, half: core.half, names, first: beginner(rows) })
  const back = clock.take()

  let closing = false
  const ended = (what: string): FeroError => refused('closed', '', { detail: `${what} on a world that was closed` })

  /** Moves the time to `to`, stopping at each time something is due. */
  const move = async (to: number): Promise<void> => {
    await clock.still()
    for (;;) {
      if (closing) throw ended('advance')
      // Off, timers due at one time fire with nothing between them.
      if (clock.fire()) { if (rule('world.6', () => true, false)) await clock.still() } else if (clock.now >= to) return
      else {
        clock.now = core.run(clock.next(to))
        await clock.still()
      }
    }
  }

  let closed: Promise<void> | null = null
  const end = async (): Promise<void> => {
    closing = true
    try {
      stopClient()
      if (settingsNow() !== null) stopShell()
      await clock.still()
      core.end()
    } finally {
      back()
      setStage(null)
      standIn(null)
      uninstall()
    }
  }

  // One move at a time, in the order they were asked for.
  let last: Promise<void> = Promise.resolve()
  return {
    seed,
    now: () => clock.now,
    id: () => idText(idBytes()),
    advance: (by) => {
      if (closing) return Promise.reject(ended('advance'))
      const ms = by === 0 ? 0 : durationMs(by, MOST - from)
      if (ms === null) return Promise.reject(wrong(`advance by ${String(by)}`, 'Give a length such as \'10m\' or 500, or 0.'))
      const next = last.then(() => move(clock.now + ms))
      last = next.catch(() => {})
      return next
    },
    close: () => closed ??= end(),
  }
}
