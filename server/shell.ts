// The live main thread (spec/SHELL.md 2.8): a server's JavaScript stepped by its own addon,
// outside any world. shared.ts starts it at a process's first server open.
//
// startShell(settings) starts the line (server/line.ts loads the addon and starts the server),
// makes the life's Main with the founding the settings give (each host a voter) and its take
// room the line's, opens `#sessions`, and steps it as a world's runner does: at each wake,
// begin(), turn(), then finish() after one macrotask, so app code's reactions to the turn run
// first; every 10 ms, a step with no turn once due() has passed (a lease's renew, a deriver's
// pause, an own ask waiting out its line wait); and, soon, a step with no turn when the life's
// client asks for a drain outside a step, since a live server's app code runs at any time (an
// own write made after an await). One step at a time: a wake or an ask that comes during a
// step is taken by the next. A throw from a step is the product's fault, and stops the
// process, as a kernel fault does; so does a throw nothing catches. On the process's `exit` the
// shell stops the server cleanly first, so its tape is whole; Ctrl-C ends the process so
// (signals.ts, `open.7`). When the last resource app code opened is closed, the shell stops by
// itself (spec/SHELL.md 2.12, `open.6`). stopShell() stops the timer, the server and the line.
// The stepping itself is stepper(), given its macrotask wait, so a test
// holds its order.
// watchSteps(w) lets a timed run see each step's start and end (spec/SHELL.md 5.5, "The rows on
// the addon"); the shell reads no clock for it, the watcher does.
import { type Settings, line, lineRoom, lineWhy, startLine, stopLine } from './line.ts'
import path from 'node:path'
import { type Holder, Main, useMain } from './main.ts'
import { lifeData } from './backing.ts'
import { Client } from '../client/src/client.ts'
import { Reader, hexOf, sameBytes } from '../client/src/codec/num.ts'
import { readText } from '../client/src/codec/text.ts'
import { every, mono, soon } from '../client/src/world.ts'
import { onExit } from './signals.ts'

/** How often the shell asks whether a step with no turn is due, in ms. */
export const DUE_MS = 10

/** How long an own ask refused `retry` or `no-leader` waits before it goes again, in ms. */
export const LINE_WAIT_MS = 50

/** What a step runs: the life's Main, as the stepper sees it. */
export interface Steps {
  begin(): void
  turn(): void
  finish(): void
}

/** A timed run's look at the steps (spec/SHELL.md 5.5, "The rows on the addon", the window). */
export interface StepWatch {
  /** A step starts, before its begin(); `turns` says whether it takes a turn (a wake's step). */
  start(turns: boolean): void
  /** The step's finish() has run. */
  end(): void
}

/** The watcher the stepper tells, or null. */
let watching: StepWatch | null = null

/** Puts `w` in as the steps' watcher; null takes it off. A timed run's, never the product's. */
export const watchSteps = (w: StepWatch | null): void => { watching = w }

/** The shell's stepping, from stepper(). */
export interface Stepper {
  /** A wake: a step with a turn, now or at the running step's finish. */
  wake(): void
  /** The client asked for a drain outside a step: a step with no turn, soon. */
  want(): void
  /** A step with no turn, unless one runs: the start's, and each due() that passed. */
  step(): void
  /** Steps `m` from now on. */
  run(m: Steps): void
  /** No step after this. */
  stop(): void
}

/**
 * The shell's stepping, apart from its timers, so a test can hold its order with a macrotask
 * queue of its own (spec/SHELL.md 2.8, plant E). `soon` runs a function in a macrotask of its
 * own. A step is begin(), turn() when a wake came, then finish() after one macrotask, so app
 * code's reactions to the turn run first. One step at a time: a wake or a want that comes during
 * a step is taken by a step at that step's finish. The watcher, when one is in, is told each
 * step's start, before begin(), and its end, after finish().
 */
export const stepper = (soon: (fn: () => void) => void): Stepper => {
  let busy = false, woke = false, wanted = false, asked = false, stopped = false
  let main: Steps | null = null
  const step = (): void => {
    if (busy || stopped || main === null) return
    busy = true
    wanted = false
    const m = main
    const turn = woke
    woke = false
    watching?.start(turn)
    m.begin()
    if (turn) m.turn()
    soon(() => {
      if (stopped) return
      m.finish()
      watching?.end()
      busy = false
      if (woke || wanted) step()
    })
  }
  return {
    wake: () => { woke = true; step() },
    want: () => {
      wanted = true
      if (asked) return
      asked = true
      soon(() => { asked = false; if (wanted) step() })
    },
    step,
    run: (m) => { main = m },
    stop: () => { stopped = true },
  }
}

/** The live shell, while it runs. */
let shell: { main: Main, settings: Settings, stop: () => void } | null = null

/** What this process's server runs with; null while none runs. */
export const settingsNow = (): Settings | null => shell?.settings ?? null

/** Starts this process's server and its main thread, and gives the life's Main. `ended` is told of its stop. */
export const startShell = (settings: Settings, ended: () => void = () => {}): Main => {
  if (shell !== null) throw new Error('fero: this process\'s server is already started')
  const s = stepper(soon)
  // Node only warns of what a native wake's callback throws, and goes on. A macrotask of its own
  // makes it uncaught, so a fault in a step a wake started stops the process as any other does.
  startLine(settings, () => { try { s.wake() } catch (e) { soon(() => { throw e }) } })
  let main: Main
  try {
    main = new Main({
      founding: { voters: settings.hosts.length, hosts: settings.hosts },
      client: (o) => new Client({ ...o, project: settings.project, lineWait: LINE_WAIT_MS }),
      data: lifeData(),
      room: lineRoom(),
      poke: s.want,
      store: (name) => storeFile(settings, name),
      why: lineWhy,
      closed: () => new Promise((done, fail) => {
        // The first macrotask ends the step that closed it; then only if nothing was opened since.
        soon(() => { soon(() => {
          try { if (shell?.main === main && main.idle) stopShell() } catch (e) { fail(e as Error); return }
          done()
        }) })
      }),
    })
    useMain(main)
    main.system('#sessions')
  } catch (e) {
    s.stop()
    useMain(null)
    stopLine()
    throw e
  }
  s.run(main)
  const m = main
  const timer = every(DUE_MS, () => {
    const due = m.due()
    if (due !== null && due <= mono()) s.step()
  }, () => m.due())
  // A process can end with no stop: on a throw nothing catches, or app code's process.exit().
  // Node.js then runs its `exit` listeners and no more, and every kernel thread's tape buffer in
  // hand would die with it, the last calls among them (spec/SHELL.md 2.9, "How a tape ends"). So
  // the server stops cleanly there, as it ends.
  // What waits to be read is said there and then: no code runs after it.
  const exiting = (): void => {
    if (shell?.main !== m) return
    stopShell()
    m.unread.tick(Infinity)
  }
  const unlisten = onExit(exiting)
  shell = {
    main: m,
    settings,
    stop: () => {
      unlisten()
      s.stop()
      timer()
      useMain(null)
      m.end()
      m.unread.end()
      ended()
      stopLine()
    },
  }
  // The start's own step: the open's hand-in, as a world's runner steps a life's start.
  s.step()
  return m
}

/** Stops the shell: its timer, its server and its line. */
export const stopShell = (): void => {
  if (shell === null) throw new Error('fero: no server runs')
  const s = shell
  shell = null
  s.stop()
}

/** A group's row of call 4 (SHAPES 10.5, slice 1's least), its resource named when the life has it open. */
export interface GroupHealth {
  /** The resource's name, or null when this life has no resource of that id open. */
  readonly name: string | null
  /** The resource's id, 32 lower-case hex digits. */
  readonly id: string
  readonly group: number
  /**
   * Whether this server's copy leads the group, follows it, or neither; or this server has no copy
   * of its own, and reads along as another server of its folder leads it (spec/DISK.md 2.13).
   */
  readonly role: 'leads' | 'follows' | 'reads' | 'none'
  readonly term: number
  /** The leader's place in `hosts` plus 1, as call 4 gives it; 0 when none is known, or the group is read along. */
  readonly leader: number
  readonly commit: number
  readonly applied: number
  /** How many voters and learners the copy's config names (spec/HEAL.md 2.4). */
  readonly voters: number
  readonly learners: number
  /** The address of the server that leads a group this one reads along, or null: of another group, or while none is known. */
  readonly holder: string | null
}

/** Call 4 read whole: the journal's durable mark, each group, each member link up, each other server of this folder; and each open that waits. */
export interface Health {
  readonly durable: number | null
  readonly groups: readonly GroupHealth[]
  readonly links: readonly number[]
  /** The addresses of the other servers that live and share this one's folder, rising (spec/DISK.md 2.14). */
  readonly beside: readonly string[]
  readonly waits: readonly Holder[]
}

/** SHAPES 6.1's name hash of `name` in `project`, as file names carry it: 32 lower-case hex digits. */
export const nameHash = (project: string, name: string): string => {
  const on = (h: bigint, b: Uint8Array): bigint => b.reduce((x, c) => ((x ^ BigInt(c)) * 0x100000001b3n) & 0xffff_ffff_ffff_ffffn, h)
  const text = new TextEncoder()
  const head = on(on(on(0xcbf29ce484222325n, text.encode(project)), Uint8Array.of(0)), text.encode(name))
  const low = (h: bigint): string => Array.from({ length: 8 }, (_, i) => Number((h >> BigInt(8 * i)) & 0xffn).toString(16).padStart(2, '0')).join('')
  return low(on(head, Uint8Array.of(0))) + low(on(head, Uint8Array.of(1)))
}

/** The store's file for `name` (HEAL 2.3, step 3): `objects` beside the dir, as `io` keeps it. */
export const storeFile = (s: Pick<Settings, 'project' | 'dir'>, name: string): string =>
  path.join(path.dirname(path.resolve(s.dir)), 'objects', `id-${nameHash(s.project, name)}`)

/** Whether a group's leader is known here. */
const isLed = (g: GroupHealth): boolean => g.leader > 0 || g.role === 'leads' || g.role === 'reads'

/** The opens that wait still: those whose group 0 names no leader. */
export const waiting = (holders: readonly Holder[], groups: readonly GroupHealth[]): Holder[] =>
  holders.filter((h) => !groups.some((g) => g.name === h.name && g.group === 0 && isLed(g)))

/** More than one row of call 4 takes, in bytes: an address is 255 at most. */
const HEALTH_ROW = 512

/** Call 4's bytes now: it leaves out each row past the room, so a room that may be full is asked again, twice as large. */
const healthBytes = (room = 64 * 1024): Uint8Array => {
  const buf = new Uint8Array(room)
  const n = line().health(buf)
  return n > room - HEALTH_ROW ? healthBytes(2 * room) : buf.subarray(0, n)
}

/** This server's health (call 4), decoded, with the opens that wait, read on its own main thread. Throws when no server runs. */
export const health = (): Health => {
  if (shell === null) throw new Error('fero: no server runs')
  const main = shell.main
  const h = decodeHealth(healthBytes(), (id) => main.nameOf(id))
  return { ...h, waits: waiting(main.holders(), h.groups) }
}

/** This server's copies of the resource `id`, its groups' rows of health, and the other servers of its folder. */
export const heldOf = (id: Uint8Array): Pick<Health, 'groups' | 'beside'> => {
  const { groups, beside } = decodeHealth(healthBytes(), (of) => (sameBytes(of, id) ? '' : undefined))
  return { groups: groups.filter((g) => g.name !== null), beside }
}

/** Whether a server is up: it holds groups, and each knows its leader. */
export const isUp = (h: Health | null): h is Health =>
  h !== null && h.groups.length > 0 && h.groups.every((g) => g.role !== 'none' && isLed(g))

/**
 * Call 4's bytes (SHAPES 10.5's least) read into a `Health`: a row of kind 3 is the durable
 * mark, kind 1 a group (its resource's id, its number, its role, then its term, leader, commit,
 * applied, its config's voter and learner counts and who holds it), kind 2 a member link up, kind 6
 * another server of this folder. `nameOf` names a resource by its id when this life has it open. A
 * row of a kind this reader does not know is passed over: call 4 may grow. No row names a wait:
 * `health()` adds the main thread's.
 */
export const decodeHealth = (bytes: Uint8Array, nameOf: (id: Uint8Array) => string | undefined): Health => {
  const r = new Reader(bytes)
  let durable: number | null = null
  const groups: GroupHealth[] = []
  const links: number[] = []
  const beside: string[] = []
  while (!r.done()) {
    const kind = r.u8()
    const body = new Reader(r.take(r.varint()))
    if (kind === 3) durable = body.varint()
    else if (kind === 1) {
      const raw = body.take(16)
      const group = body.u16()
      const role = body.u8()
      groups.push({
        name: nameOf(raw) ?? null, id: hexOf(raw), group,
        role: role === 1 ? 'leads' : role === 2 ? 'follows' : role === 3 ? 'reads' : 'none',
        term: body.varint(), leader: body.varint(), commit: body.varint(), applied: body.varint(),
        voters: body.u8(), learners: body.u8(), holder: readText(body) || null,
      })
    } else if (kind === 2) links.push(body.u32())
    else if (kind === 6) beside.push(readText(body))
  }
  return { durable, groups, links, beside, waits: [] }
}

