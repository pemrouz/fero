// The line (SHAPES 10.1; server/DESIGN.md 2.6): the one boundary between a server's Rust and
// its JavaScript. Take brings items up, hand-in takes writes down; the other calls subscribe,
// read, listen, open and read health. A test world fills it from the WASM build (world/line.ts);
// a live server from the native addon (spec/SHELL.md 2.8), loaded here, and nothing else
// changes. Product code reaches it only through line() here; only this file puts one in place
// and only this file loads native code (the server page's wall 2).
//
// Each method is one of SHAPES 10.1's calls: the comment above it starts `// N: <the call's
// name in 10.1>:`. The line check (tools/line-check.mjs, the server page's gate 13) holds the
// two together, so a call cannot be added here, or to 10.1, alone.
//
// Every call's input goes to the Rust side as SHAPES 10.1 draws it in bytes (server/calls.ts),
// and is a Node input on the tape (spec/RECORDER.md 2.1). Keys and field paths are given here
// already in those bytes, as SHAPES 5.1's lists; the codec that makes them is the client's.
import { existsSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { worldOn } from '../client/src/world.ts'
import { refused } from '../client/src/error.ts'
import { Writer } from '../client/src/codec/num.ts'
import { putValue } from '../client/src/codec/value.ts'
import { type LineStep, lineOver } from './calls.ts'
import { TUNING, addonNamed } from './config.ts'

/** A row key as SHAPES 5.1's row-key list, in bytes: a count of steps, at least 1, then each. */
export type RowKey = Uint8Array

/** A field path as SHAPES 5.1's field-path list, in bytes: a count of steps, at least 1, then each. */
export type FieldPath = Uint8Array

/** The fields a resource's listeners read (call 7), at least one; `null` says the whole row. */
export type FieldList = readonly FieldPath[]

/** Call 6's five forms (SHAPES 10.1), each answered as the rows stood at the last take. */
export type ReadQuery =
  /** 1: per key, its row number, version and bytes, or "no row". */
  | { form: 'key', keys: readonly RowKey[] }
  /** 2: per row number, the place's key, whether a row is there, then its version and bytes. */
  | { form: 'number', numbers: readonly number[] }
  /** 3: rows from a cursor (0 to start), over one partition or the whole resource (`null`). */
  | { form: 'pass', cursor: number, partition: RowKey | null }
  /** 4: the count of rows. */
  | { form: 'count' }
  /** 5: a reader's streams, by its name part (51 bits). */
  | { form: 'marks', name: number }

/** The line: SHAPES 10.1's calls, as a server's JavaScript makes them. */
export interface Line {
  // 1: hand in: the writes app code made, and the main thread's own asks, as SHAPES 10.2's
  // bytes in buf[0, len). Gives how many were taken.
  handIn(buf: Uint8Array, len: number): number
  // 2: take: the items new since the last take (SHAPES 10.3), into buf. Gives how many bytes;
  // 0 when nothing is new.
  take(buf: Uint8Array): number
  // 3: open or close a subscription: one SUB or END message as SHAPES 7.2 draws it, on local
  // link 0. Gives a sub number, or a code.
  sub(body: Uint8Array): number
  // 4: read health: the health rows (SHAPES 10.5) as they stand, into buf, whole rows only.
  // Gives how many bytes.
  health(buf: Uint8Array): number
  // 5: drain the recorder: the tape's events since the last drain (SHAPES 10.4), into buf.
  // Gives how many bytes.
  drainTape(buf: Uint8Array): number
  // 6: read rows: one of the five forms, into buf. Gives how many bytes.
  read(res: number, q: ReadQuery, buf: Uint8Array): number
  // 7: listen: whether anything listens to a resource's rows, and the fields its listeners
  // read (null: the whole row; always null when nothing listens). The kernel switches its
  // notices at the next take.
  listen(res: number, on: boolean, fields: FieldList | null): void
  // 8: open or close a resource: open by name, with its options as a value (SHAPES 4). Gives
  // the number the other calls name it by.
  open(name: string, opts: Uint8Array): number
  // 8: open or close a resource: close one by its number; `dropped` as kind 17 said that its
  // table was removed, whose files then go (spec/DROP.md 2).
  close(res: number, dropped: boolean): void
  // 9: a fresh point: Raft's read index of each group of a resource (server/DESIGN.md 2.13).
  // Gives the point's number; a take's kind 12 says when it ended.
  fresh(res: number): number
  // 10: ask a step's questions: questions of calls that act alone on partitions of one group, back
  // to back (SHAPES 10.2), and into buf what the group's leader says to each. Gives how many bytes.
  step(res: number, group: number, questions: Uint8Array, buf: Uint8Array): number
}

let installed: Line | null = null

/**
 * Puts a test world's line in place, once, before any turn. Only a world's runner calls it: a
 * live server's line is the addon's, put in place by startLine. So the install asks whether a
 * world is on, one of the four places that may (the server page's wall 4).
 */
export const installLine = (l: Line): void => {
  if (!worldOn()) throw new Error('fero: only a test world installs a line; a live server starts the addon\'s by startLine')
  if (installed !== null) throw new Error('fero: a line is already installed')
  installed = l
}

/** Takes the line away, as a world's runner does between seeds. */
export const uninstallLine = (): void => { installed = null }

/** The line. Throws before one is in place. */
export const line = (): Line => {
  if (installed === null) throw new Error('fero: no line is installed')
  return installed
}

/** What a live server starts with (SHAPES 4's object; spec/SHELL.md 2.8). */
export interface Settings {
  /** The project's name. */
  readonly project: string
  /** The cluster's addresses, `host:port`, in order. */
  readonly hosts: readonly string[]
  /** This server's place in `hosts`. */
  readonly me: number
  /** Its dir. */
  readonly dir: string
  /** The box's directory, `ip:port`; none, no directory (spec/CONFIG.md). */
  readonly rendezvous?: string
  /** The most this process may use, in bytes (spec/MEMORY.md); none, no bound of its own. */
  readonly memory?: number
  /** The keys that tune the server, each by its name; none, the shell's own (spec/CONFIG.md). */
  readonly 'deliver.wait.ms'?: number
  readonly 'link.threads'?: number
  readonly 'spin.us'?: number
  readonly 'write.grant'?: number
}

/** The addon's five functions (crates/node). */
export interface Addon {
  start(settings: Uint8Array, wake: () => void): void
  step: LineStep
  /** The take room's one view, the first time the process asks; null after, or when V8 refuses it. */
  room(): ArrayBuffer | null
  /** Why the open of the table whose name's UTF-8 is `name` waits, in four lines, or null. */
  why(name: Uint8Array): string | null
  stop(): void
}

/**
 * The addon's file: the one `FERO_ADDON` names, else the packed install's beside the package's
 * server/, else the repo's release build.
 */
const addonFile = (): string => {
  const named = addonNamed()
  if (named !== undefined) return named
  const packed = fileURLToPath(new URL('../native/linux-x64/fero.node', import.meta.url))
  if (existsSync(packed)) return packed
  return fileURLToPath(new URL('../target/release/libfero_node.so', import.meta.url))
}

/** What the loader reads: where this process runs, and how it loads a file of native code. */
export interface Host {
  readonly platform: string
  readonly arch: string
  readonly open: (file: string) => Addon
}

/** Node's own: this process's platform and processor, and process.dlopen. */
const native: Host = {
  platform: process.platform,
  arch: process.arch,
  open: (file) => {
    const m = { exports: {} as Addon }
    process.dlopen(m, file)
    return m.exports
  },
}

let host: Host = native

/**
 * The loader's seam, for a test alone (spec/SHELL.md 2.8, plant K): what it gives takes the
 * place of Node's own, key by key, until hostSeam(null) gives Node's own back. A test's addon
 * is never kept, so each start opens it again.
 */
export const hostSeam = (h: Partial<Host> | null): void => { host = h === null ? native : { ...native, ...h } }

let addon: Addon | null = null
/** The server of an app's test world, which takes the addon's place while it is on. */
let stand: Addon | null = null
/** Puts an app's test world's server in the addon's place, or takes it away: server/test-world alone calls it. */
export const standIn = (a: Addon | null): void => { stand = a }

/** The addon, loaded once. Off Linux x64 a server cannot run here: refused before any load, at every start. */
const load = (): Addon => {
  if (stand !== null) return stand
  if (host.platform !== 'linux' || host.arch !== 'x64') {
    throw refused('no-server-here', '', { detail: `a server on ${host.platform} ${host.arch}`, hint: 'Run the server on Linux x64; a client runs anywhere.' })
  }
  if (host !== native) return host.open(addonFile())
  if (addon === null) addon = native.open(addonFile())
  return addon
}

/** The live server's addon and the take room's view, while it runs. */
let live: { addon: Addon, room: Uint8Array | null } | null = null

/**
 * The take room's view, once the addon gave it (spec/SHELL.md 2.8, fix 1), by addon: the room
 * is one for the process and the addon gives its view once, so it is kept here across this
 * module's stops and starts. None before it is asked; null when the addon gave none (V8 refused
 * it, or another of the process's Node environments has it).
 */
const views = new WeakMap<Addon, Uint8Array | null>()

/**
 * Starts this process's server and puts the line over the addon in place: the settings as one
 * SHAPES 4 object, and `wake`, which a kernel thread calls, through Node's loop, when the main
 * thread has a turn to take. Refused under a world with a runner, whose line is its own. A refusal at the
 * start throws an Error whose `code` is its SHAPES 11.7 name.
 */
export const startLine = (settings: Settings, wake: () => void): void => {
  if (worldOn() && stand === null) throw new Error('fero: a test world installs its own line; the addon\'s is a live server\'s')
  if (installed !== null || live !== null) throw new Error('fero: a line is already installed')
  const a = load()
  const w = new Writer()
  const { project, hosts, me, dir } = settings
  const more = Object.fromEntries((['rendezvous', ...TUNING] as const).flatMap((k) => (settings[k] === undefined ? [] : [[k, settings[k]]])))
  putValue(w, { project, hosts: [...hosts], me, dir, ...more })
  a.start(w.copy(), wake)
  let view = views.get(a)
  if (view === undefined) {
    let ab: ArrayBuffer | null
    try {
      ab = a.room()
    } catch (e) {
      // The start is undone, so no server runs with no line (nit 3).
      a.stop()
      throw e
    }
    view = ab === null ? null : new Uint8Array(ab)
    views.set(a, view)
  }
  live = { addon: a, room: view }
  installed = lineOver(a.step)
}

/** Stops the live server cleanly and takes its line away. */
export const stopLine = (): void => {
  if (live === null) throw new Error('fero: no live server runs')
  const a = live.addon
  live = null
  installed = null
  a.stop()
}

/**
 * The take room's view (pick 4): a take into it is filled in place and copies nothing. Null
 * when no live server runs, or when V8 refused the addon's external buffer (7.1, risk 9).
 */
export const lineRoom = (): Uint8Array | null => live?.room ?? null

/**
 * Why a table's open waits (spec/DISK.md 2.3, 2.10): a live server holds the table, at `address`
 * on the computer of machine id `machine`, its record `file`; or the table, whose folder is
 * `folder`, waits for room on the disk, or is broken: a refusal of the name `code`, in its words.
 */
export type Waiting =
  | { readonly state: 'held', readonly address: string, readonly machine: string, readonly file: string }
  | { readonly state: 'full' | 'broken', readonly code: string, readonly folder: string, readonly words: string }

/** A table's open, which waits; or reads along with the live server that holds the table (2.13). */
export type Why = Waiting | { readonly state: 'followed' }

/** Why the open of the table `name` waits, as the live server's `io` knows it (spec/SHELL.md 2.8); null when it knows nothing. */
export const lineWhy = (name: string): Why | null => {
  const [state, a = '', b = '', c = ''] = live?.addon.why(new TextEncoder().encode(name))?.split('\n') ?? []
  if (state === undefined) return null
  if (state === 'followed') return { state }
  return state === 'held' ? { state, address: a, machine: b, file: c }
    : { state: state === 'full' ? state : 'broken', code: a, folder: b, words: c }
}

// What the text of this file cannot show, the type check holds (the server page's gate 13):
// `Line` has these methods and no more, wherever an interface adds to it; the install takes a
// `Line` and line() gives one, no more; a read has call 6's five forms. The line check holds
// these lists to the methods above and to SHAPES 10.1.
type Exact<A, B> = [A] extends [B] ? ([B] extends [A] ? true : false) : false
type Holds<T extends true> = T
export type LineHolds = [
  Holds<Exact<keyof Line, 'handIn' | 'take' | 'sub' | 'health' | 'drainTape' | 'read' | 'listen' | 'open' | 'close' | 'fresh' | 'step'>>,
  Holds<Exact<ReturnType<typeof line>, Line>>,
  Holds<Exact<Parameters<typeof installLine>, [l: Line]>>,
  Holds<Exact<ReadQuery['form'], 'key' | 'number' | 'pass' | 'count' | 'marks'>>,
]
